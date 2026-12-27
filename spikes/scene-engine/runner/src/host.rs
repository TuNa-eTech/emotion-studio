//! Runs a compiled project in a process of its own, on a Mac in a sandbox.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use crate::Result;
use crate::bundle::{Bundle, MAC};

const PROFILE: &str = include_str!("../scene.sb");
const LIMIT: Duration = Duration::from_secs(120);

pub struct Host<'a> {
    pub bundle: &'a Bundle,
    pub project: PathBuf,
    pub program: PathBuf,
    /// The only folder the project may write to.
    pub out: PathBuf,
    pub sandboxed: bool,
}

/// `name=value` lines.
pub type Facts = BTreeMap<String, String>;

impl<'a> Host<'a> {
    pub fn new(bundle: &'a Bundle, work: &Path) -> Self {
        Self {
            bundle,
            project: work.join("project"),
            program: work.join("film"),
            out: work.join("host"),
            sandboxed: false,
        }
    }

    fn command(&self) -> Command {
        let mut command = if self.sandboxed && MAC {
            let mut sandbox = Command::new("/usr/bin/sandbox-exec");
            let folders = [
                ("PROGRAM", &self.program),
                ("PROJECT", &self.project),
                ("OUT", &self.out),
                ("SDK", &self.bundle.sdk()),
                ("TOOLCHAIN", &self.bundle.toolchain()),
            ];
            for (name, path) in folders {
                sandbox.args(["-D", &format!("{name}={}", path.display())]);
            }
            sandbox.args(["-p", PROFILE]).arg(&self.program);
            sandbox
        } else {
            Command::new(&self.program)
        };
        command.env_clear().env("TMPDIR", &self.out);
        command.current_dir(&self.project);
        command
    }

    /// Waits for a command and reads what it says.
    pub fn ask<S: AsRef<OsStr>>(&self, args: &[S]) -> Result<Facts> {
        fs::create_dir_all(&self.out)?;
        let (said, wrong) = (self.out.join("stdout"), self.out.join("stderr"));
        let mut child = self
            .command()
            .args(args)
            .stdin(Stdio::null())
            .stdout(File::create(&said)?)
            .stderr(File::create(&wrong)?)
            .spawn()?;
        let status = finish(&mut child, LIMIT)?;
        if !status.success() {
            let text = fs::read_to_string(&wrong)?;
            let last: Vec<_> = text.lines().rev().take(3).collect();
            let last: Vec<_> = last.into_iter().rev().collect();
            return Err(format!("{status}: {}", last.join(" ")).into());
        }
        Ok(facts(&fs::read_to_string(&said)?))
    }

    pub fn look(&self) -> Result<Facts> {
        let timeline = self.project.join("project.json");
        self.ask(&[OsStr::new("look"), timeline.as_os_str()])
    }

    pub fn serve(&self, timeline: &str) -> Result<Serving> {
        fs::create_dir_all(&self.out)?;
        let started = Instant::now();
        let mut child = self
            .command()
            .arg("serve")
            .arg(self.project.join(timeline))
            .arg(self.out.join("frame"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let questions = child.stdin.take().ok_or("no stdin")?;
        let said = child.stdout.take().ok_or("no stdout")?;
        let (sender, answers) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(said).lines().map_while(|line| line.ok()) {
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
        let mut serving = Serving {
            child,
            questions,
            answers,
            ready: Duration::ZERO,
        };
        if serving.answer(Duration::from_secs(20)) != Answer::Said("ready".into()) {
            return Err("the project did not get ready".into());
        }
        serving.ready = started.elapsed();
        Ok(serving)
    }
}

/// A project that draws what it is asked for. Dropping it stops the process.
pub struct Serving {
    child: Child,
    questions: ChildStdin,
    answers: Receiver<String>,
    pub ready: Duration,
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    Said(String),
    /// The process is gone.
    Ended,
    Silent,
}

impl Serving {
    pub fn frame(&mut self, frame: usize, limit: Duration) -> Answer {
        if writeln!(self.questions, "{frame}").is_err() {
            return Answer::Ended;
        }
        self.answer(limit)
    }

    fn answer(&self, limit: Duration) -> Answer {
        use std::sync::mpsc::RecvTimeoutError::{Disconnected, Timeout};
        match self.answers.recv_timeout(limit) {
            Ok(line) => Answer::Said(line),
            Err(Disconnected) => Answer::Ended,
            Err(Timeout) => Answer::Silent,
        }
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Waits for a process, and stops it when it takes too long.
pub fn finish(child: &mut Child, limit: Duration) -> Result<std::process::ExitStatus> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if started.elapsed() > limit {
            child.kill()?;
            child.wait()?;
            return Err(format!("no end after {} s", limit.as_secs()).into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn facts(text: &str) -> Facts {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

pub fn fact<'a>(facts: &'a Facts, name: &str) -> &'a str {
    facts.get(name).map_or("", String::as_str)
}

pub fn number(facts: &Facts, name: &str) -> Result<f64> {
    let value = fact(facts, name);
    let number = value.parse().map_err(|_| format!("{name} is {value:?}"))?;
    Ok(number)
}

/// Copies the project, so that the checks can change it.
pub fn copy_project(here: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to.join("src"))?;
    for file in [
        "Cargo.toml",
        "project.json",
        "mistakes.json",
        "src/main.rs",
        "src/scenes.rs",
    ] {
        fs::copy(here.join("film").join(file), to.join(file))?;
    }
    Ok(())
}
