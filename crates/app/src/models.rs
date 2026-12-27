//! Managed weights live beside preferences. Only verified files reach local tools.
pub mod engine;
pub mod runtime;
use runtime::RUNTIMES;
/// Its place among the downloads, after the runtimes.
pub const ENGINE: usize = MODELS.len() + RUNTIMES.len();
const COUNT: usize = ENGINE + 1;
use crate::{chat_local::Options, studio::Studio};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

#[derive(Clone, Copy)]
pub struct Artifact {
    pub name: &'static str,
    pub label: &'static str,
    file: &'static str,
    pub url: &'static str,
    pub bytes: u64,
    sha: &'static str,
}

pub const MODELS: [Artifact; 3] = [
    Artifact {
        name: "Whisper",
        label: "Whisper Base · multilingual",
        file: "ggml-base.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base.bin",
        bytes: 147951465,
        sha: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
    },
    Artifact {
        name: "Language",
        label: "Qwen2.5 0.5B Instruct · Q4_K_M",
        file: "qwen2.5-0.5b-instruct-q4_k_m.gguf",
        url: "https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF/resolve/9217f5db79a29953eb74d5343926648285ec7e67/qwen2.5-0.5b-instruct-q4_k_m.gguf",
        bytes: 491400032,
        sha: "74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db",
    },
    Artifact {
        name: "Cutout",
        label: "U²-NetP",
        file: "u2netp.onnx",
        url: "https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2netp.onnx",
        bytes: 4574861,
        sha: "309c8469258dda742793dce0ebea8e6dd393174f89934733ecc8b14c76f4ddd8",
    },
];

fn check_cancel(stop: &AtomicBool) -> io::Result<()> {
    if stop.load(Ordering::Relaxed) {
        Err(io::Error::other("Cancelled"))
    } else {
        Ok(())
    }
}
impl Artifact {
    fn verify(
        self,
        mut input: impl Read,
        mut out: impl Write,
        stop: &AtomicBool,
        mut progress: impl FnMut(u64),
    ) -> io::Result<()> {
        let mut digest = Sha256::new();
        let mut buf = [0; 65536];
        let mut total = 0;
        loop {
            check_cancel(stop)?;
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > self.bytes {
                return Err(io::Error::other("Unexpected file size"));
            }
            digest.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            progress(total);
        }
        if total != self.bytes || format!("{:x}", digest.finalize()) != self.sha {
            return Err(io::Error::other("Incomplete or corrupt download"));
        }
        Ok(())
    }

    fn install(
        self,
        dir: &Path,
        input: impl Read,
        stop: &AtomicBool,
        progress: impl FnMut(u64),
    ) -> io::Result<()> {
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        self.verify(input, &mut temp, stop, progress)?;
        temp.as_file().sync_all()?;
        check_cancel(stop)?;
        temp.persist(dir.join(self.file))?;
        Ok(())
    }

    fn prepare(
        self,
        dir: &Path,
        force: bool,
        stop: &AtomicBool,
        mut status: impl FnMut(String),
    ) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        if !force && let Ok(file) = File::open(dir.join(self.file)) {
            status("Verifying…".into());
            if self.verify(file, io::sink(), stop, |_| {}).is_ok() {
                return Ok(());
            }
        }
        check_cancel(stop)?;
        let mut last = None;
        let mut progress = |status: &mut dyn FnMut(String), n: u64| {
            let percent = n * 100 / self.bytes;
            if last != Some(percent) {
                last = Some(percent);
                status(format!("Downloading {percent}%"));
            }
        };
        if cfg!(debug_assertions)
            && let Some(file) = self.url.strip_prefix("file://")
        {
            let file = File::open(file)?;
            return self.install(dir, file, stop, |n| progress(&mut status, n));
        }
        status("Connecting…".into());
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_global(Some(Duration::from_secs(1800)))
            .build()
            .into();
        let mut response = agent.get(self.url).call().map_err(|e| match e {
            ureq::Error::StatusCode(code) => io::Error::other(format!("HTTP {code}")),
            _ => io::Error::other("Connection failed"),
        })?;
        let body = response.body_mut().as_reader();
        self.install(dir, body, stop, |n| progress(&mut status, n))
    }
}

