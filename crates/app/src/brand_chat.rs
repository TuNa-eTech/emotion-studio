//! Tool-free scoped turns. Incoming text can propose a patch, never commit one.
mod changes;
#[cfg(test)]
pub(crate) mod tests;
mod view;
pub(crate) use view::describe;
pub use view::panel;

use crate::brand_edit::Scope;
use emotion_agent::{Agent, Event, Run, Writing};
use emotion_library::brand::Kit;
use emotion_project::Project;
use rune::{Key, KeyEvent, TextEdit, Tx};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeSet, HashMap};
use std::{ops::Range, sync::Arc};

use crate::{
    chat::{Choice, Found},
    studio::Studio,
};
use changes::Plan;
type Result<T> = std::result::Result<T, String>;
const CHANGED: &str = "The kit, target or message changed. Review again.";
#[derive(Default)]
pub struct Chat {
    pub(crate) failed_charge: Option<crate::emotion::Charge>,
    pub(crate) id: String,
    pub(crate) editor: bool,
    pub(crate) choice: Choice,
    pub(crate) unpicked: bool,
    composer: TextEdit,
    goal: Option<&'static str>,
    refs: Vec<String>,
    history: Vec<Exchange>,
    fresh: bool,
    message: String,
    approval: Option<Request>,
    job: Option<Job>,
    proposal: Option<(Request, Plan)>,
}
#[derive(Default, Serialize, Deserialize)]
struct Transcript {
    #[serde(default)]
    draft: String,
    #[serde(default)]
    agent: Option<Agent>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    effort: Option<String>,
    id: String,
    history: Vec<Exchange>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Exchange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge: Option<crate::emotion::Charge>,
    agent: Agent,
    question: String,
    answer: String,
    revision: u64,
    #[serde(default)]
    draft: u64,
    scoped: bool,
}
#[derive(PartialEq)]
struct Target {
    id: String,
    project: Arc<Project>,
    selection: Vec<String>,
    at: u32,
    range: Option<Range<u32>>,
    scope: Scope,
    excluded: BTreeSet<String>,
    check: bool,
}
#[derive(PartialEq)]
struct Request {
    kit: Kit,
    target: Option<Target>,
    context: String,
    agent: Agent,
    model: Option<String>,
    prompt: String,
    question: String,
    refs: Vec<String>,
    audit: bool,
}
struct Job {
    receipt: crate::emotion::Receipt,
    request: Request,
    run: Run,
    _scratch: tempfile::TempDir,
    text: String,
}

impl Job {
    fn poll(&mut self) -> Option<Result<()>> {
        for event in self.run.events() {
            match event {
                Event::Text(part) if self.text.len() + part.len() <= 128 * 1024 => {
                    self.text.push_str(&part)
                }
                Event::Ended(result) => {
                    return Some(result.map_err(|_| {
                        if self.request.agent == Agent::Emotion {
                            "Emotion couldn’t complete the answer. Your draft was kept.".into()
                        } else {
                            "Agent unavailable. Check CLI settings and sign-in.".into()
                        }
                    }));
                }
                Event::Session(_) | Event::Thinking(_) | Event::Context { .. } => {}
                _ => {
                    return Some(Err(
                        "Stopped. Unexpected tool request or oversized reply.".into()
                    ));
                }
            }
        }
        None
    }
}
impl Chat {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub(crate) fn set_brand_refs(&mut self, ids: Vec<String>) {
        self.refs = ids;
        self.message.clear();
    }

