//! Emotion speech uses the same plan, timing and budgets as personal audio.
//! Only the signed-in service driver may quote, submit or recover it.
use super::*;
use crate::account::wallet::Wallet;
use emotion_ai_core::visual::{Intent, Operation, VOICES};

fn account(wallet: &Wallet) -> Option<Account> {
    if !wallet.speech_enabled() {
        return None;
    }
    Some(Account {
        id: EMOTION.into(),
        provider: EMOTION.into(),
        label: "Emotion credits".into(),
        revision: wallet.session.as_ref()?.scope.clone(),
        enabled: true,
        request_limit: 0,
        disabled: Default::default(),
        catalog: Catalog {
            offers: vec![Offer::new(Task::Speech, "default", false, 1)],
            voices: VOICES
                .into_iter()
                .map(|id| (id.into(), id.into()))
                .collect(),
        },
    })
}

pub(super) fn intent(r: &Request) -> Answer<Intent> {
    if r.capability != Task::Speech || r.input.timing || r.target.provider != EMOTION {
        return Err("Unsupported Emotion speech request.".into());
    }
    Ok(Intent {
        capability: Operation::Speech,
        prompt: r.input.text.clone(),
        voice: Some(r.input.voice.clone()),
        quality: None,
        aspect_ratio: None,
        resolution: None,
        duration_ms: None,
        count: None,
        references: vec![],
    })
}

impl Studio {
    pub(crate) fn sync_speech(&mut self) {
        let wallet = &self.account.wallet;
        let Ok(queue) = &mut self.ai.queue else {
            return;
        };
        let old = queue.data().config.managed.as_ref().map(|a| &a.revision);
        let scope = wallet
            .session
            .as_ref()
            .filter(|_| wallet.speech_enabled())
            .map(|s| &s.scope);
        if old != scope {
            queue.set_managed(account(wallet));
        }
    }

    pub(crate) fn submit_voice(&mut self, words: String, frame: u32, eleven: bool) -> Answer<u64> {
        if !self.projects.verify_trust_folder() {
            return Err("Project folder changed.".into());
        }
        let fps = u64::from(self.history.project().fps);
        let at_ms = (u64::from(frame) * 1000 + fps / 2) / fps;
        let mut r = Request {
            capability: Task::Speech,
            input: Input {
                text: words,
                ..Default::default()
            },
            target: Target {
                provider: if eleven {
                    "elevenlabs".into()
                } else {
                    String::new()
                },
                ..Default::default()
            },
            at_ms: at_ms.try_into().map_err(|_| "Invalid voiceover time.")?,
            after: None,
            fresh: false,
        };
        for pin in &self.chat.attachments {
            if let crate::request::Attachment::Voice { connection, id, .. } = pin {
                r.target.connection.clone_from(connection);
                r.input.voice.clone_from(id);
            }
        }
        self.submit_ai(vec![r], true)
    }
}

// Cache the verified file for the same duration, reuse and placement path as personal audio.
pub(super) fn cache(
    job: &Job,
    root: &Path,
    path: &Path,
    id: &str,
    key: &str,
) -> Answer<ResultInfo> {
    use crate::account::cloud::MAX_RESULT;
    use std::io::Read;
    let mut bytes = Vec::new();
    let size = crate::file_access::open_file(path)
        .and_then(|file| file.take(MAX_RESULT + 1).read_to_end(&mut bytes))
        .map_err(|_| "Cannot read generated speech.")?;
    if size as u64 > MAX_RESULT || id.len() != 16 || !digest(&bytes).starts_with(id) {
        return Err("Generated speech changed before import.".into());
    }
    media::store(
        root,
        job,
        Output {
            request_id: key.into(),
            file: Some(("wav", bytes)),
            ..Default::default()
        },
    )
}