impl Artifact {
    fn slot(self, options: &mut Options) -> &mut Option<PathBuf> {
        match self.name {
            "Whisper" => &mut options.whisper,
            "Language" => &mut options.llm,
            _ => &mut options.mask,
        }
    }

    fn enable(self, options: &mut Options, path: PathBuf) {
        *self.slot(options) = Some(path);
        options.sizes.insert(self.name.into(), self.bytes);
        options.disabled_models.remove(self.name);
    }
}

#[derive(Default)]
pub enum State {
    #[default]
    Idle,
    Busy(String),
    Failed(String),
    Ready,
}

enum Event {
    Progress(String),
    Finished(io::Result<()>),
}

#[derive(Default)]
pub struct Downloads {
    dir: Option<PathBuf>,
    pub states: [State; COUNT],
    active: [Option<mpsc::Receiver<Event>>; COUNT],
    stop: [Arc<AtomicBool>; COUNT],
    retry: engine::Retry,
}

impl Downloads {
    pub fn startup(&mut self, options: &mut Options, dir: PathBuf, wake: rune::Waker) {
        self.dir = Some(dir.clone());
        for i in MODELS.len()..ENGINE {
            self.start(i, false, wake.clone());
        }
        for (i, model) in MODELS.iter().enumerate() {
            if options.disabled_models.contains(model.name) {
                continue;
            }
            let slot = model.slot(options);
            if slot.is_none() || slot.as_ref() == Some(&dir.join(model.file)) {
                // Keep cached weights unavailable to jobs until verified.
                *slot = None;
                self.start(i, false, wake.clone());
            }
        }
    }

    /// Sets up the engine for scenes, unless it is there.
    pub fn set_up_engine(&mut self, wake: rune::Waker) {
        if self.dir.is_some() && engine::package().is_some() {
            self.start(ENGINE, false, wake);
        }
    }

    /// Tries a failed setup again when it is time. Returns when to ask again.
    fn retry_engine(&mut self, wake: Option<rune::Waker>) -> Option<Duration> {
        let wait = self.retry.wait(std::time::Instant::now())?;
        if wait.is_zero() {
            self.set_up_engine(wake?);
            return None;
        }
        Some(wait)
    }

    pub fn keep_in(&mut self, dir: PathBuf) {
        self.dir = Some(dir);
    }

    pub fn directory(&self) -> Option<PathBuf> {
        self.dir.clone()
    }
    pub fn cancel(&mut self, i: usize) {
        if self.active[i].is_some() {
            self.stop[i].store(true, Ordering::Relaxed);
            self.states[i] = State::Busy("Cancelling…".into())
        }
    }
    pub fn managed(&self, i: usize, path: &Path) -> bool {
        self.dir
            .as_ref()
            .is_some_and(|d| d.join(MODELS[i].file) == path)
    }

