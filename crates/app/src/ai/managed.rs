//! The shared Tools / Chat driver. IPC only starts work or reads a snapshot.
//! Jobs outlive any one bridge. A delivery channel belongs to its original project.
mod images;
use super::{
    inputs::{self, Bundle, Input},
    jobs::{self, Context, Estimate, Phase, Record},
};
use crate::{
    account::{
        cloud::{NEED_CREDITS, SIGN_IN},
        wallet::storage,
    },
    chat::Item,
    studio::Studio,
    watch::Watcher,
};
use emotion_ai_core::{
    Answer,
    visual::{Intent, Operation, Pin, Role},
};
use emotion_project::Asset;
use rune::{TextEdit, Tx};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, mpsc},
    time::Duration,
};

pub struct Form {
    pub intent: Intent,
    pub inputs: Vec<Input>,
    pub estimate: Option<Estimate>,
    pub error: Option<String>,
    pub submitted: Option<String>,
    pub repair: Option<String>,
    pub recent: Option<String>,
    dirty: Option<f64>,
    estimate_rx: Option<mpsc::Receiver<Answer<Estimate>>>,
    /// Keep the exact rendered inputs as pricing options or wording change.
    cache: Option<(Vec<Input>, Arc<Bundle>)>,
}
impl Form {
    pub fn reset(&mut self) {
        self.dirty = Some(0.);
        self.error = None;
        self.estimate = None;
        // Let any existing render finish before starting another.
        self.submitted = None;
    }
    pub fn busy(&self) -> bool {
        self.estimate_rx.is_some() || self.dirty.is_some()
    }
    pub fn reset_options(&mut self) {
        self.intent.aspect_ratio = None;
        self.intent.resolution = None;
        self.intent.duration_ms = None;
        self.intent.count = None;
        self.reset();
    }
    pub fn request(&self) -> Intent {
        let mut intent = self.intent.clone();
        intent.references = self
            .inputs
            .iter()
            .enumerate()
            .map(|(i, v)| Pin {
                reference: i + 1,
                role: v.role,
            })
            .collect();
        intent
    }
}
enum Work {
    Create(Box<(Intent, Vec<Input>, Option<Estimate>)>),
    Check(Option<(Box<super::Job>, std::path::PathBuf)>),
    SendMissing,
}
enum Event {
    Progress(Record),
    Audio(u64, Answer<super::ResultInfo>),
    Done(Record, Vec<Asset>),
}
#[derive(Default)]
pub struct Managed {
    identity: Option<Identity>,
    parked: HashMap<Identity, (String, mpsc::Receiver<Event>)>,
    misses: HashMap<String, u8>,
    // Never restore permission to submit from an old journal.
    speech_retries: HashMap<String, u8>,
    pub form: Option<Form>,
    pub prompt: TextEdit,
    pub rows: Vec<Record>,
    pub error: Option<String>,
    pub focus: Option<String>,
    rx: Option<mpsc::Receiver<Event>>,
    active: Option<String>,
    remaining: Option<images::Remaining>,
    next: HashMap<String, f64>,
    available: Option<Assets>,
    pub reviewing: Option<usize>,
    preview: Option<Arc<Bundle>>,
    preview_rx: Option<mpsc::Receiver<Answer<Bundle>>>,
}
type Assets = (String, Vec<Asset>);
type Identity = (String, String);

// The UI thread owns this count across project and account changes. A parked
// receiver can outlive its worker, and signing out drops receivers immediately.
thread_local! {
    static WORKERS: Arc<()> = Arc::new(());
}

fn spawn_worker(run: impl FnOnce() + Send + 'static) -> std::thread::JoinHandle<()> {
    let guard = WORKERS.with(Arc::clone);
    std::thread::spawn(move || {
        let _guard = guard;
        run();
    })
}

impl Managed {
    pub fn blocks_restart(&self) -> bool {
        self.busy() || WORKERS.with(Arc::strong_count) > 1
    }

