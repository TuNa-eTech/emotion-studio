//! Desktop integration. The project and the agent never own the queue or credentials.
pub mod bridge;
pub(crate) mod delivery;
pub(crate) mod inputs;
pub(crate) mod jobs;
pub(crate) mod managed;
mod media;
pub mod providers;
mod speech;
use crate::{
    services::vault::{self, PRIMARY},
    studio::Studio,
};
use emotion_ai_core::*;
use emotion_ai_runtime::{Data, Job, Queue, ResultInfo, State};
pub use media::{Placement, place};
use rune::TextEdit;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};
use zeroize::Zeroizing;

pub struct Ai {
    pub managed: managed::Managed,
    queue: Answer<Queue>,
    _sandbox: Option<tempfile::TempDir>,
    pub bridge: Option<bridge::Bridge>,
    pub provider: String,
    pub label: TextEdit,
    pub secret: TextEdit,
    pub alias: TextEdit,
    pub account: String,
    pub task: Task,
    pub model: String,
    pub voice: String,
    pub limit: TextEdit,
    pub project_limit: TextEdit,
    pub confirm_delete: bool,
    pub message: String,
    pub focus_plan: Option<u64>,
    // Only new Chat generations in this project can insert clips automatically.
    pub(crate) auto_place: std::collections::BTreeSet<u64>,
    pub loading: bool,
    pub tab: usize,
    pub usage_days: u32,
    pub usage_project: bool,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
}
enum Event {
    Connected(Answer<Account>),
    Completed(u64, Answer<ResultInfo>),
    NotSent(u64, String),
}
impl Ai {
    pub fn new() -> Self {
        let sandbox = rune::is_headless()
            .then(|| tempfile::tempdir().ok())
            .flatten();
        let root = if rune::is_headless() {
            sandbox.as_ref().map(|s| s.path().to_owned())
        } else {
            vault::app_dir().ok()
        };
        let queue = root
            .ok_or("Cannot locate app storage.".into())
            .and_then(|p| Queue::open(p.join("ai")));
        let (tx, rx) = mpsc::channel();
        let message = queue.as_ref().err().cloned().unwrap_or_default();
        let project_limit = TextEdit::new(
            queue
                .as_ref()
                .map_or(0, |q| q.data().config.project_limit)
                .to_string(),
        );
        Self {
            managed: Default::default(),
            queue,
            _sandbox: sandbox,
            bridge: None,
            provider: "gemini".into(),
            label: Default::default(),
            secret: TextEdit::default().secure(),
            alias: Default::default(),
            account: String::new(),
            task: Task::Speech,
            model: String::new(),
            voice: String::new(),
            limit: Default::default(),
            project_limit,
            confirm_delete: false,
            message,
            focus_plan: None,
            auto_place: Default::default(),
            loading: false,
            tab: 0,
            usage_days: 0,
            usage_project: false,
            tx,
            rx,
        }
    }
    /// Whether jobs of a project wait to be sent.
    pub fn has_queued(&self, project: &str) -> bool {
        self.data().is_some_and(|d| {
            d.jobs
                .iter()
                .any(|j| j.state == State::Queued && j.project == project)
        })
    }
    /// Sends nothing more for a project that is gone.
    pub fn hold(&mut self, project: &str) {
        if self.has_queued(project) {
            let _ = self.change(|d| {
                for job in &mut d.jobs {
                    if job.state == State::Queued && job.project == project {
                        job.state = State::Review;
                    }
                }
                Ok(())
            });
        }
    }
    pub fn data(&self) -> Option<&Data> {
        self.queue.as_ref().ok().map(Queue::data)
    }
    fn queue(&mut self) -> Answer<&mut Queue> {
        self.queue.as_mut().map_err(|e| e.clone())
    }
    pub fn change<T>(&mut self, f: impl FnOnce(&mut Data) -> Answer<T>) -> Answer<T> {
        self.queue()?.change(f)
    }
    pub fn config(&mut self, f: impl FnOnce(&mut Config) -> Answer<()>) {
        self.message = match self.change(|d| f(&mut d.config)) {
            Ok(()) => "Saved on this device.".into(),
            Err(e) => e,
        }
    }
    pub fn select(&mut self, id: String) {
        self.account = id;
        self.confirm_delete = false;
        self.model.clear();
        self.voice.clear();
        let account = self.data().and_then(|d| d.config.account(&self.account));
        self.limit = TextEdit::new(account.map_or(0, |a| a.request_limit).to_string());
    }
    pub fn account(&self) -> Option<&Account> {
        self.data()?.config.account(&self.account)
    }
    pub fn sync_primary(
        &mut self,
        options: &crate::chat_local::Options,
        panel: &crate::services::Panel,
    ) {
        if rune::is_headless() || self.data().is_none() {
            return;
        }
        if !panel.stored {
            if self
                .data()
                .is_some_and(|d| d.config.account(PRIMARY).is_some())
            {
                self.config(|c| {
                    c.accounts.retain(|a| a.id != PRIMARY);
                    Ok(())
                });
            }
            self.provider = "gemini".into();
            if self.account == PRIMARY {
                self.select(String::new());
            }
            return;
        }
        let Ok(revision) = vault::revision(PRIMARY) else {
            return;
        };
        let mut catalog = providers::eleven::catalog(&options.speech.models, &panel.voices);
        catalog
            .offers
            .sort_by_key(|o| o.model != options.voice_model());
        let old = self.data().and_then(|d| d.config.account(PRIMARY));
        if panel.voices.is_empty()
            && let Some(a) = old.filter(|a| a.revision == revision)
        {
            catalog.voices.clone_from(&a.catalog.voices)
        }
        if !options.voice.is_empty() {
            catalog
                .voices
                .insert(options.voice.clone(), options.voice_name().into());
        }
        let a = Account {
            id: PRIMARY.into(),
            provider: "elevenlabs".into(),
            label: "ElevenLabs · Voice settings".into(),
            revision,
            catalog,
            enabled: options.eleven,
            disabled: old.map(|a| a.disabled.clone()).unwrap_or_default(),
            request_limit: old.map_or(0, |a| a.request_limit),
        };
        if old == Some(&a) {
            return;
        }
        if let Err(e) = self.change(|d| {
            d.config.accounts.retain(|a| a.id != PRIMARY);
            d.config.accounts.insert(0, a);
            Ok(())
        }) {
            self.message = e
        }
    }
    pub fn connect(&mut self, refresh: bool) {
        if self.loading || self.data().is_none() {
            return;
        }
        let old = refresh.then(|| self.account().cloned()).flatten();
        if refresh && old.is_none() {
            return;
        }
        let provider = old
            .as_ref()
            .map_or_else(|| self.provider.clone(), |a| a.provider.clone());
        let label = self.label.text.trim().to_owned();
        let mut secret = std::mem::replace(&mut self.secret, TextEdit::default().secure());
        let key = Zeroizing::new(std::mem::take(&mut secret.text));
        if !refresh
            && (label.is_empty()
                || label.len() > 80
                || key.trim().is_empty()
                || !key.trim().bytes().all(|b| b.is_ascii_graphic()))
        {
            self.message = "Enter an account name and a valid key.".into();
            return;
        }
        if rune::is_headless() {
            self.message = "Live connections are disabled in headless mode.".into();
            return;
        }
        let tx = self.tx.clone();
        self.loading = true;
        self.message = "Loading models…".into();
        std::thread::spawn(move || {
            let run = || -> Answer<Account> {
                let adapter = providers::find(&provider)?;
                if let Some(mut a) = old {
                    let key = vault::read_account(&a.id)?;
                    a.catalog = adapter.discover(&key)?;
                    return Ok(a);
                }
                let catalog = adapter.discover(key.trim())?;
                let mut bytes = [0u8; 16];
                aws_lc_rs::rand::fill(&mut bytes).map_err(|_| "Cannot generate account ID")?;
                let id = digest(&bytes)[..32].to_owned();
                vault::save_account(&id, key.trim())?;
                let revision = vault::revision(&id)?;
                Ok(Account {
                    provider,
                    id,
                    label,
                    catalog,
                    enabled: true,
                    disabled: Default::default(),
                    revision,
                    request_limit: 0,
                })
            };
            let _ = tx.send(Event::Connected(run()));
        });
    }
    pub fn forget(&mut self) {
        let id = self.account.clone();
        if id == PRIMARY || self.loading || !self.confirm_delete {
            return;
        }
        let result = self
            .change(|d| {
                if d.jobs.iter().any(|j| j.connection() == id && j.active()) {
                    return Err("Wait for active jobs.".into());
                }
                d.config.accounts.retain(|a| a.id != id);
                d.config.characters.retain(|_, b| b.connection != id);
                d.config.defaults.retain(|_, t| t.connection != id);
                for map in d.config.projects.values_mut() {
                    map.retain(|_, t| t.connection != id)
                }
                Ok(())
            })
            .and_then(|_| vault::delete_account(&id));
        self.message = result.err().unwrap_or("Account removed.".into());
        self.select(String::new())
    }
    fn receive(&mut self, e: Event) -> Answer<()> {
        match e {
            Event::Connected(result) => {
                self.loading = false;
                let a = result?;
                let id = a.id.clone();
                let exists = self.data().is_some_and(|d| d.config.account(&id).is_some());
                if let Err(e) = self.change(|d| {
                    if let Some(existing) = d.config.accounts.iter_mut().find(|old| old.id == id) {
                        if a.revision != existing.revision {
                            return Err("Account changed during refresh.".into());
                        }
                        // Keep access changes made while discovery was in flight.
                        existing.catalog = a.catalog;
                    } else {
                        d.config.accounts.push(a);
                    }
                    Ok(())
                }) {
                    if !exists {
                        let _ = vault::delete_account(&id);
                    }
                    return Err(e);
                }
                self.select(id);
                self.label = Default::default();
                self.message =
                    "Models loaded. Generation may require additional permissions.".into();
            }
            Event::NotSent(id, reason) => self.change(|d| d.failed_before_send(id, reason))?,
            Event::Completed(id, result) => self.change(|d| d.complete(id, result))?,
        }
        Ok(())
    }
}

