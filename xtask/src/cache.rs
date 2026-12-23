//! Local, soft budget for the workspace's debug build. All launchers live in
//! target/tools. Never follow a custom target or touch the Rune hot profiles.
use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(test)]
mod tests;

const GIB: u64 = 1 << 30;
const CARGO_LOCKS: [&str; 3] = [".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Status,
    Clean,
    Optimize,
    Before,
    After,
}

const USAGE: &str = "cargo xtask cache <status|optimize|clean>";

#[derive(Clone, Copy)]
struct Limits {
    warn: u64,
    limit: u64,
    reserve: u64,
}
#[derive(Debug, PartialEq, Eq)]
enum Action {
    Keep,
    Warn,
    Trim,
}

impl Limits {
    fn read() -> Result<Self> {
        fn bytes(key: &str, default: u64) -> Result<u64> {
            let Some(value) = env::var_os(key) else {
                return Ok(default);
            };
            value
                .to_string_lossy()
                .parse::<u64>()
                .ok()
                .and_then(|n| n.checked_mul(GIB))
                .with_context(|| format!("{key} must be a whole number of GiB"))
        }
        let limit = bytes("EMOTION_CACHE_LIMIT_GIB", 10 * GIB)?;
        let warn = bytes("EMOTION_CACHE_WARN_GIB", limit / 5 * 4)?;
        let reserve = bytes("EMOTION_CACHE_MIN_FREE_GIB", 15 * GIB)?;
        ensure!(
            warn > 0 && warn <= limit,
            "Cache warning must be positive and at most the limit"
        );
        Ok(Self {
            warn,
            limit,
            reserve,
        })
    }
    fn action(&self, size: u64, free: u64) -> Action {
        if size > 0 && (size > self.limit || free < self.reserve) {
            Action::Trim
        } else if size >= self.warn {
            Action::Warn
        } else {
            Action::Keep
        }
    }
}

fn gib(bytes: u64) -> f64 {
    bytes as f64 / GIB as f64
}

fn check_directory(path: &Path) -> Result<()> {
    ensure!(
        fs::symlink_metadata(path)?.is_dir(),
        "Expected a real directory at {}",
        path.display()
    );
    Ok(())
}
fn target_dir() -> Result<PathBuf> {
    // A cached xtask executable may have been compiled in a different checkout.
    // Resolve metadata from the caller's directory before trusting the compiled path.
    let meta = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1", "--locked"])
        .output()?;
    ensure!(
        meta.status.success(),
        "Could not identify Cargo output paths"
    );
    let meta: serde_json::Value = serde_json::from_slice(&meta.stdout)?;
    let root = Path::new(
        meta["workspace_root"]
            .as_str()
            .context("Missing workspace root")?,
    );
    ensure!(
        root == crate::workspace_root(),
        "The xtask executable belongs to another workspace"
    );
    let target = root.join("target");
    check_directory(&target)?;
    let tag = target.join("CACHEDIR.TAG");
    ensure!(
        fs::symlink_metadata(&tag)?.is_file()
            && fs::read_to_string(tag)?.starts_with("Signature: 8a477f597d28d172789f06886806bc55"),
        "Missing Cargo target marker"
    );
    for key in ["target_directory", "build_directory"] {
        ensure!(
            meta[key].as_str().map(Path::new) == Some(target.as_path()),
            "Only the workspace's default target and build directories are managed"
        );
    }
    Ok(target)
}

