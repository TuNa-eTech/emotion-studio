//! What compiles Rust scenes. It is many times as large as the app, so the app gets it when it is
//! opened for the first time. Each version of the app takes only the one made with it.
use super::{Artifact, check_cancel, runtime};
use emotion_scenes::Engine;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::{LazyLock, atomic::AtomicBool},
    time::{Duration, Instant},
};

const PREFIX: &str = "scene-engine-";
/// A download that goes on, or one the app was closed in.
const PARTIAL: &str = ".scene-engine-";
/// Another window may still work on a younger one.
const ABANDONED: Duration = Duration::from_secs(86_400);
const VERSION: &str = env!("CARGO_PKG_VERSION");
const PLATFORM: &str = if cfg!(target_arch = "aarch64") {
    "macos-arm64"
} else {
    "macos-x64"
};

/// The download of this app. A build without one, such as a development build, has `None`.
pub fn package() -> Option<Artifact> {
    static PACKAGE: LazyLock<Option<Artifact>> = LazyLock::new(|| {
        // Set by .github/release/engine.sh, so what is downloaded cannot be another file.
        let released = option_env!("EMOTION_STUDIO_ENGINE_SHA256")
            .zip(option_env!("EMOTION_STUDIO_ENGINE_BYTES"))
            .filter(|_| cfg!(target_os = "macos"));
        let (sha, bytes, url) = match (fixture(), released) {
            (Some(fixture), _) => fixture,
            (None, Some((sha, bytes))) => {
                let url = format!(
                    "https://github.com/TuNa-eTech/emotion-studio/releases/download/v{VERSION}/Emotion-Studio-Engine-{VERSION}-{PLATFORM}.tar.xz"
                );
                (sha.into(), bytes.into(), url)
            }
            (None, None) => return None,
        };
        // One of each for as long as the app runs.
        let keep = |text: String| -> &'static str { text.leak() };
        Some(Artifact {
            name: "Scene engine",
            label: "rustc · fframes",
            file: keep(format!("{PREFIX}{VERSION}")),
            url: keep(url),
            bytes: bytes.parse().ok()?,
            sha: keep(sha),
        })
    });
    *PACKAGE
}

/// `EMOTION_TEST_ENGINE=<SHA-256>:<bytes>:<archive>` stands for a release in scripted runs.
fn fixture() -> Option<(String, String, String)> {
    if !cfg!(debug_assertions) || !rune::is_headless() {
        return None;
    }
    let text = std::env::var("EMOTION_TEST_ENGINE").ok()?;
    let mut parts = text.splitn(3, ':').map(str::to_owned);
    let (sha, bytes, archive) = (parts.next()?, parts.next()?, parts.next()?);
    Some((sha, bytes, format!("file://{archive}")))
}

/// Where the models of scripted runs are, which have no preferences on disk.
pub fn fixture_folder() -> Option<PathBuf> {
    fixture()?;
    Some(PathBuf::from(std::env::var_os("RUNE_PREFS_DIR")?).join("models"))
}

/// When to try a failed setup again, as the app cannot do its main work without the engine. After
/// the last one, the person or the next start of the app does.
#[derive(Default)]
pub struct Retry {
    failures: usize,
    at: Option<Instant>,
}

impl Retry {
    const WAITS: [u64; 5] = [15, 60, 300, 900, 1800];

    pub fn failed(&mut self, now: Instant) {
        let wait = Self::WAITS.get(self.failures);
        self.at = wait.map(|&wait| now + Duration::from_secs(wait));
        self.failures += 1;
    }

    /// The person stopped it or started it, or it went well.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// How long to wait. Zero, once, when it is time.
    pub fn wait(&mut self, now: Instant) -> Option<Duration> {
        let wait = self.at?.saturating_duration_since(now);
        if wait.is_zero() {
            self.at = None;
        }
        Some(wait)
    }
}

/// Whether scenes can be compiled, now or after a download.
pub fn is_available() -> bool {
    Engine::find().is_some() || package().is_some()
}

/// Uses the engine in `root` from now on, and clears those of other versions, as nothing else can.
pub fn use_from(root: &Path) {
    let Some(package) = package() else { return };
    emotion_scenes::installed_at(root.join(package.file));
    let root = root.to_owned();
    std::thread::spawn(move || prune(&root, package.file, ABANDONED));
}

