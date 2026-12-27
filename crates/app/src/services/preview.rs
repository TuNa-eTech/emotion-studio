//! A preview is session-only. Replaying it never calls the provider again.
#[cfg(not(target_os = "macos"))]
use rune::{Player as Child, PlayerState};
use std::io::Write;
#[cfg(target_os = "macos")]
use std::process::{Child, Command, Stdio};

pub struct Audio {
    file: tempfile::NamedTempFile,
    child: Option<Child>,
}
impl Audio {
    pub fn new(bytes: &[u8]) -> std::io::Result<Self> {
        let mut file = tempfile::Builder::new().suffix(".mp3").tempfile()?;
        file.write_all(bytes)?;
        Ok(Self { file, child: None })
    }
    pub fn playing(&self) -> bool {
        self.child.is_some()
    }
    #[cfg(not(target_os = "macos"))]
    pub fn play(&mut self) -> Result<(), String> {
        self.stop();
        let player = Child::audio(self.file.path());
        player.play();
        self.child = Some(player);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    pub fn poll(&mut self) -> Option<bool> {
        let success = match self.child.as_ref()?.state() {
            PlayerState::Ended => true,
            PlayerState::Failed(_) => false,
            _ => return None,
        };
        self.stop();
        Some(success)
    }
    #[cfg(not(target_os = "macos"))]
    pub fn stop(&mut self) {
        self.child = None;
    }
    #[cfg(target_os = "macos")]
    pub fn play(&mut self) -> Result<(), String> {
        self.stop();
        self.child = Some(
            Command::new("/usr/bin/afplay")
                .arg(self.file.path())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| "Could not start audio playback on this Mac.".to_string())?,
        );
        Ok(())
    }
    #[cfg(target_os = "macos")]
    pub fn poll(&mut self) -> Option<bool> {
        match self.child.as_mut()?.try_wait() {
            Ok(None) => None,
            Ok(Some(status)) => {
                self.child = None;
                Some(status.success())
            }
            Err(_) => {
                self.stop();
                Some(false)
            }
        }
    }
    #[cfg(target_os = "macos")]
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
impl Drop for Audio {
    fn drop(&mut self) {
        self.stop()
    }
}