    // Independent workers keep a slow or offline host from blocking cached models.
    fn start(&mut self, i: usize, force: bool, wake: rune::Waker) {
        if self.active[i].is_some() {
            return;
        }
        let Some(dir) = self.dir.clone() else {
            self.states[i] = State::Failed("Model storage unavailable".into());
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.stop[i] = Arc::default();
        let stop = self.stop[i].clone();
        let result = std::thread::Builder::new()
            .name("local model".into())
            .spawn(move || {
                let send = |event| {
                    if tx.send(event).is_ok() {
                        wake()
                    }
                };
                let report = |s| send(Event::Progress(s));
                let result = if let Some(model) = MODELS.get(i) {
                    model.prepare(&dir, force, &stop, report)
                } else if i == ENGINE {
                    engine::package()
                        .ok_or_else(|| io::Error::other("Not part of this build"))
                        .and_then(|package| engine::install(package, &dir, force, &stop, report))
                } else {
                    runtime::install(&dir, i - MODELS.len(), force, &stop, report)
                };
                send(Event::Finished(result));
            });
        match result {
            Ok(_) => {
                self.active[i] = Some(rx);
                self.states[i] = State::Busy("Starting…".into());
            }
            Err(e) => self.states[i] = State::Failed(e.to_string()),
        }
    }

    fn poll(&mut self, options: &mut Options) -> (bool, bool) {
        let mut changed = false;
        let mut news = false;
        for i in 0..COUNT {
            let Some(rx) = &self.active[i] else { continue };
            loop {
                let result = match rx.try_recv() {
                    Ok(Event::Progress(message)) => {
                        if !self.stop[i].load(Ordering::Relaxed) {
                            self.states[i] = State::Busy(message);
                        }
                        news = true;
                        continue;
                    }
                    Ok(Event::Finished(result)) => result,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Err(io::Error::other("Download interrupted"))
                    }
                };
                self.active[i] = None;
                if i == ENGINE {
                    match &result {
                        Err(_) if !self.stop[i].load(Ordering::Relaxed) => {
                            self.retry.failed(std::time::Instant::now());
                        }
                        _ => self.retry.clear(),
                    }
                }
                // A manual selection made during a download always wins.
                self.states[i] = match result {
                    Err(_) if self.stop[i].load(Ordering::Relaxed) => {
                        State::Failed("Cancelled".into())
                    }
                    Err(e) => State::Failed(e.to_string()),
                    Ok(()) => {
                        if i == ENGINE {
                            // `Engine::find` finds it.
                        } else if i >= MODELS.len() {
                            let index = i - MODELS.len();
                            options.runtimes[index] =
                                self.dir.as_ref().map(|d| d.join(RUNTIMES[index].file));
                        } else if let Some(model) = MODELS.get(i)
                            && model.slot(options).is_none()
                            && let Some(dir) = &self.dir
                        {
                            model.enable(options, dir.join(model.file));
                            changed = true;
                        }
                        State::Ready
                    }
                };
                news = true;
                break;
            }
        }
        (news, changed)
    }
}

impl Studio {
    pub fn forget_model(&mut self, i: usize) {
        if self.downloads.active[i].is_some() {
            return;
        }
        let model = MODELS[i];
        self.settings.model_errors[i] = None;
        self.set_access(|a| {
            *model.slot(a) = None;
            a.disabled_models.insert(model.name.into());
            a.sizes.remove(model.name);
        });
    }
    pub fn download_model(&mut self, i: usize) {
        if let Some(error) = self.settings.model_errors.get_mut(i) {
            *error = None
        }
        if let Some(wake) = self.chat.waker() {
            if i == ENGINE {
                self.downloads.retry.clear();
            }
            self.downloads.start(i, true, wake);
        }
    }