fn prune(root: &Path, keep: &str, abandoned: Duration) {
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let is_left = || {
            let changed = entry.metadata().and_then(|m| m.modified()).ok();
            let age = changed.and_then(|at| at.elapsed().ok());
            age.is_some_and(|age| age >= abandoned)
        };
        let old =
            name.starts_with(PREFIX) && name != keep || name.starts_with(PARTIAL) && is_left();
        // Never follows a link.
        if old && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

pub(super) fn install(
    package: Artifact,
    root: &Path,
    force: bool,
    stop: &AtomicBool,
    mut report: impl FnMut(String),
) -> io::Result<()> {
    let dest = root.join(package.file);
    if !force && Engine::at(&dest).is_some() {
        return Ok(());
    }
    fs::create_dir_all(root)?;
    let temp = tempfile::Builder::new().prefix(PARTIAL).tempdir_in(root)?;
    let archive = Artifact {
        file: "engine.tar.xz",
        ..package
    };
    archive.prepare(temp.path(), true, stop, &mut report)?;
    check_cancel(stop)?;
    report("Unpacking…".into());
    let payload = temp.path().join("payload");
    fs::create_dir(&payload)?;
    runtime::run(
        Command::new("/usr/bin/tar").args(["-xJf", "engine.tar.xz", "-C", "payload"]),
        temp.path(),
        "Unpacking",
    )?;
    check_cancel(stop)?;
    if Engine::at(&payload).is_none() {
        return Err(io::Error::other("Incomplete download"));
    }
    runtime::replace(temp, &payload, &dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn package(folder: &Path, complete: bool) -> Artifact {
        let content = tempfile::tempdir().unwrap();
        let host = format!("{}-apple-darwin", std::env::consts::ARCH);
        fs::write(content.path().join("id"), "id").unwrap();
        fs::write(content.path().join("host"), &host).unwrap();
        if complete {
            let ext = emotion_scenes::LIBRARY;
            for file in [
                "toolchain/bin/rustc".to_string(),
                format!("toolchain/lib/librustc_driver-test.{ext}"),
                format!("toolchain/lib/rustlib/{host}/bin/rust-lld"),
                format!("toolchain/lib/rustlib/{host}/lib/libstd-test.{ext}"),
                format!("sdk/libemotion_engine.{ext}"),
                "sdk/libfframes-test.rmeta".into(),
                "stubs/usr/lib/libSystem.tbd".into(),
            ] {
                let path = content.path().join(file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, "test").unwrap();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
                }
            }
        }
        let archive = folder.join("engine.tar.xz");
        let tar = Command::new("/usr/bin/tar")
            .arg("-C")
            .arg(content.path())
            .arg("-cJf")
            .arg(&archive)
            .arg(".")
            .status();
        assert!(tar.unwrap().success());
        let bytes = fs::read(&archive).unwrap();
        Artifact {
            name: "Scene engine",
            label: "",
            file: "scene-engine-2",
            url: format!("file://{}", archive.display()).leak(),
            bytes: bytes.len() as u64,
            sha: format!("{:x}", Sha256::digest(&bytes)).leak(),
        }
    }

    fn names(folder: &Path) -> Vec<String> {
        let items = fs::read_dir(folder).unwrap().flatten();
        let mut names: Vec<_> = items
            .map(|item| item.file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn an_engine_is_there_whole_or_not_at_all() {
        let (from, models) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let root = models.path();
        let go = AtomicBool::default();
        let good = package(from.path(), true);

        // Another file than the one this app was made with.
        let other = Artifact { sha: "00", ..good };
        assert!(install(other, root, false, &go, |_| {}).is_err());
        // Stopped by the person.
        let stop = AtomicBool::new(true);
        assert!(install(good, root, false, &stop, |_| {}).is_err());
        assert!(names(root).is_empty());

        let mut said = Vec::new();
        install(good, root, false, &go, |words| said.push(words)).unwrap();
        assert_eq!(said.last().unwrap(), "Unpacking…");
        assert_eq!(names(root), [good.file]);
        assert_eq!(Engine::at(&root.join(good.file)).unwrap().id, "id");

        // What is there needs no network, and stays when a new download is bad.
        let gone = Artifact {
            url: "invalid",
            ..good
        };
        install(gone, root, false, &go, |_| panic!("it is there")).unwrap();
        assert!(install(gone, root, true, &go, |_| {}).is_err());
        let compiler = root.join(good.file).join("toolchain/bin/rustc");
        fs::remove_file(&compiler).unwrap();
        assert!(Engine::at(&root.join(good.file)).is_none());
        install(good, root, false, &go, |_| {}).unwrap();
        assert!(compiler.is_file());
        let empty = package(from.path(), false);
        assert!(install(empty, root, true, &go, |_| {}).is_err());
        assert_eq!(names(root), [good.file]);
        assert!(Engine::at(&root.join(good.file)).is_some());
    }

    #[test]
    fn a_failed_setup_is_tried_again_a_few_times() {
        let mut now = Instant::now();
        let mut retry = Retry::default();
        assert_eq!(retry.wait(now), None);
        for seconds in Retry::WAITS {
            retry.failed(now);
            let wait = Duration::from_secs(seconds);
            assert_eq!(retry.wait(now), Some(wait));
            now += wait;
            assert_eq!(retry.wait(now), Some(Duration::ZERO));
            assert_eq!(retry.wait(now), None);
        }
        retry.failed(now);
        assert_eq!(retry.wait(now), None);
        retry.clear();
        retry.failed(now);
        assert!(retry.wait(now).is_some());
    }

    #[test]
    fn engines_of_other_versions_and_what_a_closed_app_left_are_cleared() {
        let models = tempfile::tempdir().unwrap();
        for folder in [
            "scene-engine-1",
            "scene-engine-2",
            ".scene-engine-x",
            "media-arm64-v1",
        ] {
            fs::create_dir(models.path().join(folder)).unwrap();
        }
        fs::write(models.path().join("ggml-base.bin"), "").unwrap();
        prune(models.path(), "scene-engine-2", ABANDONED);
        assert!(models.path().join(".scene-engine-x").exists());
        prune(models.path(), "scene-engine-2", Duration::ZERO);
        assert_eq!(
            names(models.path()),
            ["ggml-base.bin", "media-arm64-v1", "scene-engine-2"]
        );
    }
}
