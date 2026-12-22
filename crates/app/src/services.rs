//! The only direct provider transport. No provider key passes through a chat
//! request, CLI argument, child environment or preferences.
pub mod eleven;
mod preview;
use crate::{chat_local::Options, studio::Studio};
use rune::{FileDialogOptions, TextEdit, Tx};
use std::{sync::mpsc, time::Duration};

#[cfg(target_os = "macos")]
mod vault {
    use super::NO_KEY;
    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };
    const SERVICE: &str = "io.github.tuna-etech.emotion-studio";
    const ACCOUNT: &str = "ElevenLabs";
    pub fn put(key: &str) -> Result<(), String> {
        set_generic_password(SERVICE, ACCOUNT, key.as_bytes())
            .map_err(|_| "Keychain refused the update.".into())
    }
    pub fn get() -> Result<String, String> {
        get_generic_password(SERVICE, ACCOUNT)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or_else(|| NO_KEY.into())
    }
    pub fn remove() -> Result<(), String> {
        delete_generic_password(SERVICE, ACCOUNT)
            .map_err(|_| "Key absent or removal denied.".into())
    }
}
#[cfg(not(target_os = "macos"))]
mod vault {
    fn unavailable() -> String {
        "No secure key store available on this platform.".into()
    }
    pub fn get() -> Result<String, String> {
        Err(unavailable())
    }
    pub fn put(_: &str) -> Result<(), String> {
        Err(unavailable())
    }
    pub fn remove() -> Result<(), String> {
        Err(unavailable())
    }
}
fn client() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .into()
}
const NO_KEY: &str = "No readable key. Check Settings and Keychain access.";
const REJECTED: &str = "Key rejected or missing permission.";
pub fn key_error(error: &str) -> bool {
    matches!(error, NO_KEY | REJECTED)
}