    pub fn poll_downloads(&mut self, tx: &mut rune::Tx) -> bool {
        let (news, changed) = self.downloads.poll(&mut self.chat.choice.access);
        if changed {
            self.remember_choice();
        }
        if news && matches!(self.downloads.states[ENGINE], State::Ready) {
            self.engine_is_here();
        }
        if let Some(wait) = self.downloads.retry_engine(self.waker.get().cloned()) {
            tx.wake_after(wait);
        }
        news
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_install_and_offline_reuse() {
        let dir = tempfile::tempdir().unwrap();
        let model = Artifact {
            bytes: 3,
            sha: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            url: "invalid",
            ..MODELS[0]
        };
        let file = dir.path().join(model.file);
        fs::write(&file, b"old").unwrap();
        let cancel = AtomicBool::default();
        assert!(
            model
                .install(dir.path(), &b"abc"[..], &cancel, |_| cancel
                    .store(true, Ordering::Relaxed))
                .is_err()
        );
        assert_eq!(fs::read(&file).unwrap(), b"old");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        for bad in [b"ab".as_slice(), b"abd", b"abcd"] {
            assert!(
                model
                    .install(dir.path(), bad, &AtomicBool::default(), |_| {})
                    .is_err()
            );
            assert_eq!(fs::read(&file).unwrap(), b"old");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        model
            .install(dir.path(), &b"abc"[..], &AtomicBool::default(), |_| {})
            .unwrap();
        model
            .prepare(dir.path(), false, &AtomicBool::default(), |_| {})
            .unwrap();
        assert!(
            model
                .prepare(dir.path(), true, &AtomicBool::default(), |_| {})
                .is_err()
        );
        assert_eq!(fs::read(file).unwrap(), b"abc");
    }

    #[test]
    fn startup_respects_manual_and_forgotten_models() {
        let mut options = Options {
            llm: Some("my.gguf".into()),
            ..Default::default()
        };
        options.disabled_models.insert("Cutout".into());
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("blocked");
        fs::write(&dir, b"not a directory").unwrap();
        options.whisper = Some(dir.join(MODELS[0].file));
        let mut downloads = Downloads::default();
        downloads.startup(&mut options, dir, std::sync::Arc::new(|| {}));
        assert!(options.whisper.is_none());
        assert!(
            downloads.active[1..MODELS.len()]
                .iter()
                .all(Option::is_none)
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while downloads.active[0].is_some() {
            assert!(std::time::Instant::now() < deadline);
            downloads.poll(&mut options);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(downloads.states[0], State::Failed(_)));
        assert_eq!(options.llm.as_deref(), Some(Path::new("my.gguf")));
    }

    #[test]
    fn completion_after_retry_preserves_concurrent_manual_selection() {
        let mut downloads = Downloads {
            dir: Some("models".into()),
            ..Default::default()
        };
        let mut options = Options::default();
        options.disabled_models.insert("Cutout".into());
        options.whisper = Some("custom.bin".into());
        for i in [0, 2] {
            let (tx, rx) = mpsc::channel();
            downloads.active[i] = Some(rx);
            tx.send(Event::Finished(Ok(()))).unwrap();
        }
        assert_eq!(downloads.poll(&mut options), (true, true));
        assert_eq!(options.whisper.as_deref(), Some(Path::new("custom.bin")));
        assert!(options.disabled_models.is_empty());
        assert_eq!(
            options.mask.unwrap(),
            Path::new("models").join("u2netp.onnx")
        );
        assert_eq!(options.sizes["Cutout"], MODELS[2].bytes);
    }

    #[test]
    fn runtime_is_activated_only_after_success_and_never_loaded_from_prefs() {
        let root = PathBuf::from("models");
        let mut downloads = Downloads {
            dir: Some(root.clone()),
            ..Default::default()
        };
        let mut options = Options::default();
        let i = MODELS.len() + runtime::LANGUAGE;
        for result in [Ok(()), Err(io::Error::other("offline"))] {
            let (tx, rx) = mpsc::channel();
            downloads.active[i] = Some(rx);
            tx.send(Event::Finished(result)).unwrap();
            assert_eq!(downloads.poll(&mut options), (true, false));
            let bin = runtime::binary(&options.runtimes, "llama-cli").unwrap();
            assert!(bin.starts_with(root.join(RUNTIMES[runtime::LANGUAGE].file)));
        }
        assert!(matches!(downloads.states[i], State::Failed(_)));
        assert!(runtime::binary(&options.runtimes, "python3").is_none());
        let mut saved = serde_json::to_value(options).unwrap();
        assert!(saved.get("runtimes").is_none());
        saved["runtimes"] = serde_json::json!(["/tmp/example", "/tmp/example"]);
        let loaded: Options = serde_json::from_value(saved).unwrap();
        assert_eq!(loaded.runtimes, [None, None]);
    }

    #[test]
    #[ignore = "downloads 644 MB from the upstream hosts"]
    fn upstream_weights() {
        let dir = tempfile::tempdir().unwrap();
        for model in MODELS.into_iter().rev() {
            model
                .prepare(dir.path(), false, &AtomicBool::default(), |s| {
                    eprintln!("{} {s}", model.name)
                })
                .unwrap();
            assert_eq!(
                crate::chat_jobs::model_size(&dir.path().join(model.file), model.name).unwrap(),
                model.bytes
            );
        }
    }
}