impl Studio {
    pub fn ai_project(&self) -> Answer<String> {
        self.projects
            .trust_key
            .clone()
            .ok_or("Cannot identify the project folder.".into())
    }
    /// Only a recording the person attached or selected in this turn may leave the project.
    fn selected_recording(&self, id: &str) -> bool {
        use crate::{chat::Item, request::Attachment};
        let Some(w) = &self.chat.working else {
            return false;
        };
        let Some(Item::You(message)) = self.chat.chats.now().items.get(w.asked) else {
            return false;
        };
        let source = |clip: &str| w.before.clip(clip).and_then(|c| c.content.asset()) == Some(id);
        message.0.iter().any(|r| {
            r.picks.iter().any(|p| source(&p.clip))
                || r.attachments.iter().any(|pin| match pin {
                    Attachment::Asset { id: pinned, .. } => pinned == id,
                    Attachment::Timeline(t) => t.ids().any(source),
                    _ => false,
                })
        })
    }

    fn submit_ai(&mut self, requests: Vec<Request>, generate: bool) -> Answer<u64> {
        self.sync_speech();
        let project = self.ai_project()?;
        if requests.len() > 32 {
            return Err("Limit plans to 32 steps.".into());
        }
        let mut steps = vec![];
        for mut r in requests {
            self.ai
                .data()
                .ok_or("AI storage unavailable")?
                .config
                .select_voice(&project, &mut r, (PRIMARY, &self.chat.choice.access.voice))?;
            if generate && !r.capability.generates_audio() {
                return Err("Use studio ai propose for uploads.".into());
            }
            r.validate()?;
            let source = if r.capability.input_audio() {
                if !self.selected_recording(&r.input.asset) {
                    return Err("Use an audio asset selected or attached to this message, or use local transcription.".into());
                }
                let a = media::source(self.history.project(), &self.media.files, &r.input.asset)?;
                format!("{} · {}", a.1, r.input.asset)
            } else {
                String::new()
            };
            steps.push((r, source))
        }
        let id = self.ai.change(|d| {
            let plan = if generate {
                d.generate(&project, steps)?
            } else {
                d.process_recordings(&project, steps)?
            };
            for j in d.jobs.iter().filter(|j| j.plan == plan) {
                if j.connection() == EMOTION {
                    self.account
                        .wallet
                        .catalog
                        .validate(&speech::intent(&j.request)?, false)?;
                } else {
                    providers::find(&j.request.target.provider)?.validate(&j.request)?;
                }
            }
            Ok(plan)
        })?;
        self.ai.focus_plan = Some(id);
        if generate {
            self.ai.auto_place.insert(id);
        }
        Ok(id)
    }
    pub fn poll_ai(&mut self, tx: &mut rune::Tx) -> bool {
        let mut news = self.poll_bridge();
        if self.ai.bridge.is_some() {
            tx.wake_after(std::time::Duration::from_millis(100));
        }
        while let Ok(e) = self.ai.rx.try_recv() {
            if let Err(e) = self.ai.receive(e) {
                self.ai.message = e
            }
            news = true;
        }
        if self.ai.loading
            || self
                .ai
                .data()
                .is_some_and(|d| d.jobs.iter().any(|j| j.state == State::Running))
        {
            tx.wake_after(std::time::Duration::from_millis(150))
        }
        if self.drive_ai() {
            tx.wake_after(std::time::Duration::from_millis(100));
            news = true;
        }
        news
    }

