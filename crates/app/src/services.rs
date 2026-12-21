//! The only direct provider transport. No provider key passes through a chat
//! request, CLI argument, child environment or preferences.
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
        return Err("Enable ElevenLabs in Settings first.".into());
    }
    if !(4..=80).contains(&opt.voice.len())
        || !opt
            .voice
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err("Set a valid voice ID in Settings.".into());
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
#[derive(Clone, Copy)]
pub enum ServiceAction {
    Save,
    Remove,
    Test,
}
pub struct CredentialResult {
    message: String,
    needs_key: Option<bool>,
}

fn credential(
    action: ServiceAction,
    input: &str,
    save: impl FnOnce(&str) -> Result<(), String>,
    remove: impl FnOnce() -> Result<(), String>,
    read: impl FnOnce() -> Result<String, String>,
    test: impl FnOnce(String) -> Result<(), String>,
) -> CredentialResult {
    let result = match action {
        ServiceAction::Save if input.trim().is_empty() => Err("Enter a key first.".to_owned()),
        ServiceAction::Save => {
            save(input.trim()).map(|_| "Key saved in Keychain. No request sent.")
        }
        ServiceAction::Remove => remove().map(|_| "Key removed."),
        ServiceAction::Test => read().and_then(test).map(|_| "Connected."),
    };
    let needs_key = match &result {
        Ok(_) => Some(matches!(action, ServiceAction::Remove)),
        Err(e) if key_error(e) => Some(true),
        _ => None,
    };
    CredentialResult {
        message: result.map(String::from).unwrap_or_else(|e| e),
        needs_key,
    }
}
impl Studio {
    pub fn access_locked(&self) -> bool {
        self.chat.is_working()
            || self.chat.local.credentials.is_some()
            || self.chat.local.job.is_some()
    }
    pub fn set_access(&mut self, change: impl FnOnce(&mut Options)) {
        if self.access_locked() {
            self.chat.local.service_status = "Finish the active request first.".into();
            return;
        }
        let a = &mut self.chat.choice.access;
        change(a);
        if !a.eleven {
            self.chat.local.key = TextEdit::default().secure();
        }
        if !a.eleven
            && self
                .chat
                .local
                .review
                .as_ref()
                .is_some_and(|r| r.plan.jobs.contains(&crate::local_tools::Op::Eleven))
        {
            self.stop_local();
        }
        self.chat.local.service_status.clear();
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
        let access = &self.chat.choice.access;
        if self.chat.local.credentials.is_some()
            || !matches!(action, ServiceAction::Remove) && !access.eleven
        {
            return;
        }
        let input = std::mem::replace(&mut self.chat.local.key, TextEdit::default().secure());
        let (send, rx) = mpsc::channel();
        self.chat.local.credentials = Some(rx);
        self.chat.local.service_status = "Working…".into();
        let wake = self.chat.waker();
        std::thread::spawn(move || {
            let result = credential(
                action,
                &input.text,
                vault::put,
                vault::remove,
                vault::get,
                |k| {
                    client()
                        .get("https://api.elevenlabs.io/v1/user")
                        .header("xi-api-key", k.as_str())
                        .call()
                        .map_err(failure)
                        .and_then(|r| {
                            if r.status().is_success() {
                                Ok(())
                            } else {
                                Err("Could not verify access.".into())
                            }
                        })
                },
            );
            let _ = send.send(result);
            if let Some(w) = wake {
                w()
            }
        });
    }
    pub fn poll_service(&mut self) -> bool {
        let l = &mut self.chat.local;
        if let Some(rx) = &l.credentials {
            let msg = match rx.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(_) => CredentialResult {
                    message: "Keychain operation interrupted.".to_string(),
                    needs_key: None,
                },
            };
            if let Some(missing) = msg.needs_key {
                l.needs_key = missing;
                if !missing && l.notice.as_deref().is_some_and(key_error) {
                    l.notice = None;
                }
            }
            l.service_status = msg.message;
            l.credentials = None;
            return true;
        }
        false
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
    fn managing_keys_only_tests_the_account_on_request() {
        use ServiceAction::*;
        let fake = std::cell::RefCell::new(None::<String>);
        let calls = Cell::new(0);
        let run = |action, input: &str| {
            credential(
                action,
                input,
                |v| {
                    fake.replace(Some(v.into()));
                    Ok(())
                },
                || {
                    fake.replace(None);
                    Ok(())
                },
                || fake.borrow().clone().ok_or(NO_KEY.to_owned()),
                |v| {
                    calls.set(calls.get() + 1);
                    if v == "valid" {
                        Ok(())
                    } else {
                        Err(REJECTED.into())
                    }
                },
            )
        };
        assert_eq!(run(Test, "").needs_key, Some(true));
        assert_eq!(run(Save, "example").needs_key, Some(false));
        assert_eq!(calls.get(), 0);
        assert_eq!(run(Test, "").needs_key, Some(true));
        assert!(!run(Save, "valid").message.contains("valid"));
        assert_eq!(run(Test, "").needs_key, Some(false));
        assert_eq!(run(Remove, "").needs_key, Some(true));
        assert!(fake.borrow().is_none());
        assert_eq!(calls.get(), 2);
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
