//! Development tasks that take more than one cargo command: `cargo xtask <task>`.
//!
//! One-command shortcuts (`cargo studio`, `cargo snap`, ...) are aliases in `.cargo/config.toml`.
//! Tasks run from the workspace root, wherever cargo is called from.

use std::path::{Path, PathBuf};
use std::{env, process::ExitCode};

use anyhow::{Context, Result, bail};
use xshell::{Shell, cmd};

mod cache;
mod engine;
mod fonts;
mod metrics;
mod ui_verify;
mod verify;

const HELP: &str = "\
Usage: cargo xtask <task> [args]

Tasks:
  cache status      show debug size, free space and local thresholds
  cache optimize    trim debug cache when over budget, keep top-level binaries
  cache clean       clear target/debug except Cargo locks, preserve Rune Hot Reload
  build/test/check  pass arguments to cargo with cache checks before and after
  clippy/nextest/run  same checks for these Cargo commands
  metrics <jsonl>   aggregate reviewed tasks (see docs/verification.md)
  verify [options]  select checks from Git changes. Add --plan to preview.
                    --base <commit> or HEAD by default. Choose one of
                    --quick, --portable, --ai, --ui, --render, --full
  setup             brew libraries for fframes, rune CLI at the pinned rev, dev tools
  setup-hot         Dioxus CLI 0.7.10, which turns `dev` into live hot-patching
  engine            what the app compiles Rust scenes with -> target/engine
                    again after a change to crates/{engine,render,project,scenes}
  fonts             fetch the list of Google Fonts that the app searches offline
  dev [args]        rune dev in crates/app: patch or restart the app on save
  dev-sandbox       run Polar Sandbox, a private local backend and a separate editor
                    --check verifies the sandbox without starting the editor
  lint              fmt --check, clippy -D warnings, rune pins check, cargo deny
  ci                lint, then every test (what CI runs on macOS)
  bundle            dist build + rune bundle -> dist/*.dmg, dist/*.zip
  bump-rune <rev>   move every Rune pin to <rev> and match rust-toolchain.toml

Aliases (.cargo/config.toml):
  cargo studio [-- args]   release build of the app (judge playback here)
  cargo playback           play 8 s, print dropped frames, quit
  cargo snap               UI to out/app.png without a window
  cargo measure            frame times, export, preview against export
  cargo lint               clippy -D warnings
";

const RUNE_GIT: &str = "https://github.com/anomalyco/rune";
const BREW_PACKAGES: &[&str] = &[
    "pkg-config",
    "ffmpeg",
    "x264",
    "x265",
    "opus",
    "nasm",
    "ninja",
];
const DEV_TOOLS: &[&str] = &["cargo-nextest", "bacon", "cargo-insta", "cargo-deny"];

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let mut args = env::args().skip(1);
    let task = args.next();
    let rest: Vec<String> = args.collect();

    let task = task.as_deref();
    let execute = || dispatch(task, &rest);
    match task {
        Some("verify") if rest.iter().any(|a| a == "--plan") => execute(),
        Some(
            "build" | "test" | "check" | "clippy" | "nextest" | "run" | "dev" | "dev-sandbox"
            | "lint" | "ci" | "verify",
        ) => cache::managed(task == Some("build"), &rest, execute),
        _ => execute(),
    }
}

fn dispatch(task: Option<&str>, rest: &[String]) -> Result<()> {
    let sh = Shell::new()?;
    sh.change_dir(workspace_root());

    match task {
        Some("cache") => cache::run(rest)?,
        Some(command @ ("build" | "test" | "check" | "clippy" | "nextest" | "run")) => {
            cmd!(sh, "cargo {command} {rest...}").run()?;
        }
        None | Some("help" | "-h" | "--help") => print!("{HELP}"),
        Some("metrics") => metrics::run(rest)?,
        Some("verify") => {
            env::set_current_dir(workspace_root())?;
            verify::run(rest)?;
        }
        Some("setup") => setup(&sh)?,
        Some("engine") => engine::make(&workspace_root())?,
        Some("fonts") => fonts::update(&sh, &workspace_root())?,
        Some("setup-hot") => {
            cmd!(sh, "cargo install --locked dioxus-cli --version 0.7.10").run()?
        }
        Some("dev") => {
            require("rune", "cargo xtask setup")?;
            let _dir = sh.push_dir("crates/app");
            cmd!(sh, "rune dev {rest...}").run()?;
        }
        Some("dev-sandbox") => sandbox(&sh, rest)?,
        Some("lint") => lint(&sh)?,
        Some("ci") => {
            lint(&sh)?;
            require("cargo-nextest", "cargo xtask setup")?;
            cmd!(sh, "cargo nextest run --workspace").run()?;
        }
        Some("bundle") => {
            require("rune", "cargo xtask setup")?;
            cmd!(sh, "cargo build --profile dist -p emotion-studio").run()?;
            cmd!(sh, "rune bundle --manifest-path crates/app/Cargo.toml --bin-path target/dist/emotion-studio --out-dir dist").run()?;
        }
        Some("bump-rune") => {
            let [rev] = rest else {
                bail!("usage: cargo xtask bump-rune <40-character Rune commit>");
            };
            bump_rune(&sh, rev)?;
        }
        Some(other) => bail!("unknown task `{other}`\n\n{HELP}"),
    }
    Ok(())
}

fn setup(sh: &Shell) -> Result<()> {
    let rev = pinned_rune_rev(sh)?;
    cmd!(sh, "brew install {BREW_PACKAGES...}").run()?;
    cmd!(
        sh,
        "cargo install --locked --git {RUNE_GIT} --rev {rev} rune-cli"
    )
    .run()?;
    cmd!(sh, "cargo install --locked {DEV_TOOLS...}").run()?;
    cmd!(sh, "rune doctor").run()?;
    Ok(())
}

fn lint(sh: &Shell) -> Result<()> {
    require("rune", "cargo xtask setup")?;
    require("cargo-deny", "cargo xtask setup")?;
    cmd!(sh, "cargo fmt --all --check").run()?;
    cmd!(sh, "cargo clippy --workspace --all-targets -- -D warnings").run()?;
    cmd!(sh, "rune pins check").run()?;
    cmd!(sh, "cargo deny check").run()?;
    Ok(())
}

/// Moves every Rune dependency to `rev` with `rune pins sync`, then copies Rune's toolchain
/// channel at that revision into rust-toolchain.toml, as CLAUDE.md requires.
fn bump_rune(sh: &Shell, rev: &str) -> Result<()> {
    if rev.len() != 40 || !rev.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("`{rev}` is not a full 40-character commit id");
    }
    require("rune", "cargo xtask setup")?;
    cmd!(sh, "rune pins sync --rev {rev}").run()?;

    let url = format!("https://raw.githubusercontent.com/anomalyco/rune/{rev}/rust-toolchain.toml");
    let theirs = cmd!(sh, "curl -fsSL {url}").read()?;
    let channel =
        toolchain_channel(&theirs).context("Rune's rust-toolchain.toml has no channel")?;

    let ours = sh.read_file("rust-toolchain.toml")?;
    let current = toolchain_channel(&ours).context("rust-toolchain.toml has no channel")?;
    if current == channel {
        println!("rust-toolchain.toml already on {channel}");
    } else {
        let updated = ours.replace(
            &format!("channel = \"{current}\""),
            &format!("channel = \"{channel}\""),
        );
        sh.write_file("rust-toolchain.toml", updated)?;
        println!("rust-toolchain.toml: {current} -> {channel}");
    }
    Ok(())
}

/// The Rune revision every Rune dependency is pinned to, from `.rune-pin.json`.
fn pinned_rune_rev(sh: &Shell) -> Result<String> {
    let pin: serde_json::Value = serde_json::from_str(&sh.read_file(".rune-pin.json")?)
        .context(".rune-pin.json is not valid JSON")?;
    let rev = pin["rev"].as_str().context(".rune-pin.json has no `rev`")?;
    Ok(rev.to_owned())
}

/// The value of `channel = "..."` in a rust-toolchain.toml.
fn toolchain_channel(toml: &str) -> Option<&str> {
    toml.lines().find_map(|line| {
        let value = line
            .trim()
            .strip_prefix("channel")?
            .trim()
            .strip_prefix('=')?;
        value.trim().strip_prefix('"')?.strip_suffix('"')
    })
}

/// Run the local billing stack and its isolated desktop session together.
fn sandbox(sh: &Shell, args: &[String]) -> Result<()> {
    match args {
        [arg] if matches!(arg.as_str(), "--help" | "-h") => {
            println!(
                "cargo xtask dev-sandbox [--check]\nUses the adjacent emotion-studio-service checkout or EMOTION_STUDIO_SERVICE_DIR.\n--check starts and verifies the isolated local stack, then shuts it down without an editor or purchase."
            );
            return Ok(());
        }
        [] => {}
        [arg] if arg == "--check" => {}
        _ => bail!("usage: cargo xtask dev-sandbox [--check]"),
    }
    require("pnpm", "corepack enable")?;
    let workspace = workspace_root();
    let service = env::var_os("EMOTION_STUDIO_SERVICE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace.with_file_name("emotion-studio-service"));
    if !service.join("scripts/dev-sandbox.ts").is_file() {
        bail!(
            "Missing scripts/dev-sandbox.ts in {}. Update emotion-studio-service or set EMOTION_STUDIO_SERVICE_DIR to that checkout.",
            service.display()
        );
    }
    let _dir = sh.push_dir(&service);
    let app = workspace.join("crates/app");
    // A single supervisor owns the local servers, listener and editor lifetime.
    // Never fall back to the ordinary 'dev' command if preparation fails.
    if args.is_empty() {
        cmd!(sh, "pnpm exec node scripts/dev-sandbox.ts --desktop {app}").run()?;
    } else {
        cmd!(sh, "pnpm exec node scripts/dev-sandbox.ts --check").run()?;
    }
    Ok(())
}

/// Fails with an install hint when `program` is not on PATH.
fn require(program: &str, install: &str) -> Result<()> {
    let found = env::var_os("PATH")
        .is_some_and(|path| env::split_paths(&path).any(|dir| dir.join(program).is_file()));
    if !found {
        bail!("`{program}` is not installed; run `{install}`");
    }
    Ok(())
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside the workspace")
        .to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_never_forwards_arbitrary_options() {
        let sh = Shell::new().unwrap();
        for arg in ["--mode", "--production", "--check --desktop", "--port"] {
            assert!(sandbox(&sh, &[arg.into()]).is_err());
        }
    }

    #[test]
    fn reads_the_toolchain_channel() {
        let toml = "# comment\n[toolchain]\nchannel = \"1.99.1\"\ncomponents = [\"clippy\"]\n";
        assert_eq!(toolchain_channel(toml), Some("1.99.1"));
        assert_eq!(toolchain_channel("[toolchain]\n"), None);
    }

    #[test]
    fn reads_the_pinned_rune_rev() {
        let sh = Shell::new().unwrap();
        sh.change_dir(workspace_root());
        let rev = pinned_rune_rev(&sh).unwrap();
        assert_eq!(rev.len(), 40);
    }
}
