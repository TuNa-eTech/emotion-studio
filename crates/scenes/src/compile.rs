//! Makes a program of a project's scenes with rustc alone.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use emotion_project::{Scenes, crate_files};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::engine::{Engine, Linker, MAC};

const PROFILE: &str = include_str!("compile.sb");
/// A scene takes a fraction of a second. This only ends what would never end.
const LIMIT: Duration = Duration::from_secs(120);
/// How many programs of a project stay, so that an undo finds the one from before.
const KEPT: usize = 6;

/// A mistake in the code of a scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Mistake {
    /// `src/scenes/bars.rs`, if it is somewhere.
    pub file: Option<String>,
    pub line: Option<u64>,
    pub message: String,
    /// All rustc says about it, with the code and hints.
    pub details: String,
}

impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.file, self.line) {
            (Some(file), Some(line)) => write!(f, "{file}:{line}: {}", self.message),
            _ => f.write_str(&self.message),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Rust scenes need the scene engine, which is not installed.")]
    NoEngine,
    #[error("{}", first(.0))]
    Code(Vec<Mistake>),
    #[error("Cannot compile the scenes: {0}")]
    Failed(String),
}

fn first(mistakes: &[Mistake]) -> String {
    let more = match mistakes.len() {
        0 | 1 => String::new(),
        n => format!(" (and {} more)", n - 1),
    };
    let first = mistakes.first().map(Mistake::to_string);
    first.unwrap_or_default() + &more
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

/// The compiled scenes of a project.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub path: PathBuf,
    pub engine: Engine,
    /// Changes with the code and the engine.
    pub key: String,
}

fn home(cache: &Path) -> PathBuf {
    cache.join("scenes")
}

