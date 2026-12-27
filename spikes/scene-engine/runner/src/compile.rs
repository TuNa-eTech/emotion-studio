//! Compiles a project with nothing but what is in the bundle.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::Result;
use crate::bundle::{Bundle, Linker};

const PROFILE: &str = include_str!("../compile.sb");

/// rustc for a project, without the linker.
pub fn rustc(bundle: &Bundle, project: &Path, output: &Path) -> Command {
    let program = bundle.toolchain().join("bin/rustc");
    let mut command = match bundle.linker {
        Linker::Own => {
            let mut sandbox = Command::new("/usr/bin/sandbox-exec");
            sandbox.args(["-p", PROFILE]).arg(program);
            sandbox
        }
        Linker::System => Command::new(program),
    };
    // Nothing from the environment may help.
    command.env_clear().env("CARGO_MANIFEST_DIR", project);
    command.env("TMPDIR", std::env::temp_dir());
    command.env("MACOSX_DEPLOYMENT_TARGET", "13.0");
    if bundle.linker == Linker::Own {
        command
            .env("PATH", "/var/empty")
            .env("SDKROOT", bundle.stubs())
            .env("DEVELOPER_DIR", "/var/empty");
    } else {
        command.env("PATH", std::env::var_os("PATH").unwrap_or_default());
    }

    let work = output.with_extension("incremental");
    command
        .arg(project.join("src/main.rs"))
        .args(["--crate-name=film", "--edition=2024", "-Copt-level=3"])
        .args(["-Cprefer-dynamic", "--error-format=json"])
        .arg(format!("-Cincremental={}", work.display()))
        .arg(format!("-Ldependency={}", bundle.sdk().display()))
        .arg(format!(
            "--extern=studio_engine={}",
            bundle.engine().display()
        ));
    for entry in fs::read_dir(bundle.sdk()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Not libfframes_media-*.rmeta and the like.
        if name.starts_with("libfframes-") && name.ends_with(".rmeta") {
            command.arg(format!("--extern=fframes={}", entry.path().display()));
        }
    }
    command.arg("-o").arg(output);
    command
}

pub struct Compiled {
    pub time: Duration,
    /// The errors, with the file and the line.
    pub errors: Vec<String>,
}

/// Compiles and links. Mistakes in the project are not an `Err`.
pub fn compile(bundle: &Bundle, project: &Path, output: &Path) -> Result<Compiled> {
    let mut command = rustc(bundle, project, output);
    let rpaths = [bundle.sdk(), bundle.standard_library()];
    if bundle.linker == Linker::Own {
        let stubs = bundle.stubs();
        command
            .arg(format!("-Clinker={}", bundle.own_linker().display()))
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
    } else {
        for path in rpaths {
            command.arg(format!("-Clink-arg=-Wl,-rpath,{}", path.display()));
        }
    }
    let _ = fs::remove_file(output);
    let started = Instant::now();
    let result = command.output()?;
    let time = started.elapsed();
    let errors = errors(&String::from_utf8_lossy(&result.stderr));
    if result.status.success() != output.is_file() || result.status.success() != errors.is_empty() {
        let text = String::from_utf8_lossy(&result.stderr);
        return Err(format!("rustc ended with {}: {text}", result.status).into());
    }
    Ok(Compiled { time, errors })
}

fn errors(messages: &str) -> Vec<String> {
    messages
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|message| message["level"] == "error")
        .map(|message| {
            let text = message["message"].as_str().unwrap_or_default();
            let place = &message["spans"][0];
            match place["file_name"].as_str() {
                Some(file) => format!("{file}:{}: {text}", place["line_start"]),
                None => text.to_owned(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_says_where_it_is_and_a_warning_is_none() {
        let messages = r#"{"level":"warning","message":"unused","spans":[]}
{"level":"error","message":"no method","spans":[{"file_name":"src/a.rs","line_start":7}]}
{"level":"error","message":"aborting","spans":[]}"#;
        assert_eq!(errors(messages), ["src/a.rs:7: no method", "aborting"]);
    }
}
