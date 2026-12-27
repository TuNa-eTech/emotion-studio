//! Runs the program of a project and asks it for pictures.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use emotion_project::Files;

use crate::compile::Program;
use crate::engine::MAC;
use crate::reel::Layer;
use crate::wire::{Ask, Reply, SERVE, VERSION};

const PROFILE: &str = include_str!("scene.sb");
/// Starting includes loading the engine, which macOS checks the first time.
const START: Duration = Duration::from_secs(30);
/// For one picture. A slow scene takes a second; what takes longer hangs.
const FRAME: Duration = Duration::from_secs(10);
/// Programs of one project at the same time. An export draws on several threads.
const MOST: usize = 4;
/// Lines of a program's standard error that are kept to explain a crash.
const LINES: usize = 20;
/// No picture is larger: 8K.
const LARGEST: u64 = 7680 * 7680 * 4;

/// The running programs of a project, started when they are needed.
pub struct Hosts {
    pub program: Program,
    files: Arc<Files>,
    state: Mutex<State>,
    free: Condvar,
}

#[derive(Default)]
struct State {
    idle: Vec<Host>,
    running: usize,
}

/// Why there is no picture.
#[derive(Debug)]
pub(crate) enum Trouble {
    /// The scene failed at this frame. The next one can be fine.
    Frame(String),
    /// The program hung or crashed.
    Program(String),
}

