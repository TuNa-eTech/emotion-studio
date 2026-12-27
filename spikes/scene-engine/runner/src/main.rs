//! Checks whether Emotion Studio can compile a project's Rust scenes on the user's machine.
//! See ../README.md.

mod app;
mod bundle;
mod compile;
mod host;

use std::fs;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::Duration;

use app::Signer;
use bundle::{Bundle, Linker, MAC};
use compile::compile;
use host::{Answer, Host, fact, number};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// One frame at 30 frames per second.
const FRAME_MS: f64 = 1000.0 / 30.0;
const REBUILD: Duration = Duration::from_secs(1);

enum Outcome {
    Pass(String),
    Fail(String),
    /// Not tried, so nothing is known.
    Skip(String),
}

struct Check {
    id: &'static str,
    what: &'static str,
    outcome: Outcome,
}

#[derive(Default)]
struct Checks(Vec<Check>);

impl Checks {
    /// Returns whether the check did not fail.
    fn add(&mut self, id: &'static str, what: &'static str, outcome: Result<Outcome>) -> bool {
        let outcome = outcome.unwrap_or_else(|error| Outcome::Fail(error.to_string()));
        let (word, text) = words(&outcome);
        println!("{word} {id} {what}: {text}");
        let failed = matches!(outcome, Outcome::Fail(_));
        self.0.push(Check { id, what, outcome });
        !failed
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        ["inside", work, linker, sandbox] => {
            app::inside(Path::new(work), linker, sandbox).map(|()| true)
        }
        [] => all(false),
        ["--reuse"] => all(true),
        _ => Err("usage: cargo run --release -p runner [-- --reuse]".into()),
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Runs a command and returns what it prints.
pub fn run(command: &mut Command) -> Result<String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let output = command
        .output()
        .map_err(|error| format!("{name}: {error}"))?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{name}: {}: {}", output.status, text.trim()).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn all(reuse: bool) -> Result<bool> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let here = here.canonicalize()?;
    let out = here.join("out");
    fs::create_dir_all(&out)?;

    let root = out.join("bundle");
    let mut bundle = if reuse {
        Bundle::at(root)?
    } else {
        println!("Building the engine. The first time takes minutes.");
        bundle::build(&here, root)?
    };

    let work = out.join("work");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    let project = work.join("project");
    host::copy_project(&here, &project)?;

    // The questions do not depend on each other. After a "no", the other checks go on with what
    // the app would do instead: use Xcode's linker, or run without the sandbox.
    let mut checks = Checks::default();
    if !checks.add(
        "MAC-1",
        "Compiles and runs without Xcode",
        without_xcode(&Host::new(&bundle, &work)),
    ) {
        bundle.linker = Linker::System;
    }
    let mut host = Host::new(&bundle, &work);
    host.sandboxed = checks.add(
        "MAC-2",
        "Draws and exports in the sandbox",
        in_sandbox(&mut host),
    ) && MAC;
    checks.add(
        "MAC-3",
        "Works from an ad-hoc signed app",
        mac(|| app::check(&here, &host, &out.join("app"), None).map(Outcome::Pass)),
    );
    checks.add(
        "MAC-4",
        "Works from a notarized app",
        mac(|| notarized(&here, &host, &out.join("app-signed"))),
    );
    checks.add(
        "MAC-5",
        "Draws 1080p at 30 frames per second",
        fast_enough(&host),
    );
    checks.add(
        "ALL-1",
        "A changed scene is compiled within a second",
        rebuilds(&host),
    );
    checks.add(
        "ALL-2",
        "A changed timeline needs no compiler",
        timeline(&host),
    );
    checks.add(
        "ALL-3",
        "A mistake is reported with its line",
        mistake(&host),
    );
    checks.add(
        "ALL-4",
        "A panic or a hang stays in the project's process",
        isolated(&host),
    );
    let checks = checks.0;

    let report = report(&checks, &bundle)?;
    let home = std::env::home_dir().unwrap_or_default();
    let report = report.replace(&*home.to_string_lossy(), "~");
    fs::write(out.join("report.md"), &report)?;
    println!("\nThe report is in {}", out.join("report.md").display());
    let failed = |check: &Check| matches!(check.outcome, Outcome::Fail(_));
    Ok(!checks.iter().any(failed))
}

fn mac(check: impl FnOnce() -> Result<Outcome>) -> Result<Outcome> {
    match MAC {
        true => check(),
        false => Ok(Outcome::Skip("needs a Mac".into())),
    }
}

fn signer() -> Option<Signer> {
    Some(Signer {
        identity: std::env::var("SPIKE_SIGN_IDENTITY").ok()?,
        notary: std::env::var("SPIKE_NOTARY_PROFILE").ok(),
    })
}

fn notarized(here: &Path, host: &Host<'_>, out: &Path) -> Result<Outcome> {
    let Some(signer) = signer() else {
        return Ok(Outcome::Skip("SPIKE_SIGN_IDENTITY is not set".into()));
    };
    let text = app::check(here, host, out, Some(&signer))?;
    Ok(match signer.notary {
        Some(_) => Outcome::Pass(text),
        None => Outcome::Skip(format!("signed and works, but not notarized: {text}")),
    })
}

fn must_compile(host: &Host<'_>) -> Result<Duration> {
    let compiled = compile(host.bundle, &host.project, &host.program)?;
    match compiled.errors.as_slice() {
        [] => Ok(compiled.time),
        errors => Err(errors.join("; ").into()),
    }
}

fn without_xcode(host: &Host<'_>) -> Result<Outcome> {
    if MAC {
        bundle::write_stubs(host.bundle, &host.project)?;
    }
    let time = must_compile(host)?;
    let look = host.look()?;
    if fact(&look, "blank") != "false" {
        return Err("a frame is blank".into());
    }
    let device = fact(&look, "device");
    let text = format!("first build {} ms, {device}", time.as_millis());
    Ok(match MAC {
        true => Outcome::Pass(text),
        false => Outcome::Skip(format!("linked with the system's cc here: {text}")),
    })
}

/// First shows that the probe gets through without the sandbox. Otherwise "denied" says nothing.
fn in_sandbox(host: &mut Host<'_>) -> Result<Outcome> {
    let secret = host.out.with_file_name("secret");
    let outside = host.out.with_file_name("escaped");
    fs::write(&secret, "secret")?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let probe = |host: &Host<'_>| {
        host.ask(&[
            "probe".as_ref(),
            secret.as_os_str(),
            outside.as_os_str(),
            address.as_ref(),
        ])
    };
    let answers = |facts: &host::Facts, wanted: &str| {
        let names = ["read", "write", "network", "spawn"];
        let other = names.into_iter().filter(|name| fact(facts, name) != wanted);
        other.collect::<Vec<_>>()
    };
    let blocked = answers(&probe(host)?, "allowed");
    if !blocked.is_empty() {
        return Err(format!("the probe fails without a sandbox: {blocked:?}").into());
    }
    if !MAC {
        let text = exported(host)?;
        let text = format!("needs a Mac. Without a sandbox, the probe works and {text}");
        return Ok(Outcome::Skip(text));
    }

