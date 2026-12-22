//! Desktop integration. The project and the agent never own the queue or credentials.
pub mod bridge;
mod media;
pub mod providers;
use crate::{
    services::vault::{self, PRIMARY},
    studio::Studio,
};
use emotion_ai_core::*;
use emotion_ai_runtime::{Data, Job, Queue, ResultInfo, State};
pub use media::{Placement, place};
use rune::TextEdit;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
};
use zeroize::Zeroizing;

pub struct Ai {
    queue: Answer<Queue>,
    _sandbox: Option<tempfile::TempDir>,
    pub bridge: Option<bridge::Bridge>,
    pub provider: String,
    pub label: TextEdit,
    pub secret: TextEdit,
    pub text: TextEdit,
    pub alias: TextEdit,
    pub account: String,
    pub task: Task,
    pub model: String,
    pub voice: String,
    pub asset: String,
    pub timing: bool,
    pub duration: TextEdit,
    pub limit: TextEdit,
    pub project_limit: TextEdit,
    pub confirm_delete: bool,
    pub message: String,
    pub focus_plan: Option<u64>,
    pub loading: bool,
    pub tab: usize,
    pub fresh: bool,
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
            queue,
            _sandbox: sandbox,
            bridge: None,
            provider: "gemini".into(),
            label: Default::default(),
            secret: TextEdit::default().secure(),
            text: Default::default(),
            alias: Default::default(),
            account: String::new(),
            task: Task::Speech,
            model: String::new(),
            voice: String::new(),
            asset: String::new(),
            timing: false,
            duration: TextEdit::new("3000"),
            limit: Default::default(),
            project_limit,
            confirm_delete: false,
            message,
            focus_plan: None,
            loading: false,
            tab: 0,
            fresh: false,
            tx,
            rx,
        }
    }
    pub fn switch_project(&mut self) {
        self.focus_plan = None;
        self.text = Default::default();
        self.asset.clear();
        self.message.clear();
        self.bridge = None;
        if self
            .data()
            .is_some_and(|d| d.jobs.iter().any(|j| j.state == State::Queued))
        {
            let _ = self.change(|d| {
                for j in &mut d.jobs {
                    if j.state == State::Queued {
                        j.state = State::Review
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
            Ok(()) => "Saved on this Mac.".into(),
            Err(e) => e,
        }
    }
    pub fn select(&mut self, id: String) {
        self.account = id;
        self.confirm_delete = false;
        self.model.clear();
        self.voice.clear();
        self.timing = false;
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
    pub fn ai_settings(&mut self, tab: usize, tx: &mut rune::Tx) {
        self.ai.tab = tab;
        self.go(crate::pages::Page::Settings);
        self.settings.focus = Some("composer".into());
        self.visit_settings(crate::settings::Section::Providers, None, tx);
        tx.scroll_to_y("settings-Providers", 0.);
    }
    pub fn propose_ai(&mut self, requests: Vec<Request>) -> Answer<u64> {
        let project = self.ai_project()?;
        if requests.len() > 32 {
            return Err("Limit plans to 32 steps.".into());
        }
        let mut steps = vec![];
        for r in requests {
            r.validate()?;
            let source = if r.capability.input_audio() {
                let a = media::source(self.history.project(), &self.media.files, &r.input.asset)?;
                format!("{} · {}", a.1, r.input.asset)
            } else {
                String::new()
            };
            steps.push((r, source))
        }
        let id = self.ai.change(|d| {
            let plan = d.propose(&project, steps)?;
            for j in d.jobs.iter().filter(|j| j.plan == plan) {
                providers::find(&j.request.target.provider)?.validate(&j.request)?;
            }
            Ok(plan)
        })?;
        self.ai.focus_plan = Some(id);
        self.ai.message = format!("Plan {id} is ready for review.");
        Ok(id)
    }
    pub fn draft_ai(&mut self, tx: &mut rune::Tx) {
        let a = &self.ai;
        let task = a.task;
        let mut input = Input {
            timing: a.timing,
            ..Default::default()
        };
        if task == Task::Speech {
            input.voice = a.voice.clone()
        }
        if task.input_audio() {
            input.asset = a.asset.clone()
        }
        if task == Task::Dialogue {
            for line in a.text.text.lines().filter(|s| !s.trim().is_empty()) {
                let Some((voice, text)) = line.split_once(':') else {
                    self.ai.message = "Use one voice ID or @alias and a colon per line.".into();
                    return;
                };
                input.turns.push(Turn {
                    voice: voice.trim().into(),
                    text: text.trim().into(),
                });
            }
        } else if task != Task::Transcribe {
            input.text = a.text.text.trim().into()
        }
        if matches!(task, Task::Music | Task::Sound) {
            input.duration_ms = a.duration.text.trim().parse().unwrap_or_default()
        }
        let target = Target {
            connection: a.account.clone(),
            model: a.model.clone(),
            ..Default::default()
        };
        let at_ms = (u64::from(self.timeline.playhead()) * 1000
            / u64::from(self.history.project().fps)) as u32;
        let request = Request {
            capability: task,
            input,
            target,
            at_ms,
            after: None,
            fresh: a.fresh,
        };
        match self.propose_ai(vec![request]) {
            Ok(_) => {
                self.ai.tab = 2;
                tx.scroll_to_y("settings-Providers", 0.);
            }
            Err(e) => self.ai.message = e,
        }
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
        if rune::is_headless() {
            return news;
        }
        let Some(project) = self.projects.trust_key.as_deref() else {
            return news;
        };
        while let Ok(queue) = self.ai.queue.as_mut() {
            let job = match queue.claim(project) {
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
            let root = queue.root().to_owned();
            let project = self.history.project().clone();
            let files = self.media.files.clone();
            let sender = self.ai.tx.clone();
            std::thread::spawn(move || {
                let event = media::execute(&job, &project, &files, &root)
                    .unwrap_or_else(|error| Event::NotSent(job.id, error));
                let _ = sender.send(event);
            });
            tx.wake_after(std::time::Duration::from_millis(100));
        }
        news
    }
}
