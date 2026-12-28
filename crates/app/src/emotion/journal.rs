//! One owner lock per request, separate from the atomically replaced record.
use super::*;
use crate::{
    account::wallet,
    chat::{Chats, Item, Note},
    studio::Studio,
};
use emotion_agent::Agent;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    path::Path,
    time::Instant,
};

#[derive(Serialize, Deserialize)]
pub(crate) struct Record {
    version: u32,
    scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transcript: Option<String>,
    chat: usize,
    asked: usize,
    session: String,
    open: Open,
    turn: Option<String>,
    calls: Vec<String>,
    saved: String,
}
pub(super) struct Journal {
    dir: PathBuf,
    record: Record,
    owner: Option<Arc<File>>,
}
fn scope(api: &Session) -> String {
    emotion_ai_core::digest(api.scope.as_bytes())
}
fn lock(path: &Path) -> Option<Arc<File>> {
    let path = path.with_extension("owner");
    if path.is_symlink() {
        return None;
    }
    let f = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .ok()?;
    f.try_lock().ok()?;
    Some(Arc::new(f))
}
fn directory(root: &Path) -> Option<PathBuf> {
    let mut dir = root.to_owned();
    for name in [".cache", "emotion"] {
        dir.push(name);
        if !dir.exists() {
            fs::create_dir(&dir).ok()?;
        }
        if !dir.symlink_metadata().ok()?.is_dir() {
            return None;
        }
    }
    Some(dir)
}
impl Journal {
    pub(super) fn new(root: &Path, client: &Client, chat: usize, asked: usize) -> Self {
        Self {
            dir: root.into(),
            owner: None,
            record: Record {
                version: 1,
                transcript: None,
                scope: scope(&client.api),
                chat,
                asked,
                session: String::new(),
                open: client.open.clone(),
                turn: None,
                calls: vec![],
                saved: String::new(),
            },
        }
    }
    pub(super) fn transcript(&mut self, id: &str) {
        self.record.transcript = Some(id.to_owned());
    }
    fn path(&self) -> PathBuf {
        self.dir
            .join(format!("{}.turn", self.record.open.request_key))
    }
    pub(super) fn start(&mut self, id: &str) -> Result<(), String> {
        let error = "Couldn't save the message record. Check disk space and permissions.";
        let r = &self.record;
        if r.open.feature == Feature::Chat
            && Chats::load(&self.dir)
                .slot(r.chat)
                .and_then(|c| c.keys.get(&r.asked.to_string()))
                != Some(&r.open.request_key)
        {
            return Err(error.into());
        }
        self.dir = directory(&self.dir).ok_or(error)?;
        self.owner = Some(lock(&self.path()).ok_or(error)?);
        self.record.session = id.into();
        self.save().map_err(|_| error.into())
    }
    fn save(&self) -> Result<(), Trouble> {
        wallet::atomic(&self.path(), &self.record).map_err(|_| Trouble::Record)
    }
    pub(super) fn opened(&mut self, id: &str) -> Result<(), Trouble> {
        self.record.turn = Some(id.into());
        self.save()
    }
    pub(super) fn call(&mut self, key: &str) -> Result<(), Trouble> {
        if !self.record.calls.iter().any(|s| s == key) {
            self.record.calls.push(key.into());
        }
        self.save()
    }
    pub(super) fn saved(&mut self, doc: &Project) {
        if let Ok(bytes) = serde_json::to_vec(&(doc, &doc.scenes)) {
            self.record.saved = emotion_ai_core::digest(&bytes);
            if self.save().is_err() {
                tracing::warn!("Could not update the saved project revision")
            }
        }
    }
    pub(super) fn owner(&self) -> Option<Arc<File>> {
        self.owner.clone()
    }
    pub(super) fn remove(&self) {
        let path = self.path();
        if fs::remove_file(&path).is_ok() {
            let _ = fs::remove_file(path.with_extension("owner"));
        }
    }
}
fn scan(root: &Path, account: &str) -> Vec<Journal> {
    if !root.join(".cache/emotion").is_dir() {
        return vec![];
    }
    let Some(dir) = directory(root) else {
        return vec![];
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        return vec![];
    };
    entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension()? != "turn" || !e.file_type().ok()?.is_file() {
                return None;
            }
            let bytes = fs::read(&path).ok()?;
            let value = serde_json::from_slice::<serde_json::Value>(&bytes).ok();
            if value
                .as_ref()
                .and_then(|v| v["version"].as_u64())
                .is_some_and(|v| v != 1)
            {
                return None;
            }
            if value
                .as_ref()
                .and_then(|v| v["scope"].as_str())
                .is_some_and(|s| s != account)
            {
                return None;
            }
            let owner = lock(&path)?;
            // A writer may have completed the turn between the read and the lock.
            if fs::read(&path).ok()? != bytes {
                return None;
            }
            let record = serde_json::from_slice::<Record>(&bytes).ok().filter(|r| {
                r.version == 1
                    && path.file_stem().and_then(|s| s.to_str()) == Some(&r.open.request_key)
                    && uuid::Uuid::parse_str(&r.open.request_key).is_ok()
                    && uuid::Uuid::parse_str(&r.session).is_ok()
                    && r.calls.iter().all(|key| uuid::Uuid::parse_str(key).is_ok())
                    && r.turn.as_ref().is_none_or(|s| {
                        !s.is_empty()
                            && s.len() <= 128
                            && s.bytes()
                                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                    })
            });
            let Some(record) = record else {
                let _ = fs::rename(
                    &path,
                    path.with_extension(format!("damaged-{}", emotion_harness::key())),
                );
                return None;
            };
            (record.scope == account).then(|| Journal {
                dir: dir.clone(),
                record,
                owner: Some(owner),
            })
        })
        .collect()
}
#[derive(Default)]
pub(super) struct Recovery {
    pub(super) last: Option<(PathBuf, String, Instant)>,
    pub(super) pending: bool,
    attempts: usize,
    replies: Option<mpsc::Receiver<(Journal, Option<Turn>)>>,
}
fn backoff(attempts: usize) -> Duration {
    Duration::from_secs([10, 30, 60, 300][attempts.saturating_sub(1).min(3)])
}
pub(super) fn definite(code: Code) -> bool {
    matches!(
        code,
        Code::PlanRequired
            | Code::TrialDisabled
            | Code::TrialQuotaExhausted
            | Code::InsufficientCredit
            | Code::UnsupportedOptions
            | Code::NotFound
            | Code::BadRequest
            | Code::ServicePaused
            | Code::RequestKeyConflict
    )
}
impl Studio {
    pub(super) fn recover_messages(&mut self, api: &Arc<Session>) -> bool {
        if self.chat.is_working() {
            return false;
        }
        let project = !self.projects.open.is_empty();
        let root = self.projects.library().folder(&self.projects.open);
        let account = scope(api);
        let mut changed = false;
        let mut recovered = Vec::new();
        let state = &mut self.chat.emotion.recovery;
        if let Some(rx) = &state.replies {
            loop {
                match rx.try_recv() {
                    Ok((j, Some(bill)))
                        if j.record.scope == account && j.record.open.feature != Feature::Chat =>
                    {
                        recovered.push((j, bill));
                        changed = true;
                    }
                    Ok((j, bill))
                        if j.record.scope == account && j.dir == root.join(".cache/emotion") =>
                    {
                        if let Some(turn) = bill
                            && !self.chat.chats.confirmed(&j.record)
                        {
                            if self.chat.chats.recover(&j.record, Some(&turn)) {
                                state.last = None;
                            } else {
                                j.remove();
                            }
                            changed = true;
                        }
                    }
                    Ok(_) => {}
                    Err(mpsc::TryRecvError::Disconnected) => {
                        state.replies = None;
                        break;
                    }
                    Err(_) => break,
                }
            }
        }
        if state.replies.is_none()
            && state.last.as_ref().is_none_or(|(p, a, t)| {
                p != &root || a != &account || t.elapsed() >= backoff(state.attempts)
            })
        {
            if state
                .last
                .as_ref()
                .is_none_or(|(p, a, _)| p != &root || a != &account)
            {
                state.attempts = 0;
            }
            state.last = Some((root.clone(), account.clone(), Instant::now()));
            let mut entries = if project {
                scan(&root, &account)
            } else {
                Vec::new()
            };
            entries.retain(|j| j.record.open.feature == Feature::Chat);
            for (name, feature) in [
                (".creative-dna", Feature::Dna),
                (".brand-kits", Feature::Brand),
            ] {
                let store = self.projects.library().root().join(name);
                if !store.is_symlink() {
                    entries.extend(
                        scan(&store, &account)
                            .into_iter()
                            .filter(|j| j.record.open.feature == feature),
                    );
                }
            }
            state.pending = !entries.is_empty();
            if !entries.is_empty() {
                self.projects.saver.flush();
                let disk = project.then(|| Chats::load(&root));
                entries.retain(|j| {
                    if j.record.open.feature != Feature::Chat {
                        return true;
                    }
                    if disk.as_ref().is_some_and(|c| c.confirmed(&j.record)) {
                        j.remove();
                        return false;
                    }
                    changed |= self.chat.chats.recover(&j.record, None);
                    true
                });
                state.pending = !entries.is_empty();
                if state.pending {
                    state.attempts = (state.attempts + 1).min(4);
                } else {
                    state.attempts = 0;
                }
                let (tx, rx) = mpsc::channel();
                state.replies = Some(rx);
                let api = api.clone();
                let wake = self.chat.waker();
                std::thread::spawn(move || {
                    for mut j in entries {
                        let bill = (|| {
                            if j.record.turn.is_none() {
                                let t = match api.open_turn(&j.record.open) {
                                    Ok(t) => t,
                                    Err(Trouble::Refused(r)) if definite(r.code) => {
                                        j.remove();
                                        return None;
                                    }
                                    Err(_) => return None,
                                };
                                j.opened(&t.id).ok()?;
                            }
                            let id = j.record.turn.as_ref()?;
                            api.finish_turn(id, Outcome::Stopped).ok().filter(|v| {
                                v.id == *id
                                    && v.status == Status::Settled
                                    && v.charged_credits.is_some()
                            })
                        })();
                        let _ = tx.send((j, bill));
                        if let Some(wake) = &wake {
                            wake()
                        }
                    }
                });
            }
        }
        for (journal, bill) in recovered {
            self.settle_writing(&bill.id, Some(&bill));
            if journal
                .record
                .transcript
                .as_deref()
                .is_none_or(|id| self.save_recovered_cost(journal.record.open.feature, id, &bill))
            {
                journal.remove();
            }
        }
        if changed {
            if project {
                self.save_chats();
            }
            self.refresh_emotion();
        }
        changed
    }
}
impl Chats {
    fn confirmed(&self, r: &Record) -> bool {
        self.slot(r.chat)
            .filter(|c| c.keys.get(&r.asked.to_string()) == Some(&r.open.request_key))
            .and_then(|c| c.outcomes.iter().find(|o| o.items.start == r.asked))
            .and_then(|o| o.charge.as_ref())
            .is_some_and(|c| Some(&c.id) == r.turn.as_ref() && c.amount.is_some())
    }
    fn recover(&mut self, r: &Record, bill: Option<&Turn>) -> bool {
        let Some(chat) = self.slot_mut(r.chat) else {
            return false;
        };
        if chat.keys.get(&r.asked.to_string()) != Some(&r.open.request_key)
            || !matches!(chat.items.get(r.asked), Some(Item::You(_)))
        {
            return false;
        }
        let new = !chat.outcomes.iter().any(|o| o.items.start == r.asked);
        if new {
            chat.end_steps();
            chat.items.push(Item::Note(Note::Interrupted));
            chat.session_mut(Agent::Emotion).id = r.session.clone();
            chat.outcomes.push(crate::replies::Outcome {
                items: r.asked..chat.items.len(),
                seconds: 0,
                place: None,
                charge: None,
            });
        }
        let o = chat
            .outcomes
            .iter_mut()
            .find(|o| o.items.start == r.asked)
            .unwrap();
        let mark = o.charge.is_none() && !chat.interrupted.contains_key(&r.asked.to_string());
        if mark {
            chat.interrupted
                .insert(r.asked.to_string(), r.scope.clone());
        }
        if let Some(turn) = bill {
            o.charge = Some(Charge {
                id: turn.id.clone(),
                ceiling: turn.ceiling_credits,
                amount: turn.charged_credits,
                estimated: turn.estimated,
                confirming: false,
            });
        } else if o.charge.is_none()
            && let Some(id) = &r.turn
        {
            o.charge = Some(Charge {
                id: id.clone(),
                ceiling: 0,
                amount: None,
                estimated: false,
                confirming: false,
            });
        } else {
            return new || mark;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_respects_owner_account_and_format() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for feature in [Feature::Brand, Feature::Dna] {
            let mut journal = Journal {
                dir: root.into(),
                owner: None,
                record: Record {
                    version: 1,
                    transcript: None,
                    scope: "a".into(),
                    chat: 0,
                    asked: 0,
                    session: String::new(),
                    open: Open {
                        request_key: emotion_harness::key(),
                        model: "emotion-1".into(),
                        effort: None,
                        feature,
                    },
                    turn: None,
                    calls: vec![],
                    saved: String::new(),
                },
            };
            journal.start(&emotion_harness::key()).unwrap();
            let dir = journal.dir.clone();
            journal.dir = journal.path();
            assert!(matches!(journal.opened("unwritable"), Err(Trouble::Record)));
            assert!(matches!(
                journal.call(&emotion_harness::key()),
                Err(Trouble::Record)
            ));
            journal.dir = dir;
            journal.opened(&emotion_harness::key()).unwrap();
            journal.call(&emotion_harness::key()).unwrap();
            let path = journal.path();
            assert!(scan(root, "a").is_empty());
            drop(journal);
            assert!(scan(root, "b").is_empty());
            assert_eq!(scan(root, "a").len(), 1);
            let future = br#"{"version":42}"#;
            fs::write(&path, future).unwrap();
            assert!(scan(root, "a").is_empty());
            assert_eq!(fs::read(&path).unwrap(), future);
            fs::write(&path, b"{").unwrap();
            assert!(scan(root, "a").is_empty());
            assert!(!path.exists());
            assert!(
                fs::read_dir(path.parent().unwrap())
                    .unwrap()
                    .flatten()
                    .any(|e| e.file_name().to_string_lossy().contains(".damaged-"))
            );
        }
    }
}
#[test]
fn recovery_waits_and_reports_record_errors() {
    assert_eq!(
        [1, 2, 3, 4, 5].map(|i| backoff(i).as_secs()),
        [10, 30, 60, 300, 300]
    );
    assert!(definite(Code::PlanRequired));
    assert!(!definite(Code::ProviderBusy));
    assert!(!definite(Code::Unauthorized));
}
