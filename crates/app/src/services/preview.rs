//! A preview is session-only. Replaying it never calls the provider again.
use std::{
    io::Write,
    process::{Child, Command, Stdio},
};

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
