//! Check for a stable desktop release independently of accounts, projects and AI.
//! Only the foreground Install action can cross from a verified cache to an OS installer.
mod feed;
#[cfg(not(target_os = "macos"))]
mod installer;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(test)]
mod tests;

use crate::{pages::Page, settings::Section, studio::Studio};
use feed::Release;
#[cfg(not(target_os = "macos"))]
use installer::Prepared;
#[cfg(target_os = "macos")]
use mac::Prepared;
use rune::Tx;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const DAY: f64 = 86_400.;
const STORAGE: &str = "Couldn’t open the updates folder. Check your storage and try again.";
const CHANGED: &str = "This release has changed. Check for updates again.";

enum Outcome {
    Checked(Option<Release>),
    Downloaded,
    Prepared(Box<Prepared>),
}

#[derive(Default)]
struct Transfer {
    cancel: AtomicBool,
    received: AtomicU64,
}

struct Job {
    handle: JoinHandle<Result<Outcome, String>>,
    progress: Arc<Transfer>,
    automatic: bool,
}

impl Job {
    fn spawn(
        automatic: bool,
        work: impl FnOnce(&Transfer) -> Result<Outcome, String> + Send + 'static,
    ) -> Self {
        let progress = Arc::new(Transfer::default());
        let transfer = progress.clone();
        Self {
            handle: std::thread::spawn(move || work(&transfer)),
            progress,
            automatic,
        }
    }
}

pub enum Phase {
    Idle,
    Checking,
    Current,
    Available {
        version: String,
        size: u64,
    },
    Downloading {
        version: String,
        received: u64,
        size: u64,
    },
    Ready {
        version: String,
    },
    Installing,
    Failed(String),
}
pub struct Updates {
    pub automatic: bool,
    pub dismissed: bool,
    pub phase: Phase,
    dir: Option<PathBuf>,
    selected: Option<Release>,
    job: Option<Job>,
    next: Option<f64>,
    pub notice: Option<String>,
}

impl Updates {
    pub fn new(automatic: bool, dir: Option<PathBuf>) -> Self {
        let phase = if cfg!(debug_assertions) && rune::is_headless() {
            let version = "1.2.3".to_owned();
            let size = 36_000_000;
            match std::env::var("EMOTION_TEST_UPDATE").as_deref() {
                Ok("available") => Phase::Available { version, size },
                Ok("downloading") => Phase::Downloading {
                    version,
                    received: 12_000_000,
                    size,
                },
                Ok("ready") => Phase::Ready { version },
                Ok("current") => Phase::Current,
                Ok("checking") => Phase::Checking,
                Ok("failed") => Phase::Failed(
                    "Couldn’t verify the download. Check your connection and try again.".into(),
                ),
                _ => Phase::Idle,
            }
        } else {
            Phase::Idle
        };
        Self {
            automatic,
            phase,
            dismissed: false,
            notice: None,
            dir,
            selected: None,
            job: None,
            next: None,
        }
    }

    pub fn startup(&mut self) {
        self.next = Some(5.);
    }

    fn schedule(&mut self, now: f64, failed: bool) {
        if self.next.is_some() {
            self.next = Some(now + if failed { 3600. } else { DAY });
        }
    }

    fn due(&self, now: f64) -> Option<f64> {
        if !self.automatic || self.job.is_some() || matches!(self.phase, Phase::Installing) {
            return None;
        }
        Some((self.next? - now).max(0.))
    }

    fn check(&mut self, automatic: bool) {
        if self.job.is_some() || rune::is_headless() {
            return;
        }
        self.notice = None;
        self.phase = Phase::Checking;
        let dir = self.dir.clone();
        self.job = Some(Job::spawn(automatic, move |_| {
            if let Some(dir) = dir
                && dir.exists()
                && private_cache(&dir).is_ok()
            {
                feed::prune(&dir, CURRENT);
            }
            feed::latest(CURRENT).map(Outcome::Checked)
        }));
    }

    fn offer(&mut self) {
        if let Some(release) = &self.selected {
            self.phase = Phase::Available {
                version: release.version.clone(),
                size: release.size,
            };
        }
    }