    let plain = host.look()?;
    // Some GPUs may not draw the same bits twice.
    let exact = host.look()? == plain;
    host.sandboxed = true;
    let started = std::time::SystemTime::now();
    let result = (|| {
        let open = answers(&probe(host)?, "denied");
        if !open.is_empty() {
            return Err(format!("the sandbox lets through: {open:?}").into());
        }
        let look = host.look()?;
        let metal = fact(&look, "device").starts_with("Metal");
        if !metal || fact(&look, "blank") != "false" || (exact && look != plain) {
            return Err(format!("other pictures: {look:?} instead of {plain:?}").into());
        }
        let pictures = match exact {
            true => "same pictures as without",
            false => "pictures that vary from run to run, also without",
        };
        let text = exported(host)?;
        let denied = "reading, writing, network and commands are denied";
        Ok(Outcome::Pass(format!("{pictures}, {text}; {denied}")))
    })();
    if result.is_err() {
        denials(host, started);
    }
    result
}

fn exported(host: &Host<'_>) -> Result<String> {
    let timeline = host.project.join("project.json");
    let video = host.out.join("film.mp4");
    let export = host.ask(&["export".as_ref(), timeline.as_os_str(), video.as_os_str()])?;
    if number(&export, "bytes")? < 10_000.0 {
        return Err("the video is empty".into());
    }
    let (encoder, time) = (fact(&export, "encoder"), fact(&export, "export_ms"));
    Ok(format!("6 s of video took {time} ms with {encoder}"))
}

