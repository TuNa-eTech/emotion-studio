//! An agent at work on one turn.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[cfg(unix)]
use rustix::process::{Pid, Signal, kill_process_group};
use serde_json::Value;

use crate::{Agent, Ask, Event, Failure, Reply, Start, Tools, Turn, claude, failure, start};

/// How long an agent may take to end after its last word, or after it was told to stop.
const PARTING: Duration = Duration::from_secs(3);
/// How much of its complaints is kept.
const COMPLAINTS: usize = 4000;

#[cfg(unix)]
type Group = Pid;
#[cfg(windows)]
type Group = Arc<Mutex<Option<win32job::Job>>>;

#[cfg(unix)]
fn launch_group(command: &mut std::process::Command) -> Result<(Child, Option<Group>), String> {
    use std::os::unix::process::CommandExt;
    let child = command
        .process_group(0)
        .spawn()
        .map_err(|e| e.to_string())?;
    let group = Pid::from_raw(child.id().cast_signed());
    Ok((child, group))
}

#[cfg(windows)]
fn launch_group(command: &mut std::process::Command) -> Result<(Child, Option<Group>), String> {
    use std::os::windows::{io::AsRawHandle, process::CommandExt};
    use win32job::{ExtendedLimitInfo, Job};

    // Closing the sole job handle terminates descendants, even after the agent exits.
    let mut limits = ExtendedLimitInfo::default();
    limits.limit_kill_on_job_close();
    let job = Job::create_with_limit_info(&limits).map_err(|e| e.to_string())?;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let mut child = command
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Err(e) = job.assign_process(child.as_raw_handle() as isize) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.to_string());
    }
    Ok((child, Some(Arc::new(Mutex::new(Some(job))))))
}

fn kill(group: &Group) {
    #[cfg(unix)]
    let _ = kill_process_group(*group, Signal::KILL);
    #[cfg(windows)]
    group.lock().expect("job handle lock").take();
}

/// Dropping it stops the agent.
pub struct Run {
    events: mpsc::Receiver<Event>,
    input: Arc<Mutex<Option<ChildStdin>>>,
    /// Started by the agent too: its commands.
    group: Option<Group>,
    stopped: Arc<AtomicBool>,
    /// Set once no process is left.
    gone: Arc<AtomicBool>,
}

impl Run {
    /// Starts an agent. `wake` is called from another thread when there are events. A start that
    /// fails is told as an event too.
    pub fn start(turn: &Turn, tools: &Tools, wake: impl Fn() + Send + 'static) -> Self {
        Self::launch(
            turn.agent,
            &turn.folder,
            Some(&turn.command.1),
            start(turn),
            tools,
            wake,
        )
    }