fn key(engine: &Engine, scenes: &Scenes) -> String {
    let mut hash = Sha256::new();
    let mut add = |text: &str| {
        hash.update((text.len() as u64).to_le_bytes());
        hash.update(text);
    };
    add(&engine.id);
    crate_files(scenes).iter().for_each(|(_, text)| add(text));
    for (name, code) in scenes {
        add(name);
        add(code);
    }
    let hash = hash.finalize();
    hash[..12]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn program(engine: &Engine, cache: &Path, key: String) -> Option<Program> {
    let path = home(cache).join(&key).join("film");
    let engine = engine.clone();
    path.is_file().then_some(Program { path, engine, key })
}

/// The program for exactly these scenes, if it is compiled. `cache` is that of the project.
pub fn ready(scenes: &Scenes, cache: &Path) -> Option<Program> {
    let engine = Engine::find()?;
    program(engine, cache, key(engine, scenes))
}

/// Remember the program actually selected for preview, including a cached Undo.
/// Background compilations (including stale agent drafts) never select a program.
pub fn select(scenes: &Scenes, cache: &Path) -> Option<Program> {
    let current = ready(scenes, cache)?;
    let dir = home(cache);
    // Only the editor updates the pointer. Workers may still be drawing older jobs.
    if let Ok(temp) = tempfile::NamedTempFile::new_in(&dir)
        && fs::write(temp.path(), &current.key).is_ok()
    {
        let _ = temp.persist(dir.join("last"));
    }
    Some(current)
}

/// Read the current program or the editor's last good selection.
pub fn latest(scenes: &Scenes, cache: &Path) -> Option<Program> {
    if scenes.is_empty() {
        return None;
    }
    if let Some(current) = ready(scenes, cache) {
        return Some(current);
    }
    let key = fs::read_to_string(home(cache).join("last")).ok()?;
    if key.len() != 24 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    program(Engine::find()?, cache, key)
}

/// Compiles the scenes, unless that has been done.
pub fn build(scenes: &Scenes, cache: &Path) -> Result<Program, Error> {
    build_until(scenes, cache, || false)
}

/// As for build, but stop waiting for the cache and kill rustc on cancellation.
pub fn build_until(
    scenes: &Scenes,
    cache: &Path,
    stopped: impl Fn() -> bool,
) -> Result<Program, Error> {
    let engine = Engine::find().ok_or(Error::NoEngine)?;
    let key = key(engine, scenes);
    if let Some(program) = program(engine, cache, key.clone()) {
        return Ok(program);
    }
    let home = home(cache);
    fs::create_dir_all(&home)?;
    let home = home.canonicalize()?;
    // The command line tool can compile the same project at the same time.
    let lock = File::create(home.join("lock"))?;
    loop {
        if stopped() {
            return Err(io::Error::from(io::ErrorKind::Interrupted).into());
        }
        match lock.try_lock() {
            Ok(()) => break,
            Err(fs::TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        }
    }
    if let Some(program) = program(engine, cache, key.clone()) {
        return Ok(program);
    }

    // Always the same folder: rustc starts over when it changes.
    let work = home.join("work");
    write_crate(&work, scenes)?;
    let new = home.join("film.new");
    compile(engine, &work, &new, &stopped)?;

    let folder = home.join(&key);
    fs::create_dir_all(&folder)?;
    fs::rename(&new, folder.join("film"))?;
    prune(&home);
    program(engine, cache, key).ok_or_else(|| Error::Failed("the program is gone".into()))
}

fn write_crate(work: &Path, scenes: &Scenes) -> io::Result<()> {
    let folder = work.join("src/scenes");
    fs::create_dir_all(&folder)?;
    for item in fs::read_dir(&folder)? {
        let path = item?.path();
        let name = path.file_stem().and_then(|name| name.to_str());
        if name.is_none_or(|name| name != "mod" && !scenes.contains_key(name)) {
            fs::remove_file(path)?;
        }
    }
    for (file, text) in crate_files(scenes) {
        fs::write(work.join(file), text)?;
    }
    for (name, code) in scenes {
        fs::write(folder.join(format!("{name}.rs")), code.as_bytes())?;
    }
    Ok(())
}

/// Removes the programs that have not been made or found again for the longest time.
fn prune(home: &Path) {
    let items = fs::read_dir(home).into_iter().flatten().flatten();
    let mut programs: Vec<_> = items
        .filter_map(|item| {
            let film = item.path().join("film").metadata().ok()?;
            Some((film.modified().ok()?, item.path()))
        })
        .collect();
    programs.sort();
    let much = programs.len().saturating_sub(KEPT);
    for (_, folder) in &programs[..much] {
        let _ = fs::remove_dir_all(folder);
    }
}

fn compile(
    engine: &Engine,
    work: &Path,
    output: &Path,
    stopped: &dyn Fn() -> bool,
) -> Result<(), Error> {
    let mut last = Error::Failed("there is no linker".into());
    for linker in engine.linkers() {
        let _ = fs::remove_file(output);
        let mut command = rustc(engine, work, output, *linker);
        let result = run(&mut command, LIMIT, stopped)?;
        if result.status.success() && output.is_file() {
            return Ok(());
        }
        let found = mistakes(&result.said);
        if found.iter().any(|mistake| mistake.file.is_some()) {
            return Err(Error::Code(found));
        }
        // Nothing in the code, so it is the linker.
        let said = match found.first() {
            Some(mistake) => mistake.details.clone(),
            None => format!("rustc ended with {}: {}", result.status, result.said),
        };
        last = Error::Failed(said);
    }
    Err(last)
}

/// The command that compiles the crate in `work`. rustc gets only what it needs to know.
pub fn rustc(engine: &Engine, work: &Path, output: &Path, linker: Linker) -> Command {
    let program = engine.toolchain().join("bin/rustc");
    let mut command = if MAC {
        let mut sandbox = Command::new("/usr/bin/sandbox-exec");
        let folders = [
            ("ENGINE", engine.root.as_path()),
            ("WORK", output.parent().unwrap_or(work)),
        ];
        for (name, path) in folders {
            sandbox.args(["-D", &format!("{name}={}", path.display())]);
        }
        sandbox.args(["-p", PROFILE]).arg(program);
        sandbox
    } else {
        Command::new(program)
    };
    command
        .current_dir(work)
        .env_clear()
        .env("CARGO_MANIFEST_DIR", work)
        .env("TMPDIR", output.parent().unwrap_or(work))
        .env("MACOSX_DEPLOYMENT_TARGET", "13.0");
    match linker {
        Linker::Own => command
            .env("PATH", "/var/empty")
            .env("SDKROOT", engine.stubs())
            .env("DEVELOPER_DIR", "/var/empty"),
        Linker::System => command.env("PATH", std::env::var_os("PATH").unwrap_or_default()),
    };

    let work = output.with_extension("incremental");
    command
        .args(["src/main.rs", "--crate-name=film", "--edition=2024"])
        .args(["-Copt-level=3", "-Cprefer-dynamic", "--error-format=json"])
        .arg(format!("-Cincremental={}", work.display()))
        .arg(format!("-Ldependency={}", engine.sdk().display()))
        .arg(format!(
            "--extern=emotion_engine={}",
            engine.library().display()
        ));
    for entry in fs::read_dir(engine.sdk()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Not libfframes_media-*.rmeta and the like.
        if name.starts_with("libfframes-") && name.ends_with(".rmeta") {
            command.arg(format!("--extern=fframes={}", entry.path().display()));
        }
    }

    let rpaths = [engine.sdk(), engine.standard_library()];
    match linker {
        Linker::Own => {
            let stubs = engine.stubs();
            command
                .arg(format!("-Clinker={}", engine.own_linker().display()))
                .arg("-Clinker-flavor=ld64.lld");
            let mut link = vec!["-undefined".into(), "dynamic_lookup".into()];
            // Only libSystem stays: the engine brings what it needs itself.
            link.extend(["-dead_strip_dylibs".into(), "-needed-lSystem".into()]);
            link.push(format!("-L{}", stubs.join("usr/lib").display()));
            let frameworks = stubs.join("System/Library/Frameworks");
            link.push(format!("-F{}", frameworks.display()));
            for path in rpaths {
                link.extend(["-rpath".into(), path.display().to_string()]);
            }
            command.args(link.iter().map(|arg| format!("-Clink-arg={arg}")));
        }
        Linker::System => {
            let links = rpaths.map(|path| format!("-Clink-arg=-Wl,-rpath,{}", path.display()));
            command.args(links);
        }
    }
    command.arg("-o").arg(output);
    command
}

struct Ended {
    status: ExitStatus,
    /// Its standard error.
    said: String,
}

fn run(command: &mut Command, limit: Duration, stopped: &dyn Fn() -> bool) -> io::Result<Ended> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut pipe = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut said = Vec::new();
        if let Some(pipe) = &mut pipe {
            let _ = pipe.read_to_end(&mut said);
        }
        String::from_utf8_lossy(&said).into_owned()
    });
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let cancelled = stopped();
        if cancelled || started.elapsed() > limit {
            child.kill()?;
            child.wait()?;
            return Err(io::Error::from(if cancelled {
                io::ErrorKind::Interrupted
            } else {
                io::ErrorKind::TimedOut
            }));
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let said = reader.join().unwrap_or_default();
    Ok(Ended { status, said })
}

