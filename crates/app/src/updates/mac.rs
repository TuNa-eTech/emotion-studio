//! Stage a previously verified DMG without touching the running bundle. Commit
//! only once Studio has checked again that the window can safely close.
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rustix::fs::{Access, CWD, RenameFlags, access, renameat_with};
use tempfile::TempDir;

const APP: &str = "Emotion Studio.app";
const EXE: &str = "Contents/MacOS/emotion-studio";
const PLIST: &str = "Contents/Info.plist";
const MANUAL: &str = "Install the update from emotionstudio.dev in Applications.";
const INVALID: &str =
    "This update could not be verified. Download it again from emotionstudio.dev.";
const CHANGED: &str = "The app changed during the update. Reopen it and check again.";

pub(super) struct Prepared {
    target: PathBuf,
    original: Identity,
    stage: TempDir,
    candidate: Identity,
}

pub(super) fn prepare(dmg: &Path, version: &str) -> Result<Prepared, String> {
    let exe = std::env::current_exe().map_err(|_| MANUAL)?;
    let target = destination(&exe, std::env::home_dir().as_deref())?;
    prepare_at(dmg, version, target, env!("CARGO_PKG_VERSION"))
}

fn destination(exe: &Path, home: Option<&Path>) -> Result<PathBuf, String> {
    let system = PathBuf::from("/Applications");
    let local = home.map(|h| h.join("Applications"));
    [Some(system), local]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(APP))
        .find(|app| app.join(EXE) == exe)
        .ok_or_else(|| MANUAL.into())
}

fn staging(parent: &Path) -> io::Result<TempDir> {
    tempfile::Builder::new()
        .prefix(".emotion-update-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(parent)
}

fn prepare_at(
    dmg: &Path,
    version: &str,
    target: PathBuf,
    running: &str,
) -> Result<Prepared, String> {
    let original = identify(&target).map_err(|_| MANUAL)?;
    access(&target, Access::WRITE_OK).map_err(|_| MANUAL)?;
    validate(&target, running).map_err(|_| MANUAL)?;
    let stage = staging(target.parent().ok_or(MANUAL)?).map_err(|_| MANUAL)?;
    let app = stage.path().join(APP);
    copy_image(dmg, &app)?;
    let candidate = identify(&app).map_err(|_| INVALID)?;
    validate(&app, version)?;
    Ok(Prepared {
        target,
        original,
        stage,
        candidate,
    })
}

fn copy_image(dmg: &Path, app: &Path) -> Result<(), String> {
    let root = staging(&std::env::temp_dir()).map_err(|_| MANUAL)?;
    let mount = root.path().join("disk");
    fs::create_dir(&mount).map_err(|_| MANUAL)?;
    let attached = Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-readonly",
            "-nobrowse",
            "-noautoopen",
            "-verify",
            "-mountpoint",
        ])
        .arg(&mount)
        .arg(dmg)
        .output()
        .is_ok_and(|o| o.status.success());
    // An image already open elsewhere may report success without mounting
    // here. Only copy from or detach our own dedicated mount point.
    if mount.metadata().map_err(|_| MANUAL)?.dev()
        == root.path().metadata().map_err(|_| MANUAL)?.dev()
    {
        return Err("Could not open the update. Eject any open installer and try again.".into());
    }
    let copied = attached
        && Command::new("/usr/bin/ditto")
            .arg(mount.join(APP))
            .arg(app)
            .output()
            .is_ok_and(|o| o.status.success());
    if !Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(&mount)
        .output()
        .is_ok_and(|o| o.status.success())
    {
        let _ = root.keep();
        return Err("Could not eject the update disk. Eject it and try again.".into());
    }
    if !copied {
        return Err("Could not copy the update. Check free space and try again.".into());
    }
    Ok(())
}

fn validate(app: &Path, version: &str) -> Result<(), String> {
    access(app.join(EXE), Access::EXEC_OK).map_err(|_| INVALID)?;
    let output = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(app.join(PLIST))
        .output()
        .map_err(|_| INVALID)?;
    let plist: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|_| INVALID)?;
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    if !output.status.success()
        || plist["CFBundleIdentifier"] != crate::studio::APP_ID
        || plist["CFBundleExecutable"] != "emotion-studio"
        || plist["CFBundleShortVersionString"] != version
        || !Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict", "--architecture", arch])
            .arg(app)
            .output()
            .is_ok_and(|o| o.status.success())
    {
        return Err(INVALID.into());
    }
    Ok(())
}

// Detect replacement by another installer or changes after validation.
type Stamp = (u64, u64, i64, i64);
type Identity = [Stamp; 5];
fn identify(app: &Path) -> io::Result<Identity> {
    fn stamp(path: &Path, directory: bool) -> io::Result<Stamp> {
        let meta = path.symlink_metadata()?;
        if (directory && !meta.is_dir()) || (!directory && !meta.is_file()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok((meta.dev(), meta.ino(), meta.mtime(), meta.mtime_nsec()))
    }
    Ok([
        stamp(app, true)?,
        stamp(&app.join("Contents"), true)?,
        stamp(&app.join("Contents/MacOS"), true)?,
        stamp(&app.join(EXE), false)?,
        stamp(&app.join(PLIST), false)?,
    ])
}

// Wait for the old process to release its locks. If it fails to quit or its
// PID gets reused, leave the new copy in Applications for the next launch.
const RELAUNCH: &str = r#"
    n=0
    while kill -0 "$1" 2>/dev/null; do
        n=$((n + 1))
        [ "$n" -le 300 ] || exit 1
        /bin/sleep 0.2
    done
    exec /usr/bin/open -n "$2"
"#;

impl Prepared {
    pub(super) fn install(self) -> Result<(), String> {
        self.exchange(|app| {
            Command::new("/bin/sh")
                .args(["-c", RELAUNCH, "relaunch"])
                .arg(std::process::id().to_string())
                .arg(app)
                .current_dir("/")
                .env_remove("BASH_ENV")
                .env_remove("ENV")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
                .map(|_| ())
        })
    }

    fn exchange(self, schedule: impl FnOnce(&Path) -> io::Result<()>) -> Result<(), String> {
        let staged = self.stage.path().join(APP);
        let swap = || renameat_with(CWD, &staged, CWD, &self.target, RenameFlags::EXCHANGE);
        if identify(&self.target).ok() != Some(self.original)
            || identify(&staged).ok() != Some(self.candidate)
        {
            return Err(CHANGED.into());
        }
        swap().map_err(|_| MANUAL)?;
        // Recheck both identities after the atomic swap before the previous
        // version becomes eligible for removal when the staging folder drops.
        if identify(&staged).ok() != Some(self.original)
            || identify(&self.target).ok() != Some(self.candidate)
            || schedule(&self.target).is_err()
        {
            if swap().is_err() {
                // Never delete the backup if the exchange could not be undone.
                let _ = self.stage.keep();
                return Err(MANUAL.into());
            }
            return Err("Could not restart. The previous version was restored.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