    fn stop(&mut self) {
        self.approval = None;
        if self.job.take().is_some() {
            self.message = "Stopped. The draft was kept.".into()
        }
    }
    fn prepare(
        &self,
        kit: &Kit,
        target: Option<Target>,
        context: String,
        model: Option<String>,
    ) -> Result<Request> {
        let agent = self.choice.agent;
        if kit.id != self.id || self.editor != target.is_some() || !Writing::available(agent) {
            return Err(CHANGED.into());
        }
        let question = self.composer.text.trim();
        if question.is_empty() || self.composer.is_composing() {
            return Err("Finish your message first.".into());
        }
        let eligible = |id: &String| target.as_ref().is_none_or(|t| !t.excluded.contains(id));
        // Distinguish exact duplicates locally, without disclosing media or file hashes.
        let mut logos = HashMap::new();
        let items: Vec<_> = kit
            .items
            .iter()
            .filter(|i| eligible(&i.id) && (self.refs.is_empty() || self.refs.contains(&i.id)))
            .map(|i| {
                let same_logo_as = if i.logo.is_empty() {
                    None
                } else {
                    logos.insert(&i.logo, &i.id)
                };
                json!({
                    "id":i.id, "name":i.name, "group":i.group, "role":i.role, "when":i.when,
                    "color":i.color, "size":i.size, "position":i.position, "width":i.width,
                    "term":i.term,"font":!i.font.is_empty(),"note":i.note, "logo":!i.logo.is_empty(), "sameLogoAs": same_logo_as
                })
            })
            .collect();
        if self.editor && items.is_empty() {
            return Err("Choose at least one item for this project.".into());
        }
        if !self.refs.is_empty() && items.len() != self.refs.len() {
            return Err(CHANGED.into());
        }
        let mut recent = Vec::new();
        if !self.fresh
            && self.refs.is_empty()
            && target.as_ref().is_none_or(|t| t.excluded.is_empty())
        {
            for exchange in self.history.iter().rev().take(4) {
                if exchange.agent != agent
                    || exchange.revision != kit.revision
                    || exchange.draft != kit.draft
                    || exchange.scoped
                {
                    break;
                }
                recent.push(json!({"question":exchange.question,"answer":exchange.answer}));
            }
            recent.reverse();
        }
        let audit = self.goal == Some("Check brand") || target.as_ref().is_some_and(|t| t.check);
        let timing = target.as_ref().map(|t| {
            let scope = match t.scope {
                Scope::Selection => "selection",
                Scope::Track(_) => "track",
                Scope::Project => "project",
                Scope::Range => "range",
            };
            json!({
                "selectionCount":t.selection.len(),"playhead":t.at,"range":t.range,
                "fps":t.project.fps,"aspect":t.project.size,"scope":scope,"auditOnly":audit
            })
        });
        let prompt = serde_json::to_string_pretty(&json!({
            "mode":if self.editor{"editor"}else{"draft"},
            "kit":kit.name,"tags":self.refs.is_empty().then_some(&kit.tags),"revision":kit.revision,"items":items,"allItems":self.refs.is_empty(),
            "context":context,"target":timing,"recent":recent,
            "goal":self.goal,"message":question
        }))
        .map_err(|_| "Invalid kit context.")?;
        if prompt.len() > 96 * 1024 {
            return Err("Too much text. Choose fewer references or omit recent chat.".into());
        }
        Ok(Request {
            kit: kit.clone(),
            target,
            context,
            agent,
            model,
            prompt,
            question: question.into(),
            refs: self.refs.clone(),
            audit,
        })
    }
    fn complete(&mut self, r: Request, raw: &str) -> Result<()> {
        let mut visible = r.kit.clone();
        if let Some(t) = &r.target {
            visible.items.retain(|i| !t.excluded.contains(&i.id));
        }
        let plan = changes::parse(raw, &visible, self.editor, &r.refs, r.audit)?;
        let prose = raw.split("```brand").next().unwrap_or_default().trim();
        if prose.is_empty() && plan.is_none() {
            return Err("Empty answer. Your message was kept.".into());
        }
        self.history.push(Exchange {
            charge: None,
            agent: r.agent,
            question: r.question.clone(),
            answer: if prose.is_empty() {
                "Proposal ready for review.".into()
            } else {
                prose.into()
            },
            revision: r.kit.revision,
            draft: r.kit.draft,
            scoped: !r.refs.is_empty()
                || self.fresh
                || r.target.as_ref().is_some_and(|t| !t.excluded.is_empty()),
        });
        if self.history.len() > 24 {
            self.history.remove(0);
        }
        self.proposal = plan.map(|p| (r, p));
        self.composer = TextEdit::default();
        self.goal = None;
        self.refs.clear();
        self.fresh = false;
        self.message.clear();
        Ok(())
    }
}
impl Studio {
    pub fn open_brand_chat(&mut self) {
        let Some(k) = self.brand.kit.as_ref() else {
            return;
        };
        self.brand.show_chat = true;
        let mut chat = Chat {
            id: k.id.clone(),
            editor: self.brand.editor,
            choice: self.chat.choice.clone(),
            unpicked: true,
            ..Default::default()
        };
        if !Writing::available(chat.choice.agent) {
            chat.choice.agent = Agent::Claude;
        }
        if !chat.editor {
            match self.brand_store().read_chat::<Transcript>(&chat.id) {
                Ok(t) if t.id == chat.id || (t.id.is_empty() && t.history.is_empty()) => {
                    chat.unpicked = t.id.is_empty();
                    chat.composer = TextEdit::new(t.draft);
                    if let Some(a) = t.agent.filter(|a| Writing::available(*a)) {
                        chat.choice.agent = a;
                        chat.choice.set_model(t.model);
                        chat.choice.set_effort(t.effort);
                    }
                    chat.history = t.history
                }
                _ => {
                    chat.message = "Conversation unavailable. History will stay unchanged.".into();
                    chat.id.clear();
                }
            }
        }
        self.brand.chat = chat;
        self.default_writing_agent();
    }
    pub fn brand_chat_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if !self.brand.show_chat || event.key != Key::Escape {
            return None;
        }
        // Leave Escape with the IME instead of closing the kit's chat.
        if self.brand.chat.composer.is_composing() {
            return Some(false);
        }
        if self.brand.chat.approval.is_some() || self.brand.chat.job.is_some() {
            self.brand.chat.stop();
            tx.focus("brand-message", false);
            Some(true)
        } else {
            None
        }
    }
    fn brand_target(&self) -> Option<Target> {
        self.brand.editor.then(|| Target {
            id: self.projects.open.clone(),
            project: self.history.project().clone(),
            selection: self.timeline.selected.iter().cloned().collect(),
            at: self.timeline.playhead(),
            range: self.timeline.region.clone(),
            scope: self.brand.scope.clone(),
            excluded: self.brand.excluded.clone(),
            check: self.brand.check,
        })
    }
    fn brand_message(&self) -> Result<Request> {
        let chat = &self.brand.chat;
        let choice = &chat.choice;
        let model = match self.chat.found(choice.agent) {
            Some(Found::Ready(ready)) => choice.model(ready).and_then(|m| m.id.clone()),
            _ => choice.saved_model().map(str::to_owned),
        };
        chat.prepare(
            self.brand.kit.as_ref().ok_or(CHANGED)?,
            self.brand_target(),
            self.brand.context.text.clone(),
            model,
        )
    }
    fn current_brand_message(&mut self, r: &Request) -> bool {
        if r.target.is_some() && !self.projects.verify_trust_folder() {
            return false;
        }
        if !self.brand.show_chat
            || self.brand.kit.as_ref() != Some(&r.kit)
            || self.brand_target() != r.target
            || self.brand.context.text != r.context
        {
            return false;
        }
        let store = self.brand_store();
        let saved = if r.target.is_some() {
            store.version(&r.kit.pin())
        } else {
            store.draft(&r.kit.id)
        };
        saved.as_ref() == Ok(&r.kit)
    }
    fn review_brand_message(&mut self) {
        self.brand.chat.failed_charge = None;
        let c = &self.brand.chat;
        if c.approval.is_some() || c.job.is_some() || c.proposal.is_some() {
            return;
        }
        if c.composer.is_composing() {
            return;
        }
        if c.composer.text.trim().starts_with('/') {
            let cmd = c.composer.text.trim().to_owned();
            self.brand_run(|s| {
                s.brand_manage(&cmd)?;
                s.brand.chat.composer = Default::default();
                Ok(())
            });
            return;
        }
        match self.brand_message() {
            Ok(r) => {
                if !matches!(self.chat.found(r.agent), Some(Found::Ready(_))) {
                    self.chat.look_again(r.agent)
                }
                self.brand.chat.message.clear();
                self.brand.chat.approval = Some(r);
            }
            Err(e) => self.brand.chat.message = e,
        }
    }
    fn send_brand_message(&mut self) {
        let Some(r) = self.brand.chat.approval.take() else {
            return;
        };
        if !matches!(self.chat.found(r.agent), Some(Found::Ready(_)))
            || self.brand_message().as_ref() != Ok(&r)
            || !self.current_brand_message(&r)
        {
            self.brand.chat.message = CHANGED.into();
            return;
        }
        let Ok(scratch) = tempfile::tempdir() else {
            self.brand.chat.message = "Cannot prepare an isolated folder.".into();
            return;
        };

        let writing = Writing {
            agent: r.agent,
            model: r.model.clone(),
            prompt: r.prompt.clone(),
            rules: changes::RULES,
        };
        if r.agent == Agent::Emotion && !self.save_brand_draft() {
            return;
        }
        let (run, receipt) = match self.run_writing_chat(
            writing,
            emotion_harness::wire::Feature::Brand,
            scratch.path(),
        ) {
            Ok(pair) => pair,
            Err(e) => {
                self.brand.chat.message = e;
                return;
            }
        };
        self.brand.chat.job = Some(Job {
            request: r,
            run,
            receipt,
            _scratch: scratch,
            text: String::new(),
        });
        self.wait_for_writing();
    }
    pub(crate) fn settle_brand(&mut self, id: &str, bill: Option<&emotion_harness::wire::Turn>) {
        if let Some(cost) = self
            .brand
            .chat
            .failed_charge
            .as_mut()
            .filter(|c| c.id == id)
        {
            cost.update(bill);
        }
        if let Some(charge) = self
            .brand
            .chat
            .history
            .iter_mut()
            .filter_map(|i| i.charge.as_mut())
            .find(|c| c.id == id)
        {
            charge.update(bill);
            self.save_brand_draft();
        }
    }
    fn save_brand_draft(&mut self) -> bool {
        let chat = &self.brand.chat;
        if chat.editor {
            return true;
        }
        if let Err(e) = self.brand_store().write_chat(
            &chat.id,
            &Transcript {
                id: chat.id.clone(),
                history: chat.history.clone(),
                draft: chat.composer.text.clone(),
                agent: Some(chat.choice.agent),
                effort: chat.choice.saved_effort(),
                model: chat.choice.saved_model().map(str::to_string),
            },
        ) {
            self.brand.chat.message = e;
            return false;
        }
        true
    }

    pub fn poll_brand_chat(&mut self) -> bool {
        let Some(job) = self.brand.chat.job.as_mut() else {
            return false;
        };
        let Some(result) = job.poll() else {
            return false;
        };
        let job = self.brand.chat.job.take().expect("running brand turn");
        let receipt = self.writing_receipt(job.receipt);
        let mut charge = None;
        let result = receipt
            .and_then(|cost| {
                charge = cost;
                result
            })
            .and_then(|()| {
                if !self.current_brand_message(&job.request) {
                    return Err(CHANGED.into());
                }
                self.brand.chat.complete(job.request, &job.text)?;
                if let Some(last) = self.brand.chat.history.last_mut() {
                    last.charge = charge.take();
                }
                self.save_brand_draft();
                Ok(())
            });
        if let Err(e) = result {
            self.brand.chat.failed_charge = charge;
            self.brand.chat.message = e
        }
        true
    }
    fn use_brand_proposal(&mut self) {
        let Some((r, p)) = self.brand.chat.proposal.take() else {
            return;
        };
        if !self.current_brand_message(&r) {
            self.brand.chat.message = CHANGED.into();
            return;
        }
        let res = match &p {
            Plan::Items(changes) => {
                changes::merge(&r.kit, changes).and_then(|next| self.accept_brand_draft(next))
            }
            Plan::Editor(e) => self.propose_brand_edit(
                e.ids.clone(),
                crate::brand::Options {
                    color: e.color,
                    size: e.size,
                    position: e.position,
                    logo: e.logo,
                    font: e.font,
                    term: e.term,
                },
                e.check,
            ),
        };
        match res {
            Ok(()) => {
                self.brand.chat.message = if self.brand.editor {
                    "Review the timeline changes."
                } else {
                    "Updated the draft. Save a version when ready."
                }
                .into()
            }
            Err(e) => {
                self.brand.chat.message = e;
                self.brand.chat.proposal = Some((r, p))
            }
        }
    }
}
