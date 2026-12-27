//! Self-contained macOS tools. Never run pip against a system interpreter.
use super::Artifact;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub const MEDIA: usize = 0;
pub const LANGUAGE: usize = 1;
const ARM: bool = cfg!(target_arch = "aarch64");
const WHEELS: &str = if ARM {
    include_str!("runtime/arm64.txt")
} else {
    include_str!("runtime/x86_64.txt")
};
pub const RUNTIMES: [Artifact; 2] = [
    Artifact {
        name: "Media runtime",
        label: "Python 3.12 · Whisper.cpp · FFmpeg · ONNX Runtime · NumPy · Pillow",
        file: if ARM {
            "media-arm64-v1"
        } else {
            "media-x64-v1"
        },
        url: if ARM {
            "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.12.16%2B20261215-aarch64-apple-darwin-install_only_stripped.tar.gz"
        } else {
            "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.12.16%2B20261215-x86_64-apple-darwin-install_only_stripped.tar.gz"
        },
        bytes: if ARM { 22754654 } else { 22298272 },
        sha: if ARM {
            "608715a9847420a9928bdf8d2fb8138b85fdd688880a5f957c25513160597255"
        } else {
            "c6383b7e07bfda82bde259e716b1a66b57e794601bc883c4a60a14d5685fa995"
        },
    },
    Artifact {
        name: "Language runtime",
        label: "llama.cpp · b10000",
        file: if ARM {
            "llama-arm64-b10000"
        } else {
            "llama-x64-b10000"
        },
        url: if ARM {
            "https://github.com/ggml-org/llama.cpp/releases/download/b10000/llama-b10000-bin-macos-arm64.tar.gz"
        } else {
            "https://github.com/ggml-org/llama.cpp/releases/download/b10000/llama-b10000-bin-macos-x64.tar.gz"
        },
        bytes: if ARM { 10753581 } else { 11030229 },
        sha: if ARM {
            "8d7591f21e97840f4f6453c1fea9162afa0d7bf19761034ec77ba75ecf361dc7"
        } else {
            "09c292d995de9fb09c60cb37e563b79d4605d41b78f3de4cb39eb84e2fecb1e8"
        },
    },
];

#[cfg(windows)]
pub fn external(name: &str) -> Option<PathBuf> {
    let executable = format!("{name}.exe");
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|path| path.is_absolute())
        .map(|dir| dir.join(&executable))
        .find(|file| file.is_file())
}
#[cfg(unix)]
pub fn external(name: &str) -> Option<PathBuf> {
    ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"]
        .iter()
        .map(|dir| Path::new(dir).join(name))
        .find(|p| p.is_file())
}

// Probe local alternatives once, never launch a process while rendering the picker.
pub fn has_alternative(op: crate::local_tools::Op) -> bool {
    use crate::local_tools::Op::*;
    use std::sync::LazyLock;
    static AUDIO: LazyLock<bool> = LazyLock::new(|| external("ffmpeg").is_some());
    static WHISPER: LazyLock<bool> = LazyLock::new(|| external("whisper-cli").is_some());
    static LANGUAGE_CLI: LazyLock<bool> = LazyLock::new(|| external("llama-cli").is_some());
    static PYTHON: LazyLock<bool> =
        LazyLock::new(|| external("python3").is_some_and(|p| p != Path::new("/usr/bin/python3")));
    match op {
        Transcribe => *AUDIO && *WHISPER,
        Prompt => *LANGUAGE_CLI,
        Cutout => *PYTHON,
        Clean | AudioFx | Sync => *AUDIO,
        _ => true,
    }
}

pub fn binary(roots: &[Option<PathBuf>; 2], name: &str) -> Option<PathBuf> {
    let (index, relative) = match name {
        "python3" => (MEDIA, "python/bin/python3"),
        "ffmpeg" => (MEDIA, "ffmpeg"),
        "llama-cli" => (LANGUAGE, "llama-b10000/llama-completion"),
        _ => return None,
    };
    Some(roots[index].as_ref()?.join(relative))
}