// du counts allocated blocks once for hard-linked .o files. df reports space
// available to this user on the volume containing target (macOS and Linux).
fn measure(debug: &Path) -> Result<(u64, u64)> {
    let target = debug.parent().context("Missing target directory")?;
    let size = if debug.try_exists()? {
        check_directory(debug)?;
        let du = Command::new("du").arg("-skx").arg(debug).output()?;
        ensure!(du.status.success(), "Could not measure target/debug");
        String::from_utf8_lossy(&du.stdout)
            .split_whitespace()
            .next()
            .context("Missing du size")?
            .parse::<u64>()?
            * 1024
    } else {
        0
    };
    let df = Command::new("df")
        .env("LC_ALL", "C")
        .arg("-kP")
        .arg(target)
        .output()?;
    ensure!(
        df.status.success(),
        "Could not measure available disk space"
    );
    let row = String::from_utf8_lossy(&df.stdout);
    let fields = row
        .lines()
        .nth(1)
        .context("Missing filesystem")?
        .split_whitespace();
    // The filesystem name can include spaces. Find the capacity percentage.
    let mut free = None;
    for field in fields {
        if field.ends_with('%') {
            break;
        }
        free = field.parse::<i64>().ok();
    }
    Ok((
        size,
        free.context("Missing available disk space")?.max(0) as u64 * 1024,
    ))
}

fn open_lock(path: PathBuf) -> Result<File> {
    if let Ok(meta) = fs::symlink_metadata(&path) {
        ensure!(meta.is_file(), "Invalid task lock");
    }
    Ok(File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?)
}

fn task_lock(target: &Path) -> Result<File> {
    open_lock(target.join(".emotion-cache.lock"))
}

fn exclusive(target: &Path) -> Result<Vec<File>> {
    let debug = target.join("debug");
    check_directory(target)?;
    check_directory(&debug)?;
    let task = task_lock(target)?;
    task.try_lock()
        .context("Deferred: another xtask is active")?;
    let mut locks = vec![task];
    for name in CARGO_LOCKS {
        let lock = open_lock(debug.join(name))?;
        lock.try_lock().context("Deferred: Cargo is building")?;
        locks.push(lock);
    }
    Ok(locks)
}

fn busy(processes: &str) -> bool {
    processes.lines().any(|line| {
        matches!(
            Path::new(line.trim()).file_name().and_then(|v| v.to_str()),
            Some("cargo" | "cargo-nextest" | "rustc" | "rustdoc" | "nextest")
        )
    })
}

fn ensure_idle() -> Result<()> {
    // Cargo releases its locks before running test executables. Check only
    // executable names, never CLI arguments or environment variables.
    let ps = Command::new("ps").args(["-ax", "-o", "comm="]).output()?;
    ensure!(
        ps.status.success() && !ps.stdout.is_empty(),
        "Could not check active builds"
    );
    ensure!(
        !busy(&String::from_utf8_lossy(&ps.stdout)),
        "Deferred: a Rust build or test is active"
    );
    let git = Command::new("git")
        .current_dir(crate::workspace_root())
        .args(["ls-files", "-z", "--", "target/debug"])
        .output()?;
    ensure!(
        git.status.success() && git.stdout.is_empty(),
        "Could not exclude tracked files from target/debug"
    );
    Ok(())
}

fn trim(debug: &Path, full: bool, still_over: impl FnOnce(&Path) -> Result<bool>) -> Result<()> {
    if !full {
        let incremental = debug.join("incremental");
        if incremental.try_exists()? {
            check_directory(&incremental)?;
            fs::remove_dir_all(&incremental)?;
            if !still_over(debug)? {
                return Ok(());
            }
        }
    }
    for entry in fs::read_dir(debug)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Replacing a locked inode allows a second builder to bypass its lock.
        if CARGO_LOCKS.contains(&name.as_ref()) {
            continue;
        }
        if !full
            && !matches!(
                name.as_ref(),
                "deps" | "build" | ".fingerprint" | "examples"
            )
        {
            continue;
        }
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?
        } else {
            fs::remove_file(entry.path())?
        }
    }
    Ok(())
}