    pub(super) fn launch(
        agent: Agent,
        folder: &Path,
        helpers: Option<&Path>,
        start: Start,
        tools: &Tools,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let (send, events) = mpsc::channel();
        let mut run = Self {
            events,
            input: Arc::default(),
            group: None,
            stopped: Arc::default(),
            gone: Arc::default(),
        };
        let tell = move |event| {
            let _ = send.send(event);
            wake();
        };
        let spawned = tools
            .command(agent, helpers)
            .ok_or_else(|| format!("{} is not installed", agent.name()))
            .and_then(|mut command| {
                command
                    .args(&start.args)
                    .current_dir(folder)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                launch_group(&mut command)
            });
        let (mut child, group) = match spawned {
            Ok(child) => child,
            Err(error) => {
                run.gone.store(true, Ordering::Relaxed);
                tell(Event::Ended(Err(Failure::Other(error))));
                return run;
            }
        };
        run.group = group.as_ref().cloned();
        let (input, stopped) = (run.input.clone(), run.stopped.clone());
        let gone = run.gone.clone();
        *input.lock().expect("no thread panics with the lock") = child.stdin.take();
        // The agent may not read before it has written, so writing does not hold up reading.
        std::thread::spawn({
            let input = input.clone();
            move || {
                let mut input = input.lock().expect("no thread panics with the lock");
                if let Some(to) = input.as_mut() {
                    // A program that ended already tells why on its own.
                    let _ = to.write_all(start.input.as_bytes());
                    let _ = to.flush();
                }
                if !start.talks {
                    *input = None;
                }
            }
        });
        let mut reader = start.reader;
        std::thread::spawn(move || {
            let complaints = complaints(&mut child);
            let from = child.stdout.take().expect("stdout is piped");
            let mut end = None;
            for line in BufReader::new(from).split(b'\n').map_while(Result::ok) {
                let Ok(line) = serde_json::from_slice::<Value>(&line) else {
                    continue;
                };
                for event in reader.read(&line) {
                    match event {
                        Event::Ended(how) => end = Some(how),
                        event => tell(event),
                    }
                }
                if end.is_some() {
                    break;
                }
            }
            // It only ends once nobody can say more.
            *input.lock().expect("no thread panics with the lock") = None;
            let success = part(&mut child);
            // A command that still runs could write to the project.
            if let Some(group) = group {
                kill(&group);
            }
            gone.store(true, Ordering::Relaxed);
            let end = match end {
                _ if stopped.load(Ordering::Relaxed) => Err(Failure::Stopped),
                Some(Err(Failure::Other(words))) if words.is_empty() => Err(said(complaints)),
                Some(end) => end,
                None if success => Ok(()),
                None => Err(said(complaints)),
            };
            tell(Event::Ended(end));
        });
        run
    }

