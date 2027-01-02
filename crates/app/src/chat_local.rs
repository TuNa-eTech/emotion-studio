//! Local editing tools run independently of chat agents. Reviews and one-use grants live in memory.
//! Queued inputs, but never running jobs, survive a restart.
use crate::{
    chat::Item,
    chat_jobs::{Job, Product},
    local_tools::{self, Op, Plan, Step},
    request::{Attachment, Message, Request},
    studio::Studio,
};
use emotion_project::Project;
use rune::{TextEdit, Tx};
use serde::{Deserialize, Serialize};
use std::{ops::Range, path::PathBuf, sync::Arc};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub eleven: bool,
    pub voice: String,
    pub fast_voice: bool,
    pub speech: crate::services::eleven::Speech,
    // Executable paths come only from the installer, never serialized preferences.
    #[serde(skip)]
    pub runtimes: [Option<PathBuf>; 2],
    pub disabled_models: std::collections::BTreeSet<String>,
    pub whisper: Option<PathBuf>,
    pub llm: Option<PathBuf>,
    pub mask: Option<PathBuf>,
    pub scratch: Option<PathBuf>,
    pub sizes: std::collections::BTreeMap<String, u64>,
}
impl Options {
    pub fn voice_model(&self) -> &str {
        if let Some(id) = self.speech.selected.first() {
            id
        } else if self.fast_voice {
            "eleven_flash_v2_5"
        } else {
            "eleven_multilingual_v2"
        }
    }
    pub fn setup(&self, op: Op) -> Option<String> {
        match op {
            Op::Eleven => crate::services::validate(self).err(),
            Op::Transcribe | Op::Cutout | Op::Clean | Op::AudioFx | Op::Sync | Op::Prompt
                if !cfg!(target_os = "macos") =>
            {
                Some("This offline tool currently requires macOS.".into())
            }
            Op::Transcribe if self.whisper.is_none() => {
                Some("Choose a local Whisper model for transcription.".into())
            }
            Op::Prompt if self.llm.is_none() => Some("Choose a local GGUF language model.".into()),
            Op::Cutout if self.mask.is_none() => Some("Choose a local U²-Net ONNX model.".into()),
            Op::Transcribe | Op::Cutout | Op::Clean | Op::AudioFx | Op::Sync | Op::Prompt
                if self.runtimes[usize::from(op == Op::Prompt)].is_none()
                    && !crate::models::runtime::has_alternative(op) =>
            {
                Some(
                    if op == Op::Prompt {
                        "Install the Language runtime to run this model."
                    } else {
                        "Install the Media runtime to run this tool."
                    }
                    .into(),
                )
            }
            _ => None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub project: String,
    pub steps: Vec<Step>,
    pub request: Request,
    pub at: u32,
    pub range: Option<Range<u32>>,
    pub notes: Vec<String>,
}
pub struct Review {
    pub automatic: bool,
    pub doc: Arc<Project>,
    pub draft: Draft,
    pub plan: Plan,
    pub product: Option<Product>,
}
#[derive(Default)]
pub struct Local {
    // Only live tool calls enter this queue. Restored drafts never execute themselves.
    pub agent_jobs: std::collections::VecDeque<Draft>,
    pub agent_export: bool,
    pub review: Option<Review>,
    pub outgoing: Option<Message>,
    pub notice: Option<String>,
    pub job: Option<Job>,
    pub help: bool,
    pub workflows: bool,
    pub background: bool,
    pub show_originals: bool,
    pub expanded_tools: bool,
    pub filter: usize,
    pub add_open: bool,
    pub section: Option<crate::chat_picker::Section>,
    pub references: std::cell::RefCell<crate::chat_picker::ReferenceIndex>,
    pub page: usize,
    pub key: TextEdit,
    pub voice: TextEdit,
    pub eleven: crate::services::Panel,
    pub needs_key: bool,
    pub last_result: Option<Product>,
    pub import_sources: Vec<Arc<tempfile::TempDir>>,
}
impl Local {
    pub fn reset(&mut self) {
        self.agent_jobs.clear();
        self.agent_export = false;
        self.job = None;
        self.review = None;
        self.outgoing = None;
        self.notice = None;
        self.last_result = None;
        self.background = false;
        self.fold();
    }

    /// Closes the lists and menus, and forgets what they showed of another project.
    pub fn fold(&mut self) {
        self.filter = 0;
        self.add_open = false;
        self.section = None;
        self.page = 0;
        self.references.take();
        self.help = false;
        self.workflows = false;
        self.show_originals = false;
        self.expanded_tools = false;
    }
}
impl Studio {
    pub fn add_step(&mut self, op: Op, toggle: bool) {
        if self.has_agent_tool() {
            return self.local_error("Remove # abilities before adding manual steps.");
        }
        let steps = &mut self.chat.chats.now_mut().steps;
        if toggle && let Some(i) = steps.iter().position(|s| s.op == op) {
            steps.remove(i);
        } else if steps.len() < 32 {
            steps.push(Step::new(op))
        }
        if steps.len() < 2 {
            self.chat.local.expanded_tools = false;
        }
        self.chat.local.notice = None;
        self.save_chats();
    }
    pub fn local_error(&mut self, msg: impl Into<String>) {
        self.chat.local.notice = Some(msg.into());
    }
    pub fn handle_local(&mut self) -> bool {
        let words = self.chat.composer.text.trim().to_owned();
        let now = self.chat.chats.now();
        if self.chat.local.outgoing.is_some() {
            self.local_error("Review the pending agent request first.");
            return true;
        }
        if now.steps.is_empty() {
            return false;
        }
        if self
            .chat
            .attachments
            .iter()
            .any(|a| matches!(a, Attachment::Tool(_)))
        {
            self.local_error(
                "Remove manual steps to send to the agent, or remove # tools to run locally.",
            );
            return true;
        }
        self.chat.local.notice = None;
        if let [step] = now.steps.as_slice()
            && matches!(step.op, Op::Speak | Op::Eleven)
        {
            let eleven = step.op == Op::Eleven;
            let request = self.request(words.clone());
            let frame = self
                .chat
                .attachments
                .iter()
                .find_map(Attachment::time)
                .map_or(request.frame, |t| t.frame);
            match self.submit_voice(words, frame, eleven) {
                Ok(plan) => {
                    self.chat.chats.now_mut().steps.clear();
                    self.chat.attachments.clear();
                    self.clear_composer();
                    self.chat.local.notice = Some(format!("Voiceover queued · Plan {plan}"));
                    self.save_chats();
                }
                Err(error) => self.local_error(error),
            }
            return true;
        }
        let mut request = self.request(words);
        request.attachments = std::mem::take(&mut self.chat.attachments);
        let mut range = self.timeline.region.clone();
        let mut at = request.frame;
        if let Some(t) = request.attachments.iter().find_map(Attachment::time) {
            if t.range.is_some() {
                range = t.range.clone();
            }
            if t.ids().next().is_none() {
                at = t.frame
            }
            request.picks.clear();
        } else if let Some(Attachment::Mark(n)) = request
            .attachments
            .iter()
            .find(|a| matches!(a, Attachment::Mark(_)))
        {
            range = n.range.clone();
            at = n.frame;
            request.picks.clear()
        } else if request
            .attachments
            .iter()
            .any(|a| matches!(a, Attachment::Track { .. }))
        {
            request.picks.clear();
        } else if !request.picks.is_empty() || range.is_some() {
            request
                .attachments
                .push(Attachment::Timeline(Box::new(self.timeline_reference())));
            request.picks.clear()
        }
        let notes = now
            .marks
            .iter()
            .filter(|m| !m.resolved)
            .map(|m| format!("{} · {}", crate::timeline::timecode(m.frame, m.fps), m.text))
            .collect();
        self.chat.local.expanded_tools = false;
        let steps = std::mem::take(&mut self.chat.chats.now_mut().steps);
        let draft = Draft {
            steps,
            request,
            project: self.projects.open.clone(),
            at,
            range,
            notes,
        };
        let index = self.chat.chats.now().pending.len();
        self.chat.chats.now_mut().pending.push(draft);
        self.clear_composer();
        self.save_chats();
        if self.chat.local.review.is_none() && !self.chat.is_working() {
            self.review_draft(index)
        }
        true
    }
    pub fn review_draft(&mut self, index: usize) {
        if self.chat.local.review.is_some() {
            return self.local_error("Finish the open review first.");
        }
        self.chat.local.background = false;
        if self.chat.is_working() || self.chat.local.job.is_some() {
            return;
        }
        let Some(draft) = self.chat.chats.now().pending.get(index).cloned() else {
            return;
        };
        if draft.project != self.projects.open {
            return self.local_error("This request belongs to a different project");
        }
        self.pause();
        self.chat.local.notice = None;
        self.chat.local.help = false;
        let doc = self.history.project().clone();
        match local_tools::prepare(&doc, &draft, |id| self.media.is_missing(id)) {
            Ok(plan) => {
                self.chat.local.review = Some(Review {
                    automatic: false,
                    doc,
                    draft,
                    plan,
                    product: None,
                });
            }
            Err(e) => {
                self.restore_draft(index);
                self.local_error(e)
            }
        }
    }
    pub fn restore_draft(&mut self, index: usize) {
        if !self.chat.composer.text.is_empty()
            || !self.chat.attachments.is_empty()
            || !self.chat.chats.now().steps.is_empty()
        {
            return self.local_error("Save or clear the current draft first.");
        }
        let now = self.chat.chats.now_mut();
        if index >= now.pending.len() {
            return;
        }
        let d = now.pending.remove(index);
        now.steps = d.steps;
        self.chat.attachments = d.request.attachments;
        let mut input = TextEdit::new(d.request.words);
        input.focus = input.text.len();
        input.anchor = input.focus;
        input.focused = true;
        self.chat.composer = input;
        self.save_chats();
    }
    pub fn dismiss_review(&mut self, restore: bool) {
        if self.chat.local.job.is_some() {
            self.stop_local();
            return;
        }
        if let Some(review) = self.chat.local.review.take()
            && restore
            && let Some(i) = self
                .chat
                .chats
                .now()
                .pending
                .iter()
                .position(|d| d == &review.draft)
        {
            self.restore_draft(i)
        }
        self.chat.local.background = false;
    }
    pub fn apply_review(&mut self, tx: &mut Tx) {
        self.apply_local(Some(tx))
    }

    pub(crate) fn drive_agent_jobs(&mut self) -> bool {
        if self.chat.is_working() || self.chat.local.job.is_some() || self.is_importing() {
            return false;
        }
        if let Some(review) = &self.chat.local.review {
            if !review.automatic {
                return false;
            }
        } else {
            let Some(draft) = self.chat.local.agent_jobs.pop_front() else {
                return false;
            };
            let doc = self.history.project().clone();
            let plan = match local_tools::prepare(&doc, &draft, |id| self.media.is_missing(id)) {
                Ok(plan) if !plan.export && !plan.jobs.is_empty() => plan,
                Ok(_) => return true,
                Err(e) => {
                    self.local_error(e);
                    return true;
                }
            };
            self.chat.local.review = Some(Review {
                automatic: true,
                doc,
                draft,
                plan,
                product: None,
            });
        }
        if !self.projects.verify_trust_folder() {
            self.chat.local.agent_jobs.clear();
            self.chat.local.review = None;
            self.local_error("The project folder changed. Tool stopped.");
            return true;
        }
        self.apply_local(None);
        true
    }

    fn apply_local(&mut self, tx: Option<&mut Tx>) {
        if self.locked() || self.chat.local.job.is_some() {
            return;
        }
        let Some(mut r) = self.chat.local.review.take() else {
            return;
        };
        if !Arc::ptr_eq(self.history.project(), &r.doc) || self.projects.open != r.draft.project {
            return self.local_error("Project changed. Review the waiting request again.");
        }
        if r.product.is_none() && (!r.plan.jobs.is_empty() || !r.plan.frames.is_empty()) {
            let access = self.chat.choice.access.clone();
            let run = Job::start(&r, self.media.files.clone(), access, self.chat.waker());
            self.chat.local.review = Some(r);
            match run {
                Ok(j) => {
                    self.chat.local.notice = None;
                    self.chat.local.job = Some(j);
                    // Like agent turns, headless snapshots should include completed output.
                    // Native UI always keeps polling without blocking.
                    let start = std::time::Instant::now();
                    while rune::is_headless()
                        && self.chat.local.job.is_some()
                        && start.elapsed() < std::time::Duration::from_secs(15)
                    {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        self.poll_job();
                    }
                }
                Err(e) => {
                    if tx.is_none() {
                        self.chat.local.review = None;
                    }
                    self.local_error(e);
                }
            }
            return;
        }
        if r.product.as_ref().is_some_and(|p| !p.proposal.is_empty())
            && (!self.chat.chats.now().steps.is_empty()
                || !self.chat.attachments.is_empty()
                || !self.chat.composer.text.is_empty())
        {
            self.chat.local.background = true;
            r.automatic = false;
            self.chat.local.review = Some(r);
            return self.local_error("Save the current draft before loading proposed steps.");
        }
        if !r.plan.edits.is_empty() {
            self.edit("Chat tools", std::mem::take(&mut r.plan.edits));
            if Arc::ptr_eq(self.history.project(), &r.doc) {
                return self.local_error("No change applied. Review your parameters.");
            }
            if !r.plan.selection.is_empty() {
                self.timeline.selected = r.plan.selection.iter().cloned().collect();
                self.timeline.show_selected(self.history.project())
            }
        }
        let now = self.chat.chats.now_mut();
        if !r.automatic
            && let Some(i) = now.pending.iter().position(|d| d == &r.draft)
        {
            now.pending.remove(i);
        }
        if r.draft.request.words.is_empty() {
            r.draft.request.words = r
                .draft
                .steps
                .iter()
                .map(Step::name)
                .collect::<Vec<_>>()
                .join(" → ")
        }
        if let Some(product) = r.product {
            if !product.proposal.is_empty()
                && now.steps.is_empty()
                && self.chat.attachments.is_empty()
            {
                self.chat
                    .attachments
                    .clone_from(&r.draft.request.attachments);
                now.steps
                    .extend(product.proposal.iter().copied().map(Step::new))
            }
            if let Some(path) = product.media.clone() {
                self.chat.local.import_sources.push(product.temp.clone());
                self.import(vec![path], crate::importer::Then::Nothing);
            }
            self.chat.local.last_result = Some(product);
        }
        self.chat.chats.now_mut().items.push(Item::Local(
            Message(vec![r.draft.request]),
            r.plan.lines.join("\n"),
        ));
        self.chat.away = false;
        self.chat.local.notice = None;
        self.save_chats();
        if let Some(tx) = tx {
            tx.scroll_to_bottom("messages");
            if r.plan.export {
                self.open_export(tx)
            }
        }
    }
    pub fn stop_local(&mut self) {
        if let Some(job) = &self.chat.local.job {
            job.stop();
            self.local_error("Stopping…")
        }
    }
    /// Goes on with a tool that runs for this project.
    pub fn poll_job(&mut self) -> bool {
        let mut news = false;
        if !self.is_importing() {
            self.chat.local.import_sources.clear();
        }
        if let Some(j) = &self.chat.local.job
            && let Some(result) = j.poll()
        {
            self.chat.local.job = None;
            if result.is_err() {
                self.chat.local.background = false;
            }
            news = true;
            if self.off_screen {
                self.tell(match result {
                    Ok(_) => crate::pages::News::Done,
                    Err(_) => crate::pages::News::Failed,
                });
            }
            match result {
                Ok(product) => {
                    if let Some(r) = &mut self.chat.local.review {
                        match product.integrate(r) {
                            Ok(()) => {
                                r.product = Some(product);
                                self.chat.local.notice = None
                            }
                            Err(e) => {
                                self.chat.local.review = None;
                                self.chat.local.background = false;
                                self.local_error(e)
                            }
                        }
                    }
                }
                Err(e) => {
                    self.chat.local.review = None;
                    self.local_error(e)
                }
            }
        }
        news
    }
    pub fn cancel_outgoing(&mut self) {
        if let Some(mut m) = self.chat.local.outgoing.take() {
            if self.chat.choice.agent == emotion_agent::Agent::Emotion
                && self.chat.composer.text.is_empty()
                && self.chat.attachments.is_empty()
                && let Some(last) = m.0.pop()
            {
                self.chat.composer = rune::TextEdit::new(last.words);
                self.chat.attachments = last.attachments;
            }
            self.chat.chats.now_mut().waiting.splice(..0, m.0);
            self.save_chats();
        }
    }
}