pub(super) fn run(cmd: &mut Command, dir: &Path, stage: &str) -> io::Result<()> {
    let mut child = cmd
        .current_dir(dir)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", dir)
        .env("TMPDIR", dir)
        .env("PIP_CONFIG_FILE", "/dev/null")
        .env("LANG", "en_US.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!("{stage} failed ({status})")))
            };
        }
        if start.elapsed() > Duration::from_secs(900) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other(format!("{stage} timed out")));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn check(dir: &Path, index: usize, scratch: &Path) -> io::Result<()> {
    let probe = |exe: &str, args: &[&str]| {
        run(
            Command::new("/usr/bin/sandbox-exec")
                .args(["-p", "(version 1)(allow default)(deny network*)"])
                .arg(dir.join(exe))
                .args(args),
            scratch,
            exe,
        )
    };
    if index == MEDIA {
        probe(
            "python/bin/python3",
            &[
                "-I",
                "-B",
                "-c",
                "import numpy, onnxruntime, PIL.Image, pywhispercpp.model, pywhispercpp.utils",
            ],
        )?;
        probe("ffmpeg", &["-version"])
    } else {
        probe("llama-b10000/llama-completion", &["--version"])
    }
}

pub(super) fn install(
    root: &Path,
    index: usize,
    force: bool,
    stop: &std::sync::atomic::AtomicBool,
    mut report: impl FnMut(String),
) -> io::Result<()> {
    if !cfg!(target_os = "macos") {
        return Err(io::Error::other("Requires macOS"));
    }
    let package = RUNTIMES[index];
    fs::create_dir_all(root)?;
    let dest = root.join(package.file);
    let temp = tempfile::tempdir_in(root)?;
    let dir = temp.path();
    if !force && dest.is_dir() {
        report("Checking installation…".into());
        if check(&dest, index, dir).is_ok() {
            return Ok(());
        }
    }
    let archive = Artifact {
        file: "runtime.tar.gz",
        ..package
    };
    archive.prepare(dir, true, stop, &mut report)?;
    super::check_cancel(stop)?;
    report("Extracting…".into());
    let payload = dir.join("payload");
    fs::create_dir(&payload)?;
    run(
        Command::new("/usr/bin/tar").args(["-xzf", "runtime.tar.gz", "-C", "payload"]),
        dir,
        "Extraction",
    )?;
    super::check_cancel(stop)?;
    if index == MEDIA {
        report("Installing verified Python packages…".into());
        fs::write(dir.join("wheels.txt"), WHEELS)?;
        run(
            Command::new(payload.join("python/bin/python3")).args([
                "-I",
                "-m",
                "pip",
                "--isolated",
                "install",
                "--no-cache-dir",
                "--no-index",
                "--only-binary=:all:",
                "--require-hashes",
                "--no-compile",
                "-r",
                "wheels.txt",
            ]),
            dir,
            "Python package installation",
        )?;
        let binaries = payload.join("python/lib/python3.12/site-packages/imageio_ffmpeg/binaries");
        let ffmpeg = fs::read_dir(binaries)?
            .filter_map(Result::ok)
            .find(|e| e.file_name().to_string_lossy().starts_with("ffmpeg-"))
            .ok_or_else(|| io::Error::other("Missing FFmpeg"))?;
        fs::hard_link(ffmpeg.path(), payload.join("ffmpeg"))?;
    }
    super::check_cancel(stop)?;
    report("Testing offline…".into());
    check(&payload, index, dir)?;
    super::check_cancel(stop)?;
    replace(temp, &payload, &dest)
}

/// Puts the unpacked `payload` in the place of `dest`. What was there stays if that fails.
pub(super) fn replace(temp: tempfile::TempDir, payload: &Path, dest: &Path) -> io::Result<()> {
    let previous = temp.path().join("previous");
    if dest.exists() {
        fs::rename(dest, &previous)?;
    }
    if let Err(e) = fs::rename(payload, dest) {
        if previous.exists() && fs::rename(&previous, dest).is_err() {
            let backup = temp.keep();
            return Err(io::Error::other(format!(
                "Previous installation saved in {}",
                backup.display()
            )));
        }
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "downloads and installs both runtime packages in a temporary directory"]
    fn live_runtimes() {
        let temp = tempfile::tempdir().unwrap();
        std::thread::scope(|scope| {
            for i in [MEDIA, LANGUAGE] {
                let dir = temp.path();
                scope.spawn(move || {
                    install(dir, i, false, &Default::default(), |msg| {
                        eprintln!("{i} {msg}")
                    })
                    .unwrap();
                    install(dir, i, false, &Default::default(), |msg| {
                        assert_eq!(msg, "Checking installation…")
                    })
                    .unwrap();
                });
            }
        });
    }
}