    /// What happened since the last call.
    pub fn events(&self) -> impl Iterator<Item = Event> + '_ {
        self.events.try_iter()
    }

    pub fn answer(&self, ask: &Ask, reply: &Reply) {
        let answer = claude::answer(ask, reply);
        let mut input = self.input.lock().expect("no thread panics with the lock");
        if let Some(to) = input.as_mut() {
            let sent = writeln!(to, "{answer}").and_then(|()| to.flush());
            if let Err(error) = sent {
                tracing::warn!(%error, "the agent did not take the answer");
            }
        }
    }

    /// Ends the agent and all it started. [`Event::Ended`] follows when they are gone.
    pub fn stop(&self) {
        if self.gone.load(Ordering::Relaxed) || self.stopped.swap(true, Ordering::Relaxed) {
            return;
        }
        #[cfg(windows)]
        if let Some(group) = &self.group {
            kill(group);
        }
        #[cfg(unix)]
        self.terminate();
    }

    #[cfg(unix)]
    fn terminate(&self) {
        let Some(group) = self.group else { return };
        let _ = kill_process_group(group, Signal::TERM);
        let gone = self.gone.clone();
        std::thread::spawn(move || {
            let until = Instant::now() + PARTING;
            while Instant::now() < until {
                if gone.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            kill(&group);
        });
    }

    /// Stops and waits until no process is left.
    pub fn finish(&self) {
        self.stop();
        let until = Instant::now() + 2 * PARTING;
        while !self.gone.load(Ordering::Relaxed) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Waits for the end of a program that has nothing more to say. Returns whether it went well.
fn part(child: &mut Child) -> bool {
    let until = Instant::now() + PARTING;
    while Instant::now() < until {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

/// Keeps the end of what a program complains about.
fn complaints(child: &mut Child) -> JoinHandle<Vec<u8>> {
    let from = child.stderr.take().expect("stderr is piped");
    std::thread::spawn(move || {
        let (mut from, mut kept, mut part) = (from, Vec::new(), [0; 1024]);
        while let Ok(count @ 1..) = from.read(&mut part) {
            kept.extend_from_slice(&part[..count]);
            let extra = kept.len().saturating_sub(COMPLAINTS);
            kept.drain(..extra);
        }
        kept
    })
}

/// The failure a program complained about. Call it when no process is left to complain.
fn said(complaints: JoinHandle<Vec<u8>>) -> Failure {
    let kept = complaints.join().unwrap_or_default();
    failure(&String::from_utf8_lossy(&kept))
}

#[cfg(all(test, windows))]
#[test]
fn closing_the_windows_job_stops_the_agent() {
    const CHILD: &str = "EMOTION_AGENT_TEST_JOB_CHILD";
    if let Some(marker) = std::env::var_os(CHILD) {
        std::fs::write(&marker, "ready").unwrap();
        std::thread::sleep(Duration::from_secs(60));
        std::fs::write(marker, "finished").unwrap();
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("state");
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "run::closing_the_windows_job_stops_the_agent"])
        .env(CHILD, &marker)
        .stdout(Stdio::null());
    let (mut child, group) = launch_group(&mut command).unwrap();
    let group = group.unwrap();
    let ready = Instant::now() + Duration::from_secs(10);
    while std::fs::read_to_string(&marker).as_deref().ok() != Some("ready") {
        assert!(Instant::now() < ready && child.try_wait().unwrap().is_none());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(child.try_wait().unwrap().is_none());
    kill(&group);
    kill(&group);
    let until = Instant::now() + PARTING;
    while Instant::now() < until {
        // Windows may report exit code zero when the final job handle closes.
        // The child must be gone well before its natural 60-second completion.
        if child.try_wait().unwrap().is_some() {
            assert_eq!(std::fs::read_to_string(&marker).unwrap(), "ready");
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("the process outlived the job");
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use super::*;
    use crate::Agent;

    /// Runs a shell script in place of an agent.
    fn run(script: &str, folder: &Path) -> Run {
        // A process started meanwhile by another test holds the script open for writing, and
        // Linux does not run such a file.
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let program = folder.join("codex");
        std::fs::write(&program, format!("#!/bin/sh\n{script}")).unwrap();
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
        let turn = Turn {
            agent: Agent::Codex,
            folder: folder.into(),
            document: folder.join("project.json"),
            command: ("studio".into(), folder.into()),
            rules: String::new(),
            prompt: "hello".into(),
            model: None,
            effort: None,
            session: None,
        };
        let path = format!("{}:/bin:/usr/bin", folder.display());
        Run::start(&turn, &Tools::at(path), || {})
    }

    /// Every event up to the end.
    fn all(run: &Run) -> Vec<Event> {
        let mut events = Vec::new();
        while !matches!(events.last(), Some(Event::Ended(_))) {
            events.push(run.events.recv_timeout(Duration::from_secs(10)).unwrap());
        }
        events
    }

    #[test]
    fn a_turn_is_read_to_its_end() {
        let folder = tempfile::tempdir().unwrap();
        let script = r#"read -r prompt
            echo "not json"
            echo '{"type":"thread.started","thread_id":"t1"}'
            printf '{"type":"item.completed","item":{"type":"agent_message","text":"%s"}}\n' "$prompt"
            echo '{"type":"turn.completed"}'"#;
        assert_eq!(
            all(&run(script, folder.path())),
            [
                Event::Session("t1".into()),
                Event::Text("\n\nhello".into()),
                Event::Ended(Ok(())),
            ]
        );
    }

    #[test]
    fn a_program_that_fails_tells_why() {
        let folder = tempfile::tempdir().unwrap();
        let script = "echo 'Error: Not logged in. Run `codex login`.' >&2; exit 1";
        let events = all(&run(script, folder.path()));
        assert_eq!(events, [Event::Ended(Err(Failure::SignedOut))]);
    }

    #[test]
    fn stopping_ends_the_commands_of_an_agent_too() {
        let folder = tempfile::tempdir().unwrap();
        let late = folder.path().join("late");
        // The command ignores the polite signal.
        let script = format!(
            "(trap '' TERM; sleep 4; touch '{}') & echo '{{\"type\":\"thread.started\",\"thread_id\":\"t\"}}'; wait",
            late.display()
        );
        let run = run(&script, folder.path());
        assert!(run.events.recv_timeout(Duration::from_secs(10)).is_ok());
        run.stop();
        assert_eq!(all(&run), [Event::Ended(Err(Failure::Stopped))]);
        std::thread::sleep(Duration::from_secs(4));
        assert!(!late.exists());
    }
}