impl Hosts {
    pub fn new(program: Program, files: Arc<Files>) -> Arc<Self> {
        Arc::new(Self {
            program,
            files,
            state: Mutex::default(),
            free: Condvar::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Draws with a program that is free. `open` is the message for the reel with this id.
    pub(crate) fn draw(
        &self,
        reel: u64,
        open: &str,
        frame: u32,
        light: bool,
    ) -> Result<Layer, Trouble> {
        let mut state = self.lock();
        let idle = loop {
            // Rather one that has the reel open.
            let same = state.idle.iter().position(|host| host.reel == Some(reel));
            if let Some(host) = same
                .map(|at| state.idle.swap_remove(at))
                .or_else(|| state.idle.pop())
            {
                break Some(host);
            }
            if state.running < MOST {
                break None;
            }
            state = self
                .free
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        };
        state.running += 1;
        drop(state);

        let result = self.draw_with(idle, reel, open, frame, light);
        let mut state = self.lock();
        state.running -= 1;
        let result = result.map(|(host, drawn)| {
            state.idle.push(host);
            drawn
        });
        drop(state);
        self.free.notify_one();
        result?
    }

    /// Gives the program back if it can go on.
    fn draw_with(
        &self,
        idle: Option<Host>,
        reel: u64,
        open: &str,
        frame: u32,
        light: bool,
    ) -> Result<(Host, Result<Layer, Trouble>), Trouble> {
        let mut host = match idle {
            Some(host) => host,
            None => Host::start(&self.program, &self.files)?,
        };
        if host.reel != Some(reel) {
            host.say(open)?;
            match host.reply(START)? {
                (Reply::Opened, _) => host.reel = Some(reel),
                (Reply::Failed(why), _) => return Err(Trouble::Program(why)),
                _ => return Err(host.confused()),
            }
        }
        let ask = serde_json::to_string(&Ask::Frame { frame, light });
        host.say(&ask.map_err(|e| Trouble::Program(e.to_string()))?)?;
        match host.reply(FRAME)? {
            (Reply::Frame { width, height }, rgba) => Ok((
                host,
                Ok(Layer {
                    width,
                    height,
                    rgba,
                }),
            )),
            (Reply::Failed(why), _) => Ok((host, Err(Trouble::Frame(why)))),
            _ => Err(host.confused()),
        }
    }
}

/// One running program. Dropping it stops the program.
struct Host {
    child: Child,
    asks: ChildStdin,
    replies: Receiver<(Reply, Vec<u8>)>,
    errors: Arc<Mutex<VecDeque<String>>>,
    /// What it draws from.
    reel: Option<u64>,
    /// The only folder it may write to.
    _scratch: tempfile::TempDir,
}

impl Host {
    fn start(program: &Program, files: &Files) -> Result<Self, Trouble> {
        let failed = |e: io::Error| Trouble::Program(format!("cannot start the scenes: {e}"));
        let scratch = tempfile::Builder::new()
            .prefix("emotion-scene-")
            .tempdir()
            .map_err(failed)?;
        let mut child = command(program, files, scratch.path())
            .and_then(|mut command| command.spawn())
            .map_err(failed)?;
        let gone = || failed(io::ErrorKind::BrokenPipe.into());
        let asks = child.stdin.take().ok_or_else(gone)?;
        let said = child.stdout.take().ok_or_else(gone)?;
        let wrong = child.stderr.take().ok_or_else(gone)?;

        let (sender, replies) = channel();
        std::thread::spawn(move || listen(said, &sender));
        let errors = Arc::new(Mutex::new(VecDeque::new()));
        std::thread::spawn({
            let errors = errors.clone();
            move || {
                for line in BufReader::new(wrong).lines().map_while(Result::ok) {
                    let mut lines = errors.lock().unwrap_or_else(PoisonError::into_inner);
                    lines.push_back(line);
                    if lines.len() > LINES {
                        lines.pop_front();
                    }
                }
            }
        });
        let host = Self {
            child,
            asks,
            replies,
            errors,
            reel: None,
            _scratch: scratch,
        };
        match host.reply(START)? {
            (Reply::Hello(VERSION), _) => Ok(host),
            (Reply::Hello(_), _) => Err(Trouble::Program(
                "the engine is from another version of the app".into(),
            )),
            _ => Err(host.confused()),
        }
    }

    fn say(&mut self, line: &str) -> Result<(), Trouble> {
        let sent = writeln!(self.asks, "{line}").and_then(|()| self.asks.flush());
        sent.map_err(|_| self.crashed())
    }

    fn reply(&self, limit: Duration) -> Result<(Reply, Vec<u8>), Trouble> {
        self.replies
            .recv_timeout(limit)
            .map_err(|error| match error {
                RecvTimeoutError::Disconnected => self.crashed(),
                RecvTimeoutError::Timeout => {
                    Trouble::Program(format!("no picture after {} seconds", limit.as_secs()))
                }
            })
    }

    fn crashed(&self) -> Trouble {
        // The last words arrive on another thread.
        std::thread::sleep(Duration::from_millis(20));
        let lines = self.errors.lock().unwrap_or_else(PoisonError::into_inner);
        let said: Vec<&str> = lines.iter().map(String::as_str).collect();
        Trouble::Program(match said.is_empty() {
            true => "the program ended".into(),
            false => format!("the program ended: {}", said.join("\n")),
        })
    }

    fn confused(&self) -> Trouble {
        Trouble::Program("the program gave a wrong answer".into())
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Reads replies until the program ends or says what no reply is.
fn listen(said: impl Read, sender: &Sender<(Reply, Vec<u8>)>) {
    let mut said = BufReader::with_capacity(1 << 16, said);
    let mut line = String::new();
    loop {
        line.clear();
        match (&mut said).take(1 << 20).read_line(&mut line) {
            Ok(length) if length > 0 => {}
            _ => return,
        }
        let Ok(reply) = serde_json::from_str::<Reply>(&line) else {
            return;
        };
        let mut pixels = Vec::new();
        if let Reply::Frame { width, height } = reply {
            let size = u64::from(width) * u64::from(height) * 4;
            if size > LARGEST {
                return;
            }
            pixels.reserve_exact(size as usize);
            let read = (&mut said).take(size).read_to_end(&mut pixels);
            if read.is_err() || pixels.len() as u64 != size {
                return;
            }
        }
        if sender.send((reply, pixels)).is_err() {
            return;
        }
    }
}

fn command(program: &Program, files: &Files, scratch: &std::path::Path) -> io::Result<Command> {
    // The sandbox compares real paths.
    let real = |path: &std::path::Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let film = program.path.canonicalize()?;
    let scratch = scratch.canonicalize()?;
    let (assets, cache) = (real(&files.assets), real(&files.cache));
    let mut command = if MAC {
        let mut sandbox = Command::new("/usr/bin/sandbox-exec");
        let folders = [
            ("PROGRAM", film.clone()),
            ("ASSETS", assets.clone()),
            ("CACHE", cache.clone()),
            ("OUT", scratch.clone()),
            ("SDK", program.engine.sdk()),
            ("TOOLCHAIN", program.engine.toolchain()),
        ];
        for (name, path) in folders {
            sandbox.args(["-D", &format!("{name}={}", path.display())]);
        }
        sandbox.args(["-p", PROFILE]).arg(film);
        sandbox
    } else {
        Command::new(film)
    };
    command
        .arg(SERVE)
        .arg(assets)
        .arg(cache)
        // Nothing the person has in their environment, such as keys, is for a scene.
        .env_clear()
        .env("TMPDIR", &scratch)
        .current_dir(&scratch)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(command)
}