fn failure(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(401 | 403) => REJECTED.into(),
        ureq::Error::StatusCode(429) => "Usage or rate limit reached. No automatic retry.".into(),
        ureq::Error::StatusCode(code) => {
            format!("Provider returned HTTP {code}. Check your account before retrying.")
        }
        _ => "Request status unknown. Check provider history before repeating it.".into(),
    }
}
pub fn validate(opt: &Options) -> Result<(), String> {
    if !opt.eleven {
        return Err("Connect ElevenLabs in Settings first.".into());
    }
    if !eleven::valid_id(&opt.voice) {
        return Err("Select an ElevenLabs voice in Settings.".into());
    }
    if !eleven::valid_id(opt.voice_model())
        || (!opt.speech.models.is_empty() && opt.speech.model(opt.voice_model()).is_none())
    {
        return Err("Choose a text-to-speech model in Settings.".into());
    }
    Ok(())
}
pub fn voice(
    opt: &Options,
    words: &str,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(Vec<u8>, String), String> {
    with_permission(opt, cancel, vault::get, |key| synthesize(opt, words, &key))
}

fn with_permission(
    opt: &Options,
    cancel: &std::sync::atomic::AtomicBool,
    key: impl FnOnce() -> Result<String, String>,
    send: impl FnOnce(String) -> Result<(Vec<u8>, String), String>,
) -> Result<(Vec<u8>, String), String> {
    use std::sync::atomic::Ordering::Acquire;
    validate(opt)?;
    if cancel.load(Acquire) {
        return Err("Cancelled".into());
    }
    let key = key()?;
    if cancel.load(Acquire) {
        return Err("Cancelled".into());
    }
    let (bytes, id) = send(key)?;
    if cancel.load(Acquire) {
        return Err(format!(
            "Stopped after submission · request {id}. Check provider history."
        ));
    }
    Ok((bytes, id))
}
fn synthesize(opt: &Options, words: &str, key: &str) -> Result<(Vec<u8>, String), String> {
    let url = format!(
        "https://api.elevenlabs.io/v1/text-to-speech/{}?output_format=mp3_44100_128",
        opt.voice
    );
    let mut response = client()
        .post(url)
        .header("xi-api-key", key)
        .send_json(serde_json::json!({"text":words,"model_id":opt.voice_model()}))
        .map_err(failure)?;
    if !response.status().is_success() {
        return Err("Provider declined the request.".into());
    }
    let reference = response
        .headers()
        .get("request-id")
        .and_then(|s| s.to_str().ok())
        .unwrap_or("unavailable")
        .to_owned();
    let bytes = response
        .body_mut()
        .with_config()
        .limit(32_000_000)
        .read_to_vec()
        .map_err(|_| {
            format!("Could not read audio · request {reference}. Do not resubmit automatically.")
        })?;
    Ok((bytes, reference))
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ServiceAction {
    Connect,
    Refresh,
    Remove,
    Preview,
}
enum Reply {
    Loaded(eleven::Catalog),
    Removed,
    Audio(preview::Audio),
}
type Answer = Result<Reply, String>;

struct Pending {
    action: ServiceAction,
    receiver: mpsc::Receiver<Answer>,
}
#[derive(Default)]
pub struct Panel {
    pending: Option<Pending>,
    pub voices: Vec<eleven::Voice>,
    pub expanded: bool,
    pub manage_key: bool,
    pub manual: bool,
    pub sample: TextEdit,
    pub error: Option<String>,
    pub warning: Option<String>,
    pub message: Option<String>,
    pub audio: Option<preview::Audio>,
    pub preview_error: Option<String>,
    discard: bool,
}
impl Panel {
    pub fn new() -> Self {
        Self {
            sample: TextEdit::new("Hello, welcome to Emotion Studio.".to_owned()),
            ..Default::default()
        }
    }
    pub fn busy(&self) -> Option<ServiceAction> {
        self.pending.as_ref().map(|p| p.action)
    }
    pub fn stop_preview(&mut self) {
        self.discard = true;
        self.audio = None;
        self.preview_error = None;
    }
    pub fn toggle_playback(&mut self) {
        if let Some(audio) = self.audio.as_mut() {
            if audio.playing() {
                audio.stop()
            } else {
                self.preview_error = audio.play().err()
            }
        }
    }
}

fn connect(
    input: &str,
    load: impl FnOnce(&str) -> Result<eleven::Catalog, String>,
    save: impl FnOnce(&str) -> Result<(), String>,
) -> Answer {
    let key = input.trim();
    if key.is_empty() {
        return Err("Paste your API key first.".into());
    }
    let catalog = load(key)?;
    save(key)?;
    Ok(Reply::Loaded(catalog))
}
pub const MAX_SAMPLE: usize = 240;
pub fn can_preview(options: &Options, words: &str) -> bool {
    validate(options).is_ok() && (1..=MAX_SAMPLE).contains(&words.trim().chars().count())
}
fn perform(action: ServiceAction, key: &str, access: &Options, sample: &str) -> Answer {
    use ServiceAction::*;
    match action {
        Connect => connect(key, eleven::load, vault::put),
        Refresh => eleven::load(&vault::get()?).map(Reply::Loaded),
        Remove => vault::remove().map(|_| Reply::Removed),
        Preview => {
            if !can_preview(access, sample) {
                return Err("Check your model, voice and preview text.".into());
            }
            let (bytes, _) = voice(
                access,
                sample.trim(),
                &std::sync::atomic::AtomicBool::default(),
            )?;
            preview::Audio::new(&bytes).map(Reply::Audio).map_err(|_| {
                "Audio received but local storage failed. Check available disk space.".into()
            })
        }
    }
}
impl Studio {
    pub fn access_locked(&self) -> bool {
        self.chat.is_working()
            || self.chat.local.eleven.busy().is_some()
            || self.chat.local.job.is_some()
    }
    pub fn set_access(&mut self, change: impl FnOnce(&mut Options)) {
        if self.access_locked() {
            return;
        }
        change(&mut self.chat.choice.access);
        if !self.chat.choice.access.eleven {
            self.wipe_secret();
        }
        self.remember_choice()
    }
    pub fn choose_scratch(&mut self, tx: &mut Tx) {
        let opts = FileDialogOptions {
            title: "Choose a local folder for temporary files".into(),
            ..Default::default()
        };
        tx.open_folder(opts, |s: &mut Studio, answer, _| {
            s.settings.disk.error = answer.as_ref().err().map(|e| e.to_string());
            if let Ok(Some(path)) = answer {
                match tempfile::tempdir_in(&path) {
                    Ok(_) => s.set_access(|a| a.scratch = Some(path)),
                    Err(e) => s.settings.disk.error = Some(e.to_string()),
                }
            }
        });
    }
    pub fn choose_model_file(&mut self, which: &'static str, tx: &mut Tx) {
        let opts = FileDialogOptions {
            title: format!("Choose local {which} model"),
            ..Default::default()
        };
        tx.open_files(opts, move |s: &mut Studio, answer, _| {
            let Some(i) = crate::models::MODELS.iter().position(|m| m.name == which) else {
                return;
            };
            s.settings.model_errors[i] = answer.as_ref().err().map(|e| e.to_string());
            if let Ok(Some(files)) = answer
                && let Some(path) = files.into_iter().next()
            {
                let valid = match which {
                    "Whisper" => &["bin"][..],
                    "Language" => &["gguf"][..],
                    _ => &["onnx"][..],
                };
                if !path.is_file()
                    || path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_none_or(|e| !valid.contains(&e))
                {
                    s.settings.model_errors[i] = Some(format!("Choose a .{} file", valid[0]));
                    return;
                }
                let bytes = match crate::chat_jobs::model_size(&path, which) {
                    Ok(size) => size,
                    Err(e) => {
                        s.settings.model_errors[i] = Some(e);
                        return;
                    }
                };
                s.set_access(|o| {
                    o.disabled_models.remove(which);
                    o.sizes.insert(which.into(), bytes);
                    match which {
                        "Whisper" => o.whisper = Some(path),
                        "Language" => o.llm = Some(path),
                        _ => o.mask = Some(path),
                    }
                });
            }
        });
    }
    pub fn service_action(&mut self, action: ServiceAction) {
        use ServiceAction::*;
        if self.access_locked() {
            return;
        }
        let access = self.chat.choice.access.clone();
        let local = &mut self.chat.local;
        let panel = &mut local.eleven;
        let sample = panel.sample.text.trim().to_owned();
        if action == Preview
            && (!can_preview(&access, &sample) || !local.key.text.is_empty() || local.needs_key)
        {
            return;
        }
        let input = std::mem::replace(&mut local.key, TextEdit::default().secure());
        let (send, rx) = mpsc::channel();
        panel.pending = Some(Pending {
            action,
            receiver: rx,
        });
        panel.error = None;
        panel.stop_preview();
        panel.discard = false;
        let wake = self.chat.waker();
        std::thread::spawn(move || {
            let result = perform(action, &input.text, &access, &sample);
            let _ = send.send(result);
            if let Some(w) = wake {
                w()
            }
        });
    }

    pub fn poll_service(&mut self) -> bool {
        use ServiceAction::*;
        let local = &mut self.chat.local;
        let panel = &mut local.eleven;
        if let Some(success) = panel.audio.as_mut().and_then(preview::Audio::poll) {
            if !success {
                panel.preview_error =
                    Some("Playback failed. Check the audio output on this Mac.".into());
            }
            return true;
        }
        let Some(pending) = &panel.pending else {
            return false;
        };
        let action = pending.action;
        let answer = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err("Request interrupted. Check your account before retrying.".to_string()),
        };
        panel.pending = None;
        match answer {
            Ok(Reply::Loaded(catalog)) => {
                let access = &mut self.chat.choice.access;
                access.apply_catalog(&catalog, action == Connect);
                local.voice = TextEdit::new(access.voice.clone());
                local.needs_key = false;
                if local.notice.as_deref().is_some_and(key_error) {
                    local.notice = None
                }
                panel.message = Some(format!(
                    "Connected · {} models · {} voices",
                    catalog.models.len(),
                    catalog.voices.len()
                ));
                panel.voices = catalog.voices;
                panel.warning = catalog.warning;
                panel.manual = panel.voices.is_empty();
                panel.expanded = false;
                panel.manage_key = false;
                self.remember_choice();
            }
            Ok(Reply::Removed) => {
                *panel = Panel::new();
                panel.message = Some("API key removed. Connect again to use ElevenLabs.".into());
                local.needs_key = true;
                self.chat.choice.access.eleven = false;
                self.remember_choice();
            }
            Ok(Reply::Audio(audio)) => {
                if !panel.discard {
                    panel.audio = Some(audio);
                    panel.toggle_playback()
                }
            }
            Err(error) => {
                if action != Connect && key_error(&error) {
                    local.needs_key = true;
                    panel.message = None;
                }
                if action == Preview {
                    panel.preview_error = Some(error)
                } else {
                    panel.error = Some(if action == Connect {
                        format!("{error} Saved key unchanged.")
                    } else {
                        error
                    })
                }
            }
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        sync::atomic::{AtomicBool, Ordering},
    };

    #[test]
    fn failed_connection_never_replaces_a_working_key() {
        let writes = Cell::new(0);
        let store = |_: &str| {
            writes.set(writes.get() + 1);
            Ok(())
        };
        assert!(connect(" ", |_| panic!(), store).is_err());
        assert!(connect("bad", |_| Err(REJECTED.into()), store).is_err());
        assert_eq!(writes.get(), 0);
        assert!(
            connect(
                " test ",
                |k| {
                    assert_eq!(k, "test");
                    Ok(eleven::Catalog {
                        models: vec![Default::default()],
                        voices: vec![],
                        warning: None,
                    })
                },
                store
            )
            .is_ok()
        );
        assert_eq!(writes.get(), 1);
    }

    #[test]
    fn offline_and_missing_secrets_never_reach_transport() {
        let mut opt = Options {
            voice: "test_voice".into(),
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let reads = Cell::new(0);
        let secret = || {
            reads.set(reads.get() + 1);
            Err("Removed key".into())
        };
        let forbidden = |_| -> Result<_, String> { panic!("unexpected provider request") };
        assert!(with_permission(&opt, &cancel, secret, forbidden).is_err());
        assert_eq!(reads.get(), 0);
        opt.eleven = true;
        assert!(with_permission(&opt, &cancel, secret, forbidden).is_err());
        assert_eq!(reads.get(), 1);
        opt.voice = "invalid?query".into();
        assert!(with_permission(&opt, &cancel, secret, forbidden).is_err());
        assert_eq!(reads.get(), 1);
    }
    #[test]
    fn simulated_timeout_rejection_limit_and_stop_do_not_retry() {
        let mut opt = Options {
            eleven: true,
            voice: "test_voice".into(),
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let attempts = Cell::new(0);
        let fake = || Ok("private sample".to_string());
        for code in [401, 403, 429, 504] {
            let error = with_permission(&opt, &cancel, fake, |_| {
                attempts.set(attempts.get() + 1);
                Err(failure(ureq::Error::StatusCode(code)))
            })
            .unwrap_err();
            assert!(!error.contains("private sample"));
        }
        let result = with_permission(&opt, &cancel, fake, |_| {
            attempts.set(attempts.get() + 1);
            cancel.store(true, Ordering::Release);
            Ok((vec![1], "id-test".into()))
        });
        assert!(result.unwrap_err().contains("id-test"));
        opt.eleven = false;
        cancel.store(false, Ordering::Release);
        assert!(with_permission(&opt, &cancel, fake, |_| unreachable!()).is_err());
        assert_eq!(attempts.get(), 5);
        assert!(
            !serde_json::to_string(&opt)
                .unwrap()
                .contains("private sample")
        );
    }
}