    fn download(&mut self, automatic: bool) {
        let Some(release) = self.selected.clone() else {
            return;
        };
        if self.job.is_some() || !matches!(self.phase, Phase::Available { .. }) {
            return;
        }
        let Some(dir) = self.dir.clone() else {
            self.phase = Phase::Failed(STORAGE.into());
            return;
        };
        self.phase = Phase::Downloading {
            version: release.version.clone(),
            received: 0,
            size: release.size,
        };
        self.job = Some(Job::spawn(automatic, move |progress| {
            private_cache(&dir)?;
            feed::download(&release, &dir, |received| {
                progress.received.store(received, Ordering::Relaxed);
                !progress.cancel.load(Ordering::Relaxed)
            })?;
            feed::prune(&dir, &release.version);
            Ok(Outcome::Downloaded)
        }));
    }

    fn cancel(&mut self) {
        if let Some(job) = &self.job {
            job.progress.cancel.store(true, Ordering::Relaxed);
        }
        // A late disk or network completion can never change the next job's state.
        if !matches!(self.phase, Phase::Installing) {
            self.job = None;
            if matches!(self.phase, Phase::Downloading { .. }) {
                self.offer();
            } else {
                self.phase = Phase::Idle;
            }
        }
    }

    pub fn shutdown(&mut self) {
        self.cancel();
        // A mounted disk and a staged bundle must be cleaned up even on Cmd-Q.
        if let Some(job) = self.job.take() {
            let _ = job.handle.join();
        }
    }

    fn ready(&mut self, notice: Option<String>) {
        if let Some(release) = &self.selected {
            self.phase = Phase::Ready {
                version: release.version.clone(),
            };
            self.notice = notice;
        }
    }

    fn prepare(&mut self) {
        let (Some(release), Some(dir)) = (self.selected.clone(), self.dir.clone()) else {
            return;
        };
        if self.job.is_some() || !matches!(self.phase, Phase::Ready { .. }) {
            return;
        }
        self.phase = Phase::Installing;
        self.notice = None;
        self.job = Some(Job::spawn(false, move |progress| {
            // A release can be withdrawn or superseded while the app stays open.
            require_current(&release, feed::latest(CURRENT)?)?;
            private_cache(&dir)?;
            let path = dir.join(&release.filename);
            #[cfg(not(target_os = "macos"))]
            let prepared = installer::prepare(&path)?;
            feed::verify(&release, &path)?;
            if progress.cancel.load(Ordering::Relaxed) {
                return Err("Restart cancelled.".into());
            }
            #[cfg(target_os = "macos")]
            let prepared = mac::prepare(&path, &release.version)?;
            Ok(Outcome::Prepared(Box::new(prepared)))
        }));
    }

    fn finish(
        &mut self,
        now: f64,
        automatic: bool,
        result: Result<Outcome, String>,
    ) -> Option<Prepared> {
        self.schedule(now, result.is_err());
        match result {
            Err(e) => self.phase = Phase::Failed(e),
            Ok(Outcome::Checked(None)) => {
                self.phase = Phase::Current;
                self.selected = None;
            }
            Ok(Outcome::Checked(Some(release))) => {
                if self.selected.as_ref() != Some(&release) || !automatic {
                    self.dismissed = false;
                }
                self.selected = Some(release);
                self.offer();
                if automatic {
                    self.download(true);
                }
            }
            Ok(Outcome::Downloaded) => self.ready(None),
            Ok(Outcome::Prepared(prepared)) => return Some(*prepared),
        }
        None
    }
}

fn require_current(release: &Release, latest: Option<Release>) -> Result<(), String> {
    (Some(release) == latest.as_ref())
        .then_some(())
        .ok_or_else(|| CHANGED.into())
}

fn private_cache(dir: &Path) -> Result<(), String> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if let Err(e) = builder.create(dir)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(STORAGE.into());
    }
    let meta = dir.symlink_metadata().map_err(|_| STORAGE)?;
    if !meta.is_dir() {
        return Err(STORAGE.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(STORAGE.into());
        }
    }
    Ok(())
}

impl Studio {
    pub fn check_for_updates(&mut self) {
        self.updates.check(false);
    }
    pub fn toggle_updates(&mut self) {
        if matches!(self.updates.phase, Phase::Installing) {
            return;
        }
        let enabled = !self.updates.automatic;
        self.updates.automatic = enabled;
        self.remember("automatic-updates", &enabled);
        if !enabled && self.updates.job.as_ref().is_some_and(|job| job.automatic) {
            self.updates.cancel();
        } else if enabled && self.updates.next.is_some() {
            self.updates.next = Some(0.);
        }
    }
    pub fn download_update(&mut self) {
        self.updates.download(false);
    }
    pub fn cancel_update(&mut self) {
        if matches!(self.updates.phase, Phase::Downloading { .. }) {
            self.updates.cancel();
        }
    }
    pub fn update_notes(&mut self, tx: &mut Tx) {
        if let Some(release) = &self.updates.selected {
            let _ = tx.open_url(&format!(
                "https://github.com/TuNa-eTech/emotion-studio/releases/tag/v{}",
                release.version
            ));
        }
    }
    pub fn dismiss_update(&mut self) {
        self.updates.dismissed = true;
    }

