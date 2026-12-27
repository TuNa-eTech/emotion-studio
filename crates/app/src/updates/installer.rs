//! Hand the verified package to Windows Setup or the Ubuntu package handler.
//! Neither platform needs an elevated Studio process.
use std::path::{Path, PathBuf};
use std::process::Command;

const MANUAL: &str = "Couldn’t open the installer. Install the update from emotionstudio.dev.";

pub(super) struct Prepared {
    file: PathBuf,
    #[cfg(windows)]
    _read_lock: std::fs::File,
}

pub(super) fn prepare(file: &Path) -> Result<Prepared, String> {
    #[cfg(windows)]
    let _read_lock = {
        use std::os::windows::fs::OpenOptionsExt;
        // Keep the exact installer read-only from the final digest until CreateProcess.
        std::fs::File::options()
            .read(true)
            .share_mode(1)
            .open(file)
            .map_err(|_| MANUAL)?
    };
    #[cfg(target_os = "linux")]
    if !Path::new("/usr/bin/gio").is_file() {
        return Err(MANUAL.into());
    }
    Ok(Prepared {
        file: file.to_owned(),
        #[cfg(windows)]
        _read_lock,
    })
}

impl Prepared {
    pub(super) fn install(self) -> Result<(), String> {
        #[cfg(windows)]
        {
            // Only the update path in studio.iss waits for our PID and reopens
            // Studio. Show progress/errors, never close other apps or reboot.
            Command::new(&self.file)
                .current_dir(self.file.parent().ok_or(MANUAL)?)
                .args(["/SP-", "/SILENT", "/NORESTART", "/NOCLOSEAPPLICATIONS"])
                .arg(format!("/STUDIOUPDATE={}", std::process::id()))
                .spawn()
                .map(|_| ())
                .map_err(|_| MANUAL.to_owned())
        }
        #[cfg(target_os = "linux")]
        {
            // GIO returns when the desktop takes the file, before the user confirms
            // the system transaction. Keep Studio open if there is no handler.
            Command::new("/usr/bin/gio")
                .arg("open")
                .arg(self.file)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
                .then_some(())
                .ok_or_else(|| MANUAL.to_owned())
        }
    }
}