    pub(super) fn leave_project(&mut self) {
        let mut parked = std::mem::take(&mut self.parked);
        if let (Some(id), Some(key), Some(rx)) =
            (self.identity.take(), self.active.take(), self.rx.take())
        {
            parked.insert(id, (key, rx));
        }
        *self = Self {
            parked,
            ..Default::default()
        };
    }
    pub(super) fn submission_busy(&self) -> bool {
        self.busy() || self.remaining.is_some()
    }
    pub fn busy(&self) -> bool {
        self.rx.is_some() || self.available.is_some()
    }
    /// Whether a result is made or looked for.
    pub fn goes_on(&self) -> bool {
        self.busy() || !self.next.is_empty()
    }
    pub fn row(&self, key: &str) -> Option<&Record> {
        self.rows.iter().find(|r| r.key == key)
    }
    pub fn tracking(&self, key: &str) -> bool {
        self.active.as_deref() == Some(key)
            || self.next.contains_key(key)
            || self.available.as_ref().is_some_and(|(k, _)| k == key)
    }
    pub fn selected(&self) -> Option<&Record> {
        self.focus
            .as_ref()
            .and_then(|key| self.row(key))
            .filter(|r| !r.agent_speech())
    }
    pub fn check_now(&mut self, key: String) {
        if let Some(r) = self.row(&key)
            && r.phase.poll()
        {
            self.next.insert(key.clone(), 0.);
            self.focus = Some(key);
        }
    }
    pub(crate) fn remember(&mut self, row: Record) {
        if let Some(old) = self.rows.iter_mut().find(|r| r.key == row.key) {
            *old = row;
        } else {
            self.rows.insert(0, row);
        }
    }
    fn run(&mut self, ctx: Context, mut row: Record, work: Work) {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.active = Some(row.key.clone());
        if !row.agent_speech() && !matches!(work, Work::Check(_)) {
            self.focus = Some(row.key.clone());
        }
        self.error = None;
        self.remember(row.clone());
        spawn_worker(move || {
            let result = match work {
                Work::Create(submit) => {
                    let (intent, inputs, terms) = *submit;
                    row.create(&ctx, &intent, &inputs, terms.as_ref(), |r| {
                        let _ = tx.send(Event::Progress(r.clone()));
                    })
                    .map(|_| vec![])
                }
                Work::Check(audio) => {
                    let files = row.check(&ctx);
                    if let (Some((job, root)), Ok(assets)) = (audio, &files)
                        && let [asset] = assets.as_slice()
                    {
                        let result = super::speech::cache(
                            &job,
                            &root,
                            &ctx.files.asset(asset),
                            &asset.id,
                            &row.key,
                        );
                        let _ = tx.send(Event::Audio(job.id, result));
                    }
                    files
                }
                Work::SendMissing => row.send_missing(&ctx).map(|_| vec![]),
            };
            let files = match result {
                Ok(files) => files,
                Err(e) => {
                    if row.phase == Phase::Preparing {
                        row.phase = Phase::Failed;
                    }
                    row.error = Some(e);
                    if let Err(e) = row.save(&ctx) {
                        row.error = Some(e);
                    }
                    vec![]
                }
            };
            let _ = tx.send(Event::Done(row, files));
        });
    }
}

impl super::Ai {
    // A lost worker must not leave this connection permanently busy. Keep the
    // original key so that only a lookup can resolve an uncertain submission.
    fn interrupt_speech(&mut self, key: Option<&str>, reason: &str) {
        let Some((scope, owner)) = &self.managed.identity else {
            return;
        };
        let Some(id) = self.data().and_then(|data| {
            data.jobs
                .iter()
                .find(|job| {
                    job.state == super::State::Running
                        && job.connection() == super::EMOTION
                        && job.project == *owner
                        && job.revision == *scope
                        && job
                            .operation
                            .as_deref()
                            .is_some_and(|op| key.is_none_or(|k| op == k))
                })
                .map(|job| job.id)
        }) else {
            return;
        };
        if let Err(e) = self.change(|d| d.finish_speech(id, Err(reason.into()))) {
            self.message = e;
        }
    }
}

impl Studio {
    pub(crate) fn cloud_context(&self) -> Answer<Context> {
        let api = self.account.wallet.session.clone().ok_or(SIGN_IN)?;
        let owner = self.ai_project()?;
        let root = storage(&api)?
            .join("jobs")
            .join(emotion_ai_core::digest(owner.as_bytes()));
        Ok(Context {
            api,
            root,
            owner,
            project: self.projects.open.clone(),
            library: self.projects.library().clone(),
            doc: self.history.project().clone(),
            files: self.media.files.clone(),
        })
    }
    fn ready(&self, intent: &Intent, inputs: &[Input]) -> Answer<Context> {
        let ctx = self.cloud_context()?;
        if self.ai.managed.identity.as_ref() != Some(&(ctx.api.scope.clone(), ctx.owner.clone())) {
            return Err("Wait for the current account to load.".into());
        }
        let wallet = &self.account.wallet;
        if intent.capability == Operation::Speech
            && !self.ai.data().is_some_and(|d| {
                d.config
                    .offers(super::Task::Speech)
                    .any(|(a, _)| a.id == super::EMOTION)
            })
        {
            return Err("Emotion speech is unavailable. Check Voice & Audio.".into());
        }
        let access = wallet.access.as_ref().ok_or_else(|| {
            wallet
                .error
                .clone()
                .unwrap_or_else(|| "Refresh your account.".into())
        })?;
        if access.plan == "free" && access.manual_credits == 0 {
            return Err(format!("{NEED_CREDITS} Personal tools remain free."));
        }
        if !access.can_generate() {
            return Err("Emotion generation is unavailable for this plan.".into());
        }
        for input in inputs {
            input.scene(&ctx.doc, &ctx.project)?;
            if input.role == Role::Source
                && (input.video || input.preview) != intent.capability.video()
            {
                return Err("Choose a source that matches the output type.".into());
            }
        }
        wallet
            .catalog
            .validate(intent, inputs.iter().any(|v| v.sound && v.role.video()))?;
        Ok(ctx)
    }
    pub(super) fn start_speech(&mut self, job: &super::Job) -> Answer<()> {
        self.sync_media_account();
        let intent = super::speech::intent(&job.request)?;
        let ctx = self.ready(&intent, &[])?;
        if job.revision != ctx.api.scope
            || job.project != ctx.owner
            || self.ai.managed.submission_busy()
        {
            return Err("The speech account or project changed.".into());
        }
        let record = Record::new(&ctx, &intent, &[], true)?;
        record.save(&ctx)?;
        // Persist the lookup key before handing the request to a worker.
        self.ai.change(|d| {
            let current = d
                .jobs
                .iter_mut()
                .find(|j| j.id == job.id && j.operation.is_none())
                .ok_or("Speech already dispatched.")?;
            current.operation = Some(record.key.clone());
            Ok(())
        })?;
        self.ai.managed.speech_retries.insert(record.key.clone(), 0);
        self.ai
            .managed
            .start_chat_generation(ctx, record, intent, vec![]);
        Ok(())
    }