    fn at_updates(&self) -> bool {
        self.pages.now == Page::Settings
            && self.settings.section == Section::About
            && self.settings.search.text.trim().is_empty()
    }

    pub fn install_update(&mut self) {
        if !self.at_updates() {
            return;
        }
        if let Some(block) = self.restart_blocker() {
            self.updates.notice = Some(block.into());
            return;
        }
        if !cfg!(debug_assertions) && !rune::is_headless() {
            self.updates.prepare();
        }
    }

    pub fn poll_updates(&mut self, now: f64, tx: &mut Tx) -> bool {
        if matches!(self.updates.phase, Phase::Installing) && !self.at_updates() {
            self.updates.cancel();
        }
        let u = &mut self.updates;
        let mut redraw = false;
        if let Some(job) = &u.job {
            if job.handle.is_finished() {
                let job = u.job.take().unwrap();
                let result = job
                    .handle
                    .join()
                    .unwrap_or_else(|_| Err("Check for updates again.".into()));
                if job.progress.cancel.load(Ordering::Relaxed) {
                    u.ready(Some("Restart cancelled.".into()));
                } else if let Some(prepared) = u.finish(now, job.automatic, result) {
                    self.apply_update(prepared, tx);
                    return true;
                }
                redraw = true;
            } else if let Phase::Downloading { received, .. } = &mut u.phase {
                let bytes = job.progress.received.load(Ordering::Relaxed);
                redraw = *received != bytes;
                *received = bytes;
            }
        }
        if let Some(delay) = u.due(now) {
            if delay == 0. {
                u.check(true);
                redraw = true;
            } else {
                tx.wake_after(Duration::from_secs_f64(delay));
            }
        }
        if u.job.is_some() {
            tx.wake_after(Duration::from_millis(120));
        }
        redraw
    }

    fn restart_blocker(&self) -> Option<&'static str> {
        if self.dna.form.is_some() {
            return Some("Save or close the open Creative DNA form before updating.");
        }
        if self.review.sketch.is_some() {
            return Some("Finish or discard your review note in the editor before updating.");
        }
        if self.exporter.status().is_some() || self.exporter.cover.is_busy() {
            return Some("Wait for the export to finish before updating.");
        }
        if self.media.importer.waiting > 0
            || self.media.importer.is_copying()
            || self.review.photos.saving > 0
            || self.settings.disk.cleaning
            || self.pages.finder.is_busy()
        {
            return Some("Wait for file operations to finish before updating.");
        }
        if self.chat.is_working()
            || self.chat.local.job.is_some()
            || self.dna.job.is_some()
            || self.dna_chat.job.is_some()
            || self.brand.chat.busy()
            || self.brand.sources.busy()
            || self.ai.loading
            || self.ai.managed.blocks_restart()
            || self.ai.data().is_some_and(|d| {
                d.jobs
                    .iter()
                    .any(|j| j.state == emotion_ai_runtime::State::Running)
            })
        {
            return Some("Wait for the current task to finish before updating.");
        }
        if self
            .downloads
            .states
            .iter()
            .any(|s| matches!(s, crate::models::State::Busy(_)))
        {
            return Some("Finish or cancel model downloads before updating.");
        }
        if self.account.is_busy() || self.account.wallet.busy() {
            return Some("Finish your account activity before updating.");
        }
        if !self.settings.failed.is_empty() {
            return Some("Save your settings before updating.");
        }
        None
    }

    fn apply_update(&mut self, prepared: Prepared, tx: &mut Tx) {
        // Preparation can take seconds. Check again in the same turn as the handoff.
        if let Some(block) = self.restart_blocker() {
            self.updates.ready(Some(block.into()));
            return;
        }
        self.finish_writing();
        self.save_review_draft();
        self.save();
        if !self.projects.saver.flush_checked() || !self.dna_chat.save(&self.dna_store()) {
            self.updates.ready(Some(
                "Couldn’t save your work. Check disk space and save again before updating.".into(),
            ));
            return;
        }
        match prepared.install() {
            Ok(()) => {
                // Rune's programmatic quit skips the normal on_close hook.
                self.close(tx);
                tx.quit();
            }
            Err(e) => self.updates.ready(Some(e)),
        }
    }
}