fn mistakes(messages: &str) -> Vec<Mistake> {
    let messages = messages
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|message| message["level"] == "error");
    let mut mistakes: Vec<Mistake> = messages
        .map(|message| {
            let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
            let mut spans = message["spans"].as_array().into_iter().flatten();
            let place = spans.find(|span| span["is_primary"] == true);
            let (file, line) = place.map_or((None, None), written);
            Mistake {
                file,
                line,
                message: text(&message["message"]),
                details: text(&message["rendered"]),
            }
        })
        .collect();
    // "aborting due to 2 previous errors" says nothing next to them.
    if mistakes.iter().any(|mistake| mistake.file.is_some()) {
        mistakes.retain(|mistake| mistake.file.is_some());
    }
    mistakes
}

/// Where somebody wrote the code of a span, which can come out of a macro.
fn written(span: &Value) -> (Option<String>, Option<u64>) {
    let mut span = span;
    while !span["file_name"]
        .as_str()
        .is_some_and(|f| f.starts_with("src/"))
        && span["expansion"]["span"].is_object()
    {
        span = &span["expansion"]["span"];
    }
    let file = span["file_name"].as_str().map(str::to_owned);
    (file, span["line_start"].as_u64())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mistake_says_where_it_is_and_a_warning_is_none() {
        let messages = r#"{"level":"warning","message":"unused","spans":[]}
{"level":"error","message":"no method","rendered":"error: no method","spans":[{"is_primary":false,"file_name":"src/b.rs","line_start":1},{"is_primary":true,"file_name":"src/a.rs","line_start":7}]}
{"level":"error","message":"in a macro","spans":[{"is_primary":true,"file_name":"/lib/m.rs","line_start":1,"expansion":{"span":{"file_name":"src/a.rs","line_start":9}}}]}
{"level":"error","message":"aborting","spans":[]}"#;
        let found: Vec<_> = mistakes(messages).iter().map(Mistake::to_string).collect();
        assert_eq!(found, ["src/a.rs:7: no method", "src/a.rs:9: in a macro"]);
        let error = Error::Code(mistakes(messages));
        assert_eq!(error.to_string(), "src/a.rs:7: no method (and 1 more)");
    }

    #[test]
    fn the_key_changes_with_every_part() {
        let engine = |id: &str| Engine {
            root: "/".into(),
            id: id.into(),
            host: String::new(),
        };
        let scenes = |list: &[(&str, &str)]| -> Scenes {
            let list = list.iter();
            list.map(|(name, code)| ((*name).into(), (*code).into()))
                .collect()
        };
        let keys = [
            key(&engine("1"), &scenes(&[("a", "bc")])),
            key(&engine("2"), &scenes(&[("a", "bc")])),
            key(&engine("1"), &scenes(&[("ab", "c")])),
            key(&engine("1"), &scenes(&[("a", "bc"), ("b", "")])),
        ];
        let unlike: std::collections::BTreeSet<_> = keys.iter().collect();
        assert_eq!(unlike.len(), keys.len());
        assert_eq!(keys[0], key(&engine("1"), &scenes(&[("a", "bc")])));
    }

    #[test]
    fn stop_interrupts_a_compiler_process() {
        let mut sleep = Command::new("sleep");
        let result = run(sleep.arg("30"), LIMIT, &|| true);
        assert!(matches!(result,Err(e) if e.kind()==io::ErrorKind::Interrupted));
    }

    #[test]
    fn what_never_ends_is_stopped() {
        let started = Instant::now();
        let mut sleep = Command::new("sleep");
        let result = run(sleep.arg("30"), Duration::from_millis(50), &|| false);
        assert!(result.is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