    pub fn speech_choice(&self) -> bool {
        use crate::{
            abilities::Ability,
            local_tools::Op,
            request::{AgentTool, Attachment},
        };
        let steps = &self.chat.chats.now().steps;
        let pins = &self.chat.attachments;
        self.account.wallet.speech_enabled()
            && self.ai.data().is_some_and(|d| {
                matches!(
                    d.config.speech_source,
                    emotion_ai_core::SpeechSource::Auto | emotion_ai_core::SpeechSource::Emotion
                )
            })
            && !self.chat.is_working()
            && self.chat.asking.is_none()
            && ((steps.is_empty()
                && matches!(
                    pins.as_slice(),
                    [Attachment::Tool(AgentTool::Ability(Ability::Voiceover))]
                ))
                || (pins.is_empty()
                    && matches!(steps.as_slice(),[s] if s.op==Op::Speak && s.voice.is_none())))
    }

    pub fn open_speech(&mut self, tx: &mut Tx) {
        if self.speech_choice() {
            self.generation_form(Operation::Speech, vec![], tx);
        }
    }
    pub fn open_generation(&mut self, video: bool, tx: &mut Tx) {
        if self.chat.is_working() || !self.chat.chats.now().steps.is_empty() {
            return self.local_error("Finish the current edit before opening generation.");
        }
        let catalog = &self.account.wallet.catalog;
        let mut inputs = inputs::available(self.history.project(), &self.chat.attachments);
        let preferred = if video {
            Operation::Video
        } else if inputs.is_empty() {
            Operation::Image
        } else {
            Operation::EditImage
        };
        let op = catalog
            .items
            .iter()
            .filter_map(|i| i.op())
            .filter(|op| *op != Operation::Speech && op.video() == video)
            .min_by_key(|op| *op != preferred)
            .unwrap_or(preferred);
        if matches!(op, Operation::EditVideo | Operation::Extend)
            && let Some(source) = inputs.iter_mut().find(|v| v.video)
        {
            source.role = Role::Source;
        }
        if let Some(item) = catalog
            .items
            .iter()
            .find(|i| i.op() == Some(op) && i.is_default)
        {
            for input in &mut inputs {
                if !item.roles.contains(&input.role)
                    && let Some(role) = item
                        .roles
                        .iter()
                        .find(|r| r.video() == input.video)
                        .or(item.roles.first())
                {
                    input.role = *role;
                    input.sound &= role.video();
                }
            }
        }
        self.generation_form(op, inputs, tx)
    }
    fn generation_form(&mut self, op: Operation, inputs: Vec<Input>, tx: &mut Tx) {
        let prompt = self.chat.composer.text.trim().to_owned();
        let state = &mut self.ai.managed;
        state.prompt = TextEdit::new(prompt.clone());
        state.form = Some(Form {
            intent: Intent {
                capability: op,
                prompt,
                voice: (op == Operation::Speech)
                    .then(|| emotion_ai_core::visual::VOICES[0].to_owned()),
                quality: None,
                aspect_ratio: None,
                resolution: None,
                duration_ms: None,
                count: None,
                references: vec![],
            },
            inputs,
            estimate: None,
            error: None,
            dirty: Some(0.),
            estimate_rx: None,
            cache: None,
            submitted: None,
            repair: None,
            recent: None,
        });
        tx.focus("generation-prompt", false);
    }
    pub fn open_repair(&mut self, key: &str, tx: &mut Tx) {
        if self.ai.managed.busy() || self.chat.is_working() {
            return;
        }
        let Some(row) = self.ai.managed.row(key).cloned() else {
            return;
        };
        let intent = match self.cloud_context().and_then(|ctx| row.repair_intent(&ctx)) {
            Ok(intent) => intent,
            Err(e) => {
                let mut row = row;
                row.error = Some(e);
                self.ai.managed.remember(row);
                return;
            }
        };
        self.generation_form(intent.capability, vec![], tx);
        let m = &mut self.ai.managed;
        m.next.remove(key);
        m.reviewing = None;
        m.prompt = TextEdit::new(intent.prompt.clone());
        if let Some(f) = &mut m.form {
            f.repair = Some(key.to_owned());
            f.intent = intent;
            f.dirty = None;
        }
        tx.focus("gen-add", false);
    }
    pub fn confirm_missing(&mut self, key: &str) {
        if self.ai.managed.busy() || self.chat.is_working() {
            return;
        }
        if let Some(row) = self.ai.managed.row(key).filter(|r| r.missing).cloned()
            && let Ok(ctx) = self.cloud_context()
        {
            self.ai.managed.next.remove(key);
            self.ai.managed.run(ctx, row, Work::SendMissing);
        }
    }
    pub fn create_manual(&mut self) {
        let answer = (|| -> Answer<()> {
            let m = &self.ai.managed;
            let f = m.form.as_ref().ok_or("Choose a tool.")?;
            if m.busy()
                || f.submitted.is_some()
                || f.estimate.is_none()
                || m.prompt.text.trim() != f.intent.prompt
            {
                return Err("Wait for the current price.".into());
            }
            let intent = f.request();
            let inputs = f.inputs.clone();
            let ctx = self.ready(&intent, &inputs)?;
            let fingerprint = Record::fingerprint(&intent, &inputs)?;
            if let Some(existing) = m.rows.iter().find(|r| {
                Some(&r.key) != f.repair.as_ref()
                    && r.fingerprint == fingerprint
                    && (r.phase.poll() || r.phase == Phase::Preparing)
            }) {
                let key = existing.key.clone();
                self.ai.managed.form.as_mut().unwrap().submitted = Some(key.clone());
                self.ai.managed.check_now(key);
                return Ok(());
            }
            let record = if let Some(key) = &f.repair {
                let row = m.row(key).ok_or("Check the original request.")?;
                if row.repair_intent(&ctx)? != intent {
                    return Err("Reattach the original reference roles first.".into());
                }
                row.clone()
            } else {
                let row = Record::new(&ctx, &intent, &inputs, false)?;
                row.save(&ctx)?;
                row
            };
            self.ai.managed.next.remove(&record.key);
            let f = self.ai.managed.form.as_mut().unwrap();
            f.submitted = Some(record.key.clone());
            let terms = f.estimate.take();
            self.ai
                .managed
                .run(ctx, record, Work::Create(Box::new((intent, inputs, terms))));
            Ok(())
        })();
        if let Err(e) = answer
            && let Some(f) = &mut self.ai.managed.form
        {
            f.error = Some(e);
        }
    }
    fn poll_form(&mut self, now: f64, tx: &mut Tx) -> bool {
        let managed = &mut self.ai.managed;
        let Some(f) = &mut managed.form else {
            return false;
        };
        if f.intent.prompt != managed.prompt.text.trim() {
            f.intent.prompt = managed.prompt.text.trim().to_owned();
            f.reset();
        }
        if f.dirty.is_some()
            && let Some(rx) = &f.estimate_rx
        {
            if matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                tx.wake_after(Duration::from_millis(90));
                return false;
            }
            f.estimate_rx = None;
        }
        if let Some(rx) = &f.estimate_rx {
            match rx.try_recv() {
                Ok(Ok(estimate)) => {
                    f.cache = Some((f.inputs.clone(), estimate.bundle.clone()));
                    f.estimate = Some(estimate);
                    f.estimate_rx = None;
                    return true;
                }
                Ok(Err(e)) => {
                    tx.scroll_to_bottom("generation-scroll");
                    f.error = Some(e);
                    f.estimate_rx = None;
                    return true;
                }
                Err(mpsc::TryRecvError::Empty) => tx.wake_after(Duration::from_millis(90)),
                Err(_) => {
                    f.error = Some("Check the price again.".into());
                    f.estimate_rx = None;
                    return true;
                }
            }
        }
        if let Some(at) = f.dirty {
            if f.intent.prompt.is_empty() {
                f.dirty = None;
                return true;
            }
            if at == 0. {
                f.dirty = Some(now + 0.45);
                tx.wake_at(now + 0.45);
                return true;
            }
            if now < at {
                tx.wake_at(at);
                return false;
            }
            f.dirty = None;
            if f.repair.is_some() {
                if f.inputs.len() != f.intent.references.len() {
                    return true;
                }
                if f.request() != f.intent {
                    f.error = Some("Match the original reference roles before continuing.".into());
                    return true;
                }
            } else {
                self.account.wallet.catalog.default_duration(&mut f.intent);
            }
            let intent = f.request();
            let inputs = f.inputs.clone();
            let ready = self.ready(&intent, &inputs);
            let f = self.ai.managed.form.as_mut().unwrap();
            match ready {
                Err(e) => f.error = Some(e),
                Ok(ctx) => {
                    let (tell, rx) = mpsc::channel();
                    f.estimate_rx = Some(rx);
                    let cache = f.cache.take().filter(|(old, _)| old == &inputs);
                    spawn_worker(move || {
                        let result = match cache {
                            Some((_, bundle)) => inputs
                                .iter()
                                .try_for_each(|v| v.verify(&ctx.doc, &ctx.files, &ctx.project))
                                .map(|_| bundle),
                            None => ctx.materials(&inputs).map(Arc::new),
                        }
                        .and_then(|bundle| jobs::estimate(&ctx.api, &intent, bundle, None));
                        let _ = tell.send(result);
                    });
                    tx.wake_after(Duration::from_millis(90));
                }
            }
            return true;
        }
        false
    }
    pub fn preview_input(&mut self, input: Input, tx: &mut Tx) {
        let (tell, rx) = mpsc::channel();
        self.ai.managed.preview_rx = Some(rx);
        self.ai.managed.error = None;
        let (doc, files, id) = (
            self.history.project().clone(),
            self.media.files.clone(),
            self.projects.open.clone(),
        );
        spawn_worker(move || {
            let _ = tell.send(Bundle::prepare(&doc, &files, &id, &[input]));
        });
        tx.wake_after(Duration::from_millis(80));
    }
    fn poll_input(&mut self, tx: &mut Tx) -> bool {
        let m = &mut self.ai.managed;
        let Some(rx) = &m.preview_rx else {
            return false;
        };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                tx.wake_after(Duration::from_millis(80));
                return false;
            }
            Ok(Ok(bundle)) => {
                if tx.open_path(&bundle.files[0].path).is_err() {
                    m.error = Some("Couldn’t open this preview.".into());
                }
                m.preview = Some(Arc::new(bundle));
            }
            Ok(Err(e)) => m.error = Some(e),
            Err(_) => m.error = Some("Preview stopped.".into()),
        }
        m.preview_rx = None;
        true
    }

    /// Older replies sometimes told the person to approve a job already sent.
    /// A bare acknowledgment only refreshes that job. Never treat it as a
    /// fresh paid message or as approval of a different pending tool.
    pub(crate) fn acknowledge_generation(&mut self, words: &str) -> bool {
        let approval = |text: &str| {
            matches!(
                crate::chat_picker::normalized(text.trim_end_matches(['.', '!'])).as_str(),
                "toi duyet" | "duyet" | "i approve" | "approve"
            )
        };
        let chat = self.chat.chats.now();
        if self.chat.is_working()
            || !self.chat.queue.is_empty()
            || !self.chat.attachments.is_empty()
            || !chat.waiting.is_empty()
            || !chat.pending.is_empty()
            || self.chat.local.review.is_some()
            || !approval(words)
        {
            return false;
        }
        let Some(message) = chat.items.iter().rev().find_map(|item| match item {
            // Conversations saved by older versions may already contain
            // replies to the incorrect instruction. Stop at any other turn.
            Item::You(m)
                if matches!(m.0.as_slice(), [r] if r.generation.is_none()
                && r.attachments.is_empty() && approval(&r.words)) =>
            {
                None
            }
            Item::You(m) => Some(m),
            _ => None,
        }) else {
            return false;
        };
        let [request] = message.0.as_slice() else {
            return false;
        };
        let Some(row) = request
            .generation
            .as_deref()
            .and_then(|key| self.ai.managed.latest(key))
        else {
            return false;
        };
        if !row.chat
            || row.missing
            || !matches!(
                row.phase,
                Phase::Review | Phase::Running | Phase::Queued | Phase::Submitted
            )
        {
            return false;
        }
        let key = row.key.clone();
        self.ai.managed.check_now(key);
        self.clear_composer();
        self.chat.local.notice =
            Some("No approval needed. Studio is checking the original request.".into());
        self.save_chats();
        true
    }

    fn owns_request(&self, key: &str) -> bool {
        if self
            .ai
            .managed
            .row(key)
            .is_some_and(|r| r.chat && r.op == Operation::Speech)
            && self.ai.data().is_some_and(|d| {
                d.jobs
                    .iter()
                    .any(|j| j.operation.as_deref() == Some(key) && self.ai.placing(j.plan))
            })
        {
            return true;
        }
        let key = self.ai.managed.row(key).map_or(key, Record::chat_key);
        self.chat.working.as_ref().is_some_and(|w| {
            matches!(self.chat.chats.now().items.get(w.asked),
            Some(Item::You(message)) if message.0.iter().any(|r|r.generation.as_deref()==Some(key)))
        })
    }
    fn deliver(&mut self, ctx: &Context, key: &str, assets: &[Asset]) -> Answer<()> {
        if !self.projects.verify_trust_folder()
            || self.ai_project()? != ctx.owner
            || self.chat.is_working() && !self.owns_request(key)
        {
            return Err("Return to the original project and check the result.".into());
        }
        self.finish_writing();
        self.save();
        self.projects.saver.flush();
        let old = self.chat.working.as_ref().map(|w| w.before.clone());
        let known = old.as_ref().map(|before| self.known(before));
        match (&mut self.chat.working, known) {
            // A template was filled in this turn. Its fonts are not in the turn's first document.
            (Some(w), Some(mut allowed))
                if !Arc::ptr_eq(&allowed, &w.before) && self.projects.open == ctx.project =>
            {
                super::delivery::register_as(
                    "Generated media",
                    &ctx.library,
                    &ctx.project,
                    &mut self.history,
                    &mut w.before,
                    &mut allowed,
                    assets,
                )?;
                if let Some(old) = &old {
                    self.rebase_template(old, allowed);
                }
            }
            (working, _) => super::delivery::register(
                &ctx.library,
                &self.projects.open,
                &ctx.project,
                &mut self.history,
                working.as_mut().map(|w| &mut w.before),
                assets,
            )?,
        }
        let waker = self.chat.waker();
        let known = self.chat.working.as_ref().map(|w| self.known(&w.before));
        if let Some(w) = &mut self.chat.working
            && let Some(known) = known
            && !w.watcher.finished()
        {
            w.watcher = Watcher::spawn(ctx.library.folder(&ctx.project), known, waker);
        }
        for a in assets {
            self.media.importer.prepare(a, &ctx.files, ctx.doc.fps);
        }
        self.show_document();
        Ok(())
    }
    pub fn poll_managed(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut changed = self.poll_input(tx);
        changed |= self.sync_media_account();
        changed |= self.poll_form(now, tx);
        changed | self.drive_generation(now, |at| tx.wake_at(at))
    }
    pub(crate) fn sync_media_account(&mut self) -> bool {
        self.sync_speech();
        let mut changed = false;
        let identity = self
            .account
            .wallet
            .session
            .as_ref()
            .and_then(|s| Some((s.scope.clone(), self.ai_project().ok()?)));
        if self.ai.managed.identity != identity {
            if let Some((scope, _)) = &self.ai.managed.identity
                && identity
                    .as_ref()
                    .is_none_or(|(current, _)| current != scope)
            {
                self.ai.interrupt_speech(None, SIGN_IN);
            }
            let mut next = Managed {
                identity,
                ..Default::default()
            };
            if self.ai.managed.identity.is_none() && next.identity.is_some() {
                next.form = self.ai.managed.form.take();
                next.prompt = std::mem::take(&mut self.ai.managed.prompt);
                if let Some(f) = &mut next.form {
                    f.reset();
                }
            }
            self.ai.managed.leave_project();
            next.parked = std::mem::take(&mut self.ai.managed.parked);
            if let Some(session) = &self.account.wallet.session {
                next.parked.retain(|(scope, _), _| scope == &session.scope);
            } else {
                next.parked.clear();
            }
            if let Some((key, rx)) = next.identity.as_ref().and_then(|id| next.parked.remove(id)) {
                next.active = Some(key);
                next.rx = Some(rx);
            }
            if let Ok(ctx) = self.cloud_context() {
                match ctx.records() {
                    Ok(rows) => {
                        next.rows = rows;
                        for r in &mut next.rows {
                            if next.active.as_ref() == Some(&r.key) {
                                continue;
                            }
                            if r.phase.poll() {
                                next.next.insert(r.key.clone(), 0.);
                            }
                            if r.phase == Phase::Preparing {
                                r.phase = Phase::Failed;
                                r.error =
                                    Some("Stopped before submission. Start a new request.".into());
                            }
                        }
                        next.focus = next.active.clone().or_else(|| {
                            next.rows
                                .iter()
                                .find(|r| r.phase.poll() && !r.agent_speech())
                                .map(|r| r.key.clone())
                        });
                    }
                    Err(e) => next.error = Some(e),
                }
            }
            self.ai.managed = next;
            self.settle_placements();
            changed = true;
        }
        changed
    }
    pub(crate) fn drive_generation(&mut self, now: f64, mut wake: impl FnMut(f64)) -> bool {
        let mut changed = false;
        if self.ai.managed.identity.is_none() {
            return changed;
        }
        let m = &mut self.ai.managed;
        while let Some(rx) = &m.rx {
            match rx.try_recv() {
                Ok(Event::Audio(id, result)) => {
                    if let Ok(queue) = &mut self.ai.queue
                        && let Err(e) = queue.change(|d| d.finish_speech(id, result))
                    {
                        self.ai.message = e;
                    }
                    changed = true;
                }
                Ok(Event::Progress(r)) => {
                    m.remember(r);
                    changed = true;
                }
                Ok(Event::Done(r, files)) => {
                    m.rx = None;
                    m.active = None;
                    if matches!(r.phase, Phase::Review | Phase::Failed)
                        || r.error.is_some()
                        || r.missing
                    {
                        m.stop_after(&r.key);
                    }
                    if !files.is_empty() {
                        m.available = Some((r.key.clone(), files));
                    }
                    if r.agent_speech() && (r.job.is_some() || r.phase == Phase::Failed) {
                        m.speech_retries.remove(&r.key);
                    }
                    if r.missing && r.agent_speech() {
                        m.misses.remove(&r.key);
                        if let Some(attempt) = m.speech_retries.get_mut(&r.key)
                            && *attempt < 4
                        {
                            *attempt += 1;
                            m.next
                                .insert(r.key.clone(), now + 2f64.powi(i32::from(*attempt)));
                        } else {
                            // One last lookup for a late receipt, with no permission to POST.
                            m.speech_retries.remove(&r.key);
                            m.next.insert(r.key.clone(), now + 2.);
                        }
                    } else if r.phase.poll() && r.error.is_none() {
                        m.misses.remove(&r.key);
                        m.next.insert(
                            r.key.clone(),
                            now + if r.phase == Phase::Review { 30. } else { 2. },
                        );
                    } else if (matches!(
                        r.phase,
                        Phase::Submitted | Phase::Queued | Phase::Running | Phase::Review
                    ) || r.agent_speech() && r.phase == Phase::Ready)
                        && !r.missing
                        && r.error.as_deref() != Some(SIGN_IN)
                    {
                        // Only read status after an ambiguous send or temporary outage.
                        let misses = m.misses.entry(r.key.clone()).or_default();
                        if *misses < 4 {
                            *misses += 1;
                            let delay = if r.phase == Phase::Review {
                                30.
                            } else {
                                2f64.powi(i32::from(*misses))
                            };
                            m.next.insert(r.key.clone(), now + delay);
                        }
                    }
                    if matches!(r.phase, Phase::Failed | Phase::Ready | Phase::Queued) {
                        self.account.wallet.refresh();
                    }
                    if r.agent_speech()
                        && (matches!(r.phase, Phase::Review | Phase::Failed)
                            || (r.missing || r.error.is_some()) && !m.next.contains_key(&r.key))
                        && let Ok(queue) = &mut self.ai.queue
                        && let Some(id) = queue
                            .data()
                            .jobs
                            .iter()
                            .find(|j| {
                                j.operation.as_ref() == Some(&r.key)
                                    && j.project == r.owner
                                    && j.revision == r.scope
                                    && (j.active()
                                        || j.state == super::State::Unknown
                                            && r.phase == Phase::Failed
                                            && r.charged == Some(0))
                            })
                            .map(|j| j.id)
                    {
                        m.speech_retries.remove(&r.key);
                        let result = queue.change(|d| {
                            if r.phase == Phase::Failed && r.charged == Some(0) {
                                d.speech_declined(id, &r.key, r.job.is_some())
                            } else if r.phase == Phase::Failed && r.job.is_none() {
                                d.failed_before_send(id, r.message())
                            } else {
                                d.finish_speech(id, Err(r.message()))
                            }
                        });
                        if let Err(e) = result {
                            self.ai.message = e;
                        }
                    }
                    m.remember(r);
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    wake(now + 0.1);
                    break;
                }
                Err(_) => {
                    m.rx = None;
                    if let Some(key) = m.active.take() {
                        self.ai.interrupt_speech(
                            Some(&key),
                            "Speech interrupted. Check the original operation.",
                        );
                    }
                    self.ai.managed.identity = None;
                    return true;
                }
            }
        }
        if let Some((key, _)) = &self.ai.managed.available {
            if self.media.importer.is_importing(&self.projects.open)
                || self.timeline.drag.is_some()
                || self.canvas.drag.is_some()
                || self.canvas.writing.is_some()
                || (self.chat.is_working() && !self.owns_request(key))
            {
                wake(now + 0.3);
                return changed;
            }
            let (key, assets) = self.ai.managed.available.take().unwrap();
            let result = self.cloud_context().and_then(|ctx| {
                self.deliver(&ctx, &key, &assets)?;
                let mut r = self.ai.managed.row(&key).unwrap().clone();
                r.phase = Phase::Imported;
                r.save(&ctx)?;
                self.ai.managed.remember(r.clone());
                self.next_image(&r)?;
                if self.ai.managed.busy() {
                    wake(now + 0.1);
                }
                Ok(())
            });
            self.ai.managed.next.remove(&key);
            if let Err(e) = result {
                self.ai.managed.stop_after(&key);
                if let Some(r) = self.ai.managed.rows.iter_mut().find(|r| r.key == key) {
                    r.error = Some(e);
                }
            }
            changed = true;
        }
        let m = &mut self.ai.managed;
        if !m.busy()
            && let Some((key, at)) = m
                .next
                .iter()
                .min_by(|a, b| a.1.total_cmp(b.1))
                .map(|(k, v)| (k.clone(), *v))
        {
            if now < at {
                wake(at);
            } else if let Some(r) = m.row(&key).cloned() {
                m.next.remove(&key);
                if let Ok(ctx) = self.cloud_context() {
                    let audio = self.ai.queue.as_ref().ok().and_then(|queue| {
                        queue
                            .data()
                            .jobs
                            .iter()
                            .find(|j| {
                                j.operation.as_ref() == Some(&key)
                                    && j.revision == ctx.api.scope
                                    && j.project == ctx.owner
                                    && matches!(
                                        j.state,
                                        super::State::Running | super::State::Unknown
                                    )
                            })
                            .map(|j| (Box::new(j.clone()), queue.root().to_owned()))
                    });
                    let resume = r.agent_speech()
                        && r.missing
                        && self.ai.managed.speech_retries.contains_key(&key)
                        && audio.as_ref().is_some_and(|(job, _)| {
                            self.ai.data().is_some_and(|d| d.can_resume_speech(job))
                                && super::speech::intent(&job.request).is_ok_and(|intent| {
                                    self.ready(&intent, &[]).is_ok()
                                        && Record::fingerprint(&intent, &[]).as_ref()
                                            == Ok(&r.fingerprint)
                                })
                        });
                    let work = if resume {
                        Work::SendMissing
                    } else {
                        if r.missing {
                            self.ai.managed.speech_retries.remove(&key);
                        }
                        Work::Check(audio)
                    };
                    self.ai.managed.run(ctx, r, work);
                    wake(now + 0.1);
                }
            }
        }
        changed
    }
    pub fn visual_command(&mut self, args: &[&str], body: &str) -> Answer<Value> {
        let asked = self.chat.working.as_ref().ok_or("No active turn.")?.asked;
        let Some(Item::You(message)) = self.chat.chats.now().items.get(asked) else {
            return Err("No active message.".into());
        };
        if args == ["visual"] {
            let refs=message.0.iter().enumerate().map(|(i,r)|json!({"request":i+1, "requestedImageCount": images::quantity(&r.words),
                "references":inputs::available(self.history.project(),&r.attachments).iter().enumerate().map(|(n,v)|json!({
                    "reference":n+1,"name":v.name,"video":v.video,"preview":v.preview,"sound":v.sound,"role":v.role
                })).collect::<Vec<_>>()})).collect::<Vec<_>>();
            return Ok(
                json!({"items":self.account.wallet.catalog.items.iter().filter(|v|v.op().is_some_and(|op|op!=Operation::Speech)).collect::<Vec<_>>(),
                "requests":refs,"run":"studio ai image REQUEST JSON or studio ai video REQUEST JSON. Call once per request with the full requested image count in count. Studio handles per-job limits. Use default quality unless requested.",
                "example":{"capability":"video.generate.v1","prompt":"Move closer","references":[{"reference":1,"role":"first"}],"durationMs":5000},
                "optional":["quality","aspectRatio","resolution","durationMs","count","references"],
                "observe":"studio ai observe OPERATION. Poll until Imported, Partial, Failed or ServiceCheck. Studio tracks ServiceCheck automatically. Never repeat a submission or request approval."}),
            );
        }
        if let ["observe", key] = args {
            if !self.owns_request(key) {
                return Err("This operation belongs to another turn.".into());
            }
            return self.ai.managed.report(key);
        }
        let [tool, n] = args else {
            return Err("Use studio ai visual.".into());
        };
        let index = n
            .parse::<usize>()
            .ok()
            .and_then(|v| v.checked_sub(1))
            .ok_or("Use a one-based request number.")?;
        let request = message.0.get(index).ok_or("Unknown request.")?;
        let intent: Intent = serde_json::from_str(body)
            .map_err(|_| "Invalid generation options. Use studio ai visual.")?;
        if intent.capability == Operation::Speech
            || intent.voice.is_some()
            || (*tool == "video") != intent.capability.video()
        {
            return Err("Use the matching image or video tool.".into());
        }
        let pins = inputs::available(self.history.project(), &request.attachments);
        let inputs = inputs::resolve(&pins, &intent.references)?;
        let ctx = self.cloud_context()?;
        let record = Record::new(&ctx, &intent, &inputs, true)?;
        if let Some(key) = &request.generation {
            let old = self
                .ai
                .managed
                .row(key)
                .ok_or("Sign in with the original account to check this request.")?;
            if old.fingerprint != record.fingerprint {
                return Err(
                    "This request already has different generation instructions. Don’t resubmit."
                        .into(),
                );
            }
            return self.ai.managed.report(key);
        }
        // Match replays against the original CLI input before resolving
        // today's catalog defaults for a new operation.
        if self.chat.emotion.stopping {
            return Err("This turn has stopped. Nothing submitted.".into());
        }
        let mut intent = intent;
        let mut record = record;
        let catalog = &self.account.wallet.catalog;
        catalog.default_duration(&mut intent);
        if matches!(intent.capability, Operation::Image | Operation::EditImage)
            && let Some(item) = catalog.selected(&intent)
            && let Some(total) =
                images::split_count(&request.words, intent.count.unwrap_or(1), item.max_count)?
        {
            record.batch = Some(jobs::ImageBatch {
                root: record.key.clone(),
                number: 1,
                total,
            });
            intent.count = Some(1);
        }
        let refusal = self.ready(&intent, &inputs).err();
        if self.ai.managed.busy() || self.ai.managed.remaining.is_some() {
            return Err("Wait for the current operation to finish.".into());
        }
        if let Some(why) = refusal {
            record.phase = Phase::Failed;
            record.error = Some(why);
        }
        record.save(&ctx)?;
        if let Some(Item::You(message)) = self.chat.chats.now_mut().items.get_mut(asked) {
            message.0[index].generation = Some(record.key.clone());
        }
        self.save_chats();
        self.projects.saver.flush();
        // A disk error must not leave a billed request with no link from Chat.
        if !matches!(self.read_chats().now().items.get(asked),Some(Item::You(message)) if message.0.get(index).is_some_and(|r|r.generation.as_ref()==Some(&record.key)))
        {
            record.phase = Phase::Failed;
            record.error = Some(
                "Couldn’t save this turn. Check disk space before starting another request.".into(),
            );
            record.save(&ctx)?;
        }
        let result = record.report();
        if record.phase == Phase::Failed {
            self.ai.managed.remember(record);
            return Ok(result);
        }
        self.ai
            .managed
            .start_chat_generation(ctx, record, intent, inputs);
        Ok(result)
    }
}