/// Writes down what the sandbox refused, to find what the profile lacks.
fn denials(host: &Host<'_>, since: std::time::SystemTime) {
    let seconds = since.elapsed().map_or(60, |time| time.as_secs() + 2);
    let log = Command::new("/usr/bin/log")
        .args([
            "show",
            "--style",
            "compact",
            "--last",
            &format!("{seconds}s"),
        ])
        .args([
            "--predicate",
            r#"sender == "Sandbox" AND eventMessage CONTAINS "film""#,
        ])
        .output();
    if let Ok(log) = log {
        let _ = fs::write(host.out.with_file_name("denials.txt"), log.stdout);
    }
}

fn fast_enough(host: &Host<'_>) -> Result<Outcome> {
    let timeline = host.project.join("project.json");
    let shared = host.out.join("frame");
    let bench = |scale: &str| {
        host.ask(&[
            "bench".as_ref(),
            timeline.as_os_str(),
            shared.as_os_str(),
            scale.as_ref(),
        ])
    };
    let full = bench("1")?;
    let half = bench("0.5")?;
    let p95 = number(&full, "p95_ms")?;
    let text = format!(
        "1080p p50 {} ms, p95 {p95:.2} ms, max {} ms; 540p p95 {} ms; first frame {} ms",
        fact(&full, "p50_ms"),
        fact(&full, "max_ms"),
        fact(&half, "p95_ms"),
        fact(&full, "first_ms"),
    );
    Ok(match (MAC, p95 <= FRAME_MS) {
        (false, _) => Outcome::Skip(format!("drawn without a GPU here: {text}")),
        (true, true) => Outcome::Pass(text),
        (true, false) => Outcome::Fail(text),
    })
}

fn rebuilds(host: &Host<'_>) -> Result<Outcome> {
    let before = host.look()?;
    let path = host.project.join("src/scenes.rs");
    let source = fs::read_to_string(&path)?;
    let line = "const INNER: f32 = 130.0;";
    if !source.contains(line) {
        return Err("the scene has no line to change".into());
    }
    let mut times = Vec::new();
    for inner in [90, 100, 110, 115, 120] {
        let changed = format!("const INNER: f32 = {inner}.0;");
        fs::write(&path, source.replace(line, &changed))?;
        times.push(must_compile(host)?);
    }
    if host.look()? == before {
        return Err("the pictures did not change".into());
    }
    times.sort();
    let (middle, longest) = (times[times.len() / 2], times[times.len() - 1]);
    let text = format!(
        "median {} ms, longest {} ms",
        middle.as_millis(),
        longest.as_millis()
    );
    Ok(match longest <= REBUILD {
        true => Outcome::Pass(text),
        false => Outcome::Fail(text),
    })
}

fn timeline(host: &Host<'_>) -> Result<Outcome> {
    let before = host.look()?;
    let program = fs::metadata(&host.program)?.modified()?;
    let path = host.project.join("project.json");
    let document = fs::read_to_string(&path)?;
    fs::write(&path, document.replace("#fde68a", "#a7f3d0"))?;
    let after = host.look()?;
    if after == before || fs::metadata(&host.program)?.modified()? != program {
        return Err("the color of a scene did not change".into());
    }
    Ok(Outcome::Pass("a new color, the same program".into()))
}