struct Cache {
    target: PathBuf,
    limits: Limits,
}
impl Cache {
    fn new() -> Result<Self> {
        Ok(Self {
            target: target_dir()?,
            limits: Limits::read()?,
        })
    }
    fn apply(&self, mode: Mode) -> Result<()> {
        let debug = self.target.join("debug");
        let mut l = self.limits;
        // A low-space purge belongs before a build. Avoid discarding freshly
        // compiled dependencies on a small disk if they fit the cache budget.
        if mode == Mode::After {
            l.reserve = 0;
        }
        let (size, free) = measure(&debug)?;
        let action = l.action(size, free);
        if !matches!(mode, Mode::Before | Mode::After) || action != Action::Keep {
            eprintln!(
                "target/debug {:.2} GiB, free {:.2} GiB (warn {:.2}, limit {:.2}, reserve {:.2} GiB)",
                gib(size),
                gib(free),
                gib(l.warn),
                gib(l.limit),
                gib(self.limits.reserve)
            );
        }
        if mode == Mode::Status && action == Action::Trim {
            eprintln!("Cache maintenance recommended. Run cargo xtask cache optimize.");
        }
        if action == Action::Warn && mode != Mode::Clean {
            eprintln!("Warning: debug cache is approaching its limit.")
        }
        if mode == Mode::Status || size == 0 || (mode != Mode::Clean && action != Action::Trim) {
            return Ok(());
        }
        let _locks = exclusive(&self.target)?;
        ensure_idle()?;
        let over = |path: &Path| -> Result<bool> {
            let (size, free) = measure(path)?;
            Ok(l.action(size, free) == Action::Trim)
        };
        if mode != Mode::Clean && !over(&debug)? {
            return Ok(());
        }
        trim(&debug, mode == Mode::Clean, over)?;
        let (remaining, available) = measure(&debug)?;
        eprintln!(
            "Debug cache reduced by {:.2} GiB to {:.2} GiB, free {:.2} GiB.",
            gib(size.saturating_sub(remaining)),
            gib(remaining),
            gib(available)
        );
        if remaining > l.limit || available < l.reserve {
            eprintln!("Warning: disk budget still exceeded. No other directories will be cleaned.");
        }
        Ok(())
    }
    fn automatic(&self, mode: Mode) {
        if let Err(e) = self.apply(mode) {
            eprintln!("Cache maintenance skipped: {e:#}")
        }
    }
}
pub fn run(args: &[String]) -> Result<()> {
    let [mode] = args else { bail!("{USAGE}") };
    let mode = match mode.as_str() {
        "status" => Mode::Status,
        "optimize" => Mode::Optimize,
        "clean" => Mode::Clean,
        _ => bail!("{USAGE}"),
    };
    Cache::new()?.apply(mode)
}

fn phases(build: bool, args: &[String]) -> (bool, bool) {
    let mut after = true;
    for arg in args.iter().take_while(|s| s.as_str() != "--") {
        match arg.split('=').next().unwrap_or_default() {
            "--target-dir" | "--config" | "--manifest-path" | "--artifact-dir" | "--build-dir" => {
                return (false, false);
            }
            // These commands return an executable under examples/ or deps/.
            "--no-run" => after = false,
            "--example" | "--examples" | "--test" | "--tests" | "--bench" | "--benches"
            | "--all-targets"
                if build =>
            {
                after = false
            }
            _ => (),
        }
    }
    (true, after)
}

pub fn managed(build: bool, args: &[String], work: impl FnOnce() -> Result<()>) -> Result<()> {
    let (before, after) = phases(build, args);
    let auto = before
        && env::var_os("CI").is_none()
        && env::var("EMOTION_CACHE_AUTO").as_deref() != Ok("0");
    let target = match target_dir() {
        Ok(path) => path,
        Err(e) => {
            if auto {
                eprintln!("Cache maintenance skipped: {e:#}")
            }
            return work();
        }
    };
    let cache = if auto {
        Some(Cache {
            target: target.clone(),
            limits: Limits::read()?,
        })
    } else {
        None
    };
    if let Some(c) = &cache {
        c.automatic(Mode::Before)
    }
    // Keep the task lease across multi-command verify and the UI test phase,
    // including when automatic cleaning is disabled.
    let guard = task_lock(&target)?;
    guard.lock_shared()?;
    let result = work();
    drop(guard);
    if let Some(c) = cache
        && after
    {
        c.automatic(Mode::After)
    }
    result
}