#[test]
fn restart_waits_for_workers_even_after_parking_or_changing_accounts() {
    let mut managed = Managed::default();
    for reset_account in [false, true] {
        let (tx, rx) = mpsc::channel();
        let (finish, wait) = mpsc::channel();
        let worker = spawn_worker(move || {
            wait.recv().unwrap();
            drop(tx);
        });
        managed.identity = Some(("account".into(), "project".into()));
        managed.active = Some("key".into());
        managed.rx = Some(rx);
        assert!(managed.blocks_restart());
        managed.leave_project();
        assert_eq!(managed.parked.len(), 1);
        if reset_account {
            managed = Managed::default();
        }
        assert!(!managed.busy());
        assert!(managed.blocks_restart());
        finish.send(()).unwrap();
        worker.join().unwrap();
        assert!(!managed.blocks_restart());
    }
    managed.available = Some(("key".into(), vec![]));
    assert!(managed.blocks_restart());
}

#[cfg(test)]
pub(crate) fn check_speech_disconnect(s: &mut Studio) {
    let request =
        r#"[{"capability":"speech.generate.v1","input":{"text":"Interrupted narration"}}]"#;
    let id = s.ai_command(&["generate"], request).unwrap()["plan"]
        .as_u64()
        .unwrap();
    let project = s.ai_project().unwrap();
    let queue = s.ai.queue.as_mut().unwrap();
    assert_eq!(queue.claim(&project).unwrap().unwrap().id, id);
    queue
        .change(|data| {
            data.jobs.last_mut().unwrap().operation = Some("interrupted".into());
            Ok(())
        })
        .unwrap();
    s.ai.interrupt_speech(Some("different"), "Unrelated worker");
    assert_eq!(
        s.ai.data().unwrap().job(id).unwrap().state,
        super::State::Running
    );
    s.ai.managed.active = Some("interrupted".into());
    s.ai.managed.rx = Some(mpsc::channel().1);
    assert!(s.drive_generation(0., |_| {}));
    assert_eq!(
        s.ai.data().unwrap().job(id).unwrap().state,
        super::State::Unknown
    );
    s.sync_media_account();
    assert!(s.ai_command(&["generate"], request).is_err());
}