fn mistake(host: &Host<'_>) -> Result<Outcome> {
    let path = host.project.join("src/scenes.rs");
    let source = fs::read_to_string(&path)?;
    let wrong = source.replace("frame.seconds()", "frame.secnds()");
    let line = wrong.lines().position(|line| line.contains("secnds"));
    let line = line.ok_or("the scene has no line to break")? + 1;
    fs::write(&path, wrong)?;
    // The program is replaced only when the new one compiles, so use another name.
    let compiled = compile(host.bundle, &host.project, &host.out.join("broken"));
    fs::write(&path, source)?;
    let errors = compiled?.errors;
    let place = format!("src/scenes.rs:{line}: ");
    match errors.iter().find_map(|error| error.split_once(&*place)) {
        Some((_, text)) => Ok(Outcome::Pass(format!("{place}{text}"))),
        None => Err(format!("got {errors:?}").into()),
    }
}

fn isolated(host: &Host<'_>) -> Result<Outcome> {
    let limit = Duration::from_secs(10);
    let good = Answer::Said("5".into());

    let mut project = host.serve("mistakes.json")?;
    if project.frame(5, limit) != good {
        return Err("a good frame was not drawn".into());
    }
    let answer = project.frame(15, limit);
    if answer != Answer::Ended {
        return Err(format!("a panic was answered with {answer:?}").into());
    }

    let mut project = host.serve("mistakes.json")?;
    let ready = project.ready;
    if project.frame(5, limit) != good {
        return Err("nothing was drawn after the restart".into());
    }
    let answer = project.frame(25, Duration::from_secs(1));
    if answer != Answer::Silent || !project.is_running() {
        return Err(format!("a hang was answered with {answer:?}").into());
    }
    drop(project);
    Ok(Outcome::Pass(format!(
        "restarted in {} ms, stopped after a second of silence",
        ready.as_millis()
    )))
}

fn words(outcome: &Outcome) -> (&'static str, &str) {
    match outcome {
        Outcome::Pass(text) => ("PASS", text),
        Outcome::Fail(text) => ("FAIL", text),
        Outcome::Skip(text) => ("SKIP", text),
    }
}

fn report(checks: &[Check], bundle: &Bundle) -> Result<String> {
    use std::fmt::Write;
    let ask = |program: &str, args: &[&str]| {
        let text = run(Command::new(program).args(args)).unwrap_or_default();
        text.trim().replace('\n', " ")
    };
    let mut text = String::from("# Scene engine spike\n\n");
    let system = match MAC {
        true => format!(
            "macOS {}, {}",
            ask("sw_vers", &["-productVersion"]),
            ask("sysctl", &["-n", "machdep.cpu.brand_string"])
        ),
        false => ask("uname", &["-sm"]),
    };
    writeln!(text, "- System: {system}")?;
    writeln!(text, "- Compiler: {}", ask("rustc", &["-V"]))?;
    let linker = match bundle.linker {
        Linker::Own => "rust-lld and stubs",
        Linker::System => "the system's cc",
    };
    writeln!(text, "- Linker after MAC-1: {linker}")?;
    let (toolchain, sdk) = (bundle.toolchain(), bundle.sdk());
    let (toolchain, sdk) = (bundle::size(&toolchain)?, bundle::size(&sdk)?);
    writeln!(
        text,
        "- On disk: toolchain {toolchain} MB, engine {sdk} MB\n"
    )?;
    writeln!(text, "| ID | Check | Result | Detail |")?;
    writeln!(text, "| --- | --- | --- | --- |")?;
    for Check { id, what, outcome } in checks {
        let (word, detail) = words(outcome);
        let detail = detail.replace('|', "\\|").replace('\n', " ");
        writeln!(text, "| {id} | {what} | {word} | {detail} |")?;
    }
    Ok(text)
}
