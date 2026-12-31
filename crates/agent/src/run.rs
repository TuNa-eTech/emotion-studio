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
    native: Option<Arc<Mailbox>>,
    events: mpsc::Receiver<Event>,
    input: Arc<Mutex<Option<ChildStdin>>>,
    /// Started by the agent too: its commands.
    group: Option<Group>,
    stopped: Arc<AtomicBool>,
    /// Set once no process is left.
    gone: Arc<AtomicBool>,
}

type Pending = Option<(String, mpsc::Sender<Reply>)>;

#[derive(Default)]
struct Mailbox {
    pending: Mutex<Pending>,
    changed: std::sync::Condvar,
}

impl Mailbox {
    fn pending(&self) -> std::sync::MutexGuard<'_, Pending> {
        self.pending
            .lock()
            .expect("no worker callback holds the mailbox lock")
    }
}

/// The worker's end of a native run. Only this run can answer its questions.
/// Work runs on one thread and cooperates with Stop. Check [`Self::stopped`]
/// between steps and bound any blocking I/O that cannot use [`Self::wait`].
pub struct Link {
    mail: Arc<Mailbox>,
    stopped: Arc<AtomicBool>,
    events: mpsc::Sender<Event>,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Link {
    /// True once the person stopped the run or the app dropped it.
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// Waits up to `duration`. Returns true on Stop, including an earlier Stop.
    pub fn wait(&self, duration: Duration) -> bool {
        let _guard = self
            .mail
            .changed
            .wait_timeout_while(self.mail.pending(), duration, |_| !self.stopped())
            .expect("the wait predicate only reads the stop flag");
        self.stopped()
    }

    /// Sends an update and wakes the app. The run itself sends the only
    /// [`Event::Ended`], so attempts to send it here are ignored.
    pub fn tell(&self, event: Event) {
        if !matches!(event, Event::Ended(_)) {
            let _ = self.events.send(event);
            (self.wake)();
        }
    }

    /// Asks the person and waits for the first answer. Returns `None` on Stop
    /// or if a question is already pending. No timeout while the person decides.
    pub fn ask(&self, about: crate::About) -> Option<Reply> {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = format!("native-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let (tx, rx) = mpsc::channel();
        {
            let mut pending = self.mail.pending();
            if self.stopped() || pending.is_some() {
                return None;
            }
            *pending = Some((id.clone(), tx));
        }
        self.tell(Event::Asks(Ask {
            id,
            input: Value::Null,
            about,
        }));
        rx.recv().ok().filter(|_| !self.stopped())
    }
}

impl Run {
    /// Runs one turn on a worker thread. `wake` must be quick and safe to
    /// call from that thread. The terminal event follows even a panic.
    ///
    /// Stop is cooperative. The worker must heed
    /// [`Link::stopped`], interrupt waits and finish its own cleanup, including
    /// settling any charges. [`Run::finish`] waits only up to its normal limit.
    pub fn native(
        wake: impl Fn() + Send + Sync + 'static,
        work: impl FnOnce(&Link) -> Result<(), Failure> + Send + 'static,
    ) -> Self {
        let (tx, events) = mpsc::channel();
        let mail = Arc::<Mailbox>::default();
        let run = Self {
            events,
            native: Some(mail.clone()),
            input: Arc::default(),
            group: None,
            stopped: Arc::default(),
            gone: Arc::default(),
        };
        let gone = run.gone.clone();
        let link = Link {
            mail,
            stopped: run.stopped.clone(),
            events: tx,
            wake: Box::new(wake),
        };
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&link)))
                .unwrap_or_else(|_| {
                    Err(Failure::Other("The assistant stopped unexpectedly.".into()))
                });
            {
                let _guard = link.mail.pending();
                let _ = link.events.send(Event::Ended(if link.stopped() {
                    Err(Failure::Stopped)
                } else {
                    result
                }));
            }
            gone.store(true, Ordering::Release);
            (link.wake)();
        });
        run
    }

    /// Starts an agent. `wake` is called from another thread when there are events. A start that
    /// fails is told as an event too.
    pub fn start(turn: &Turn, tools: &Tools, wake: impl Fn() + Send + 'static) -> Self {
        if turn.agent.cli().is_none() {
            let wake = std::sync::Mutex::new(wake);
            return Self::native(
                move || {
                    if let Ok(w) = wake.lock() {
                        w()
                    }
                },
                |_| {
                    Err(Failure::Other(
                        "Emotion requires an account session.".into(),
                    ))
                },
            );
        }
        Self::launch(
            turn.agent,
            &turn.folder,
            turn.helpers(),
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
            native: None,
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
                // Claude redirects shell output through TMPDIR. Give this turn a
                // private scratch directory instead of exposing the user's temp files.
                if agent == Agent::Claude
                    && let Some(helpers) = helpers
                {
                    let scratch = helpers.join("scratch");
                    std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
                    command
                        .env("TMPDIR", &scratch)
                        .env("CLAUDE_CODE_TMPDIR", scratch);
                }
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
        if let Some(mail) = &self.native {
            let mut pending = mail.pending();
            if let Some((_, send)) = pending.take_if(|(id, _)| id == &ask.id) {
                let _ = send.send(reply.clone());
            }
            return;
        }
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
        if let Some(mail) = &self.native {
            let mut pending = mail.pending();
            self.stopped.store(true, Ordering::Release);
            pending.take();
            mail.changed.notify_all();
            return;
        }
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

    /// Stops and waits up to twice the parting interval for the process or worker.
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
            verified_project: false,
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

#[cfg(test)]
mod native_tests {
    use super::*;
    use crate::About;
    #[test]
    fn only_the_current_question_accepts_one_answer() {
        let run = Run::native(
            || {},
            |link| {
                assert_eq!(link.ask(About::Questions(vec![])), Some(Reply::Allow));
                assert_eq!(link.ask(About::Questions(vec![])), None);
                Ok(())
            },
        );
        let next = || run.events.recv_timeout(Duration::from_secs(1)).unwrap();
        let Event::Asks(q) = next() else { panic!() };
        run.answer(&q, &Reply::Allow);
        assert!(matches!(next(), Event::Asks(_)));
        run.answer(&q, &Reply::Refuse);
        run.stop();
        assert_eq!(next(), Event::Ended(Err(Failure::Stopped)));
    }

    #[test]
    fn panic_ends_once() {
        let run = Run::native(
            || {},
            |link| {
                link.tell(Event::Ended(Ok(())));
                panic!()
            },
        );
        assert!(matches!(
            run.events.recv().unwrap(),
            Event::Ended(Err(Failure::Other(_)))
        ));
        assert!(run.events.recv().is_err());
    }
}