    /// Sends the next jobs of this project and puts finished sounds on its timeline. Returns
    /// whether it did anything.
    pub(crate) fn drive_ai(&mut self) -> bool {
        let mut news = false;
        if rune::is_headless() {
            return news;
        }
        self.sync_speech();
        let Some(project) = self.projects.trust_key.clone() else {
            return news;
        };
        while let Ok(queue) = self.ai.queue.as_mut() {
            let job = match queue.claim_available(&project, self.ai.managed.submission_busy()) {
                Ok(Some(job)) => job,
                Ok(None) => break,
                Err(e) => {
                    self.ai.message = e;
                    break;
                }
            };
            news = true;
            if job.state != State::Running {
                continue;
            }
            if job.connection() == EMOTION {
                if let Err(reason) = self.start_speech(&job)
                    && let Err(e) = self.ai.receive(Event::NotSent(job.id, reason))
                {
                    self.ai.message = e;
                }
                continue;
            }
            let root = queue.root().to_owned();
            let project = self.history.project().clone();
            let files = self.media.files.clone();
            let sender = self.ai.tx.clone();
            std::thread::spawn(move || {
                let event = media::execute(&job, &project, &files, &root)
                    .unwrap_or_else(|error| Event::NotSent(job.id, error));
                let _ = sender.send(event);
            });
        }
        // The agent watcher owns project.json during a turn. Let it finish
        // before importing assets, then place one complete batch per undo step.
        if !self.ai.auto_place.is_empty()
            && !self.chat.is_working()
            && !self.media.importer.is_importing(&self.projects.open)
            && self.chat.local.job.is_none()
            && let Some((plan, ready)) = self.ai.next_placement(&project)
        {
            self.ai.auto_place.remove(&plan);
            if ready && self.projects.verify_trust_folder() {
                match self.use_ai(plan, true) {
                    Ok(()) => {
                        if self.ai.focus_plan == Some(plan) {
                            self.ai.focus_plan = None;
                        }
                    }
                    Err(e) => {
                        self.media.complain(e.clone());
                        self.ai.message = e;
                    }
                }
            } else {
                self.ai.focus_plan = Some(plan);
                self.chat.local.notice =
                    Some("Audio incomplete. Check the failed steps in Chat.".into());
            }
            news = true;
        }
        news
    }
}

impl Ai {
    pub fn placing(&self, plan: u64) -> bool {
        self.auto_place.contains(&plan)
    }

    fn next_placement(&self, project: &str) -> Option<(u64, bool)> {
        let data = self.data()?;
        self.auto_place.iter().find_map(|&plan| {
            data.generation_ready(project, plan)
                .map(|ready| (plan, ready))
        })
    }
}
