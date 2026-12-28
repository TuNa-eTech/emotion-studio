//! Creative DNA conversations are isolated from editor conversations. Each send
//! starts a fresh text-only session in an empty directory with one approved payload.
mod changes;
#[cfg(test)]
pub(crate) mod tests;

use emotion_agent::{Agent, Event, Failure, Run, Writing};
use emotion_library::dna::{Context, Profile, Store, resolve};
use rune::{Key, KeyEvent, TextEdit, Tx};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::chat::{Choice, Found};
use crate::dna::Proposal;
use crate::studio::Studio;

pub const GOALS: [&str; 5] = [
    "Refine style",
    "Find conflicts",
    "Compare references",
    "Create variants",
    "Try a brief",
];
const MAX_PROMPT: usize = 96 * 1024;
const MAX_REPLY: usize = 128 * 1024;
const HISTORY_LIMIT: usize = 40;

#[derive(Default)]
pub struct Chat {
    pub(crate) failed_charge: Option<crate::emotion::Charge>,
    pub(crate) id: String,
    pub choice: Choice,
    pub(crate) unpicked: bool,
    pub composer: TextEdit,
    pub goal: Option<&'static str>,
    pub sources: Vec<String>,
    pub fresh: bool,
    pub history: Vec<Exchange>,
    pub approval: Option<Request>,
    pub details: bool,
    pub message: String,
    pub job: Option<Job>,
    pub clear_confirm: bool,
    pub expanded: bool,
    read_failed: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    id: String,
    agent: Agent,
    model: Option<String>,
    #[serde(default)]
    effort: Option<String>,
    draft: String,
    exchanges: Vec<Exchange>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Exchange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge: Option<crate::emotion::Charge>,
    pub agent: Agent,
    scope: Option<String>,
    references: Vec<String>,
    pub question: String,
    raw: String,
    pub variants: Vec<bool>,
    #[serde(default)]
    fresh: bool,
    draft: u64,
    revision: u64,
}

impl Exchange {
    pub fn answer(&self) -> &str {
        let answer = changes::visible(&self.raw);
        if answer.is_empty() {
            "Proposed changes ready for review."
        } else {
            answer
        }
    }

    pub fn current(&self, profile: &Profile) -> bool {
        self.draft == profile.draft && self.revision == profile.revision
    }

    // Persist bounded deltas only. A saved transcript cannot directly replace
    // a document or grant itself broader actions on reload.
    fn recover(&self, profile: &Profile, index: usize) -> Result<Proposal, String> {
        if !self.current(profile) {
            return Err("This draft changed. Ask for a new proposal.".into());
        }
        changes::parse(&self.raw, profile, self.scope.as_deref(), &self.references)?
            .into_iter()
            .nth(index)
            .ok_or_else(|| "No matching proposal.".into())
    }
}

/// The profile and draft counters never come from model output.
#[derive(Clone, PartialEq)]
pub struct Request {
    before: Profile,
    pub agent: Agent,
    pub model: Option<String>,
    trial: bool,
    pub prompt: String,
    pub question: String,
    scope: Option<String>,
    references: Vec<String>,
}

pub struct Job {
    receipt: crate::emotion::Receipt,
    pub request: Request,
    run: Run,
    _scratch: tempfile::TempDir,
    text: String,
}

impl Job {
    pub fn progress(&self) -> &str {
        changes::visible(&self.text)
    }

    fn poll(&mut self) -> Option<Result<(), &'static str>> {
        for event in self.run.events() {
            match event {
                Event::Text(part) => {
                    if self.text.len() + part.len() > MAX_REPLY {
                        return Some(Err("The answer was too long. Try a smaller change."));
                    }
                    self.text.push_str(&part);
                }
                Event::Ended(result) => {
                    // Never display CLI diagnostics containing environment or account data.
                    return Some(result.map_err(|err| match err {
                        _ if self.request.agent==Agent::Emotion => "Emotion couldn’t complete the answer. Your draft was kept.",
                        Failure::SignedOut => "Sign in to this agent before trying again.",
                        Failure::Stopped => "Stopped.",
                        _ => "The agent failed. Check its installation and account before sending again.",
                    }));
                }
                Event::Started(_) | Event::Finished { .. } | Event::Asks(_) => {
                    return Some(Err(
                        "Stopped because a tool was requested in a text-only chat.",
                    ));
                }
                // Never resume CLI sessions or retain private reasoning.
                Event::Session(_) | Event::Thinking(_) | Event::Context { .. } => {}
            }
        }
        None
    }
}

impl Chat {
    fn read(store: &Store, id: &str, mut choice: Choice) -> Self {
        if !Writing::available(choice.agent) {
            choice.agent = Agent::Claude;
        }
        match store.read_chat::<File>(id) {
            Ok(file) if file.id == id => Self {
                id: id.into(),
                choice: {
                    let mut selected = Choice::default();
                    if Writing::available(file.agent) {
                        selected.agent = file.agent;
                        selected.set_model(file.model);
                        selected.set_effort(file.effort);
                    }
                    selected
                },
                composer: TextEdit::new(file.draft),
                history: file.exchanges,
                ..Self::default()
            },
            Ok(file) if file.id.is_empty() => Self {
                unpicked: true,
                id: id.into(),
                choice,
                ..Self::default()
            },
            _ => Self {
                id: id.into(),
                choice,
                read_failed: true,
                message: "Unable to load this conversation. The original file is unchanged.".into(),
                ..Self::default()
            },
        }
    }

    pub(crate) fn save(&mut self, store: &Store) -> bool {
        if self.id.is_empty() || self.read_failed {
            return true;
        }
        let file = File {
            id: self.id.clone(),
            agent: self.choice.agent,
            effort: self.choice.saved_effort(),
            model: self.choice.saved_model().map(str::to_string),
            draft: self.composer.text.clone(),
            exchanges: self.history.clone(),
        };
        if let Err(e) = store.write_chat(&self.id, &file) {
            self.message = format!("Could not save this conversation. {e}");
            return false;
        }
        true
    }

    pub fn blocked(&self) -> bool {
        self.read_failed || self.job.is_some() || self.approval.is_some()
    }

    pub fn set_agent(&mut self, agent: Agent) {
        self.unpicked = false;
        if !self.blocked() && self.choice.agent != agent && Writing::available(agent) {
            self.choice.agent = agent;
            self.fresh = true;
            self.message.clear();
        }
    }

    /// A user can interrupt at any point. Dropping Run cancels the process
    /// group and discards unread events, including an already buffered result.
    pub fn stop(&mut self) {
        if self.job.take().is_some() {
            self.message = "Stopped. The draft and message were kept.".into();
        }
        self.approval = None;
        self.details = false;
    }

    fn prepare(
        &self,
        current: &Profile,
        group: Option<&str>,
        context: &Context,
        sources: &[String],
        model: Option<String>,
    ) -> Result<Request, String> {
        let agent = self.choice.agent;
        if current.id != self.id || self.read_failed || !Writing::available(agent) {
            return Err("Choose a text-only agent and reopen this DNA.".into());
        }
        let question = self.composer.text.trim();
        if question.is_empty() || self.composer.is_composing() {
            return Err("Finish your message before sending.".into());
        }
        if self.sources.iter().any(|item| !sources.contains(item)) {
            return Err("A reference changed. Choose references again.".into());
        }
        if self.goal == Some("Create variants") && (current.revision == 0 || group.is_some()) {
            return Err("Save a version first and choose All groups to create variants.".into());
        }
        if self.goal == Some("Compare references") && self.sources.len() < 2 {
            return Err("Choose at least two observations with @ to compare.".into());
        }
        let mut groups = if let Some(id) = group {
            vec![
                current
                    .groups
                    .iter()
                    .find(|g| g.id == id)
                    .ok_or("Choose a current group.")?
                    .clone(),
            ]
        } else {
            current.groups.clone()
        };
        for g in &mut groups {
            for rule in &mut g.rules {
                // Source observations must be explicitly selected for each send.
                rule.source.clear();
            }
        }
        let trial = self.goal == Some("Try a brief");
        let preview = trial.then(|| {
            let result = resolve(
                &Profile {
                    groups: groups.clone(),
                    language: current.language.clone(),
                    ..Default::default()
                },
                context,
            );
            json!({
                "matchedIds":result.matched.into_iter().map(|rule|rule.id).collect::<Vec<_>>(),
                "needsContext":result.missing, "conflicts":result.conflicts
            })
        });
        let mut history = Vec::new();
        if !self.fresh {
            for item in self.history.iter().rev().take(4) {
                if item.agent != agent
                    || item.scope.as_deref() != group
                    || !item.references.is_empty()
                {
                    break;
                }
                history.push(json!({"user":item.question,"answer":item.answer()}));
                if item.fresh {
                    break;
                }
            }
            history.reverse();
        }
        let payload = json!({
            "profile": {"name":current.name, "language":current.language, "groups":groups, "published":current.revision>0},
            "groupScope":group, "context":context, "trial":preview, "references":self.sources,
            "recent":history, "goal":self.goal, "message":question,
        });
        let prompt = serde_json::to_string_pretty(&payload)
            .map_err(|_| "Could not prepare the DNA context.")?;
        if prompt.len() > MAX_PROMPT {
            return Err(
                "Too much context. Choose one group, omit history or reduce references.".into(),
            );
        }
        Ok(Request {
            before: current.clone(),
            trial,
            agent,
            model,
            prompt,
            question: question.into(),
            scope: group.map(str::to_string),
            references: self.sources.clone(),
        })
    }

    fn complete(
        &mut self,
        request: Request,
        raw: &str,
        current: Option<&Profile>,
        sources: &[String],
    ) -> Result<Option<Proposal>, String> {
        if current != Some(&request.before)
            || request.before.id != self.id
            || request.references.iter().any(|r| !sources.contains(r))
        {
            return Err(
                "The DNA or references changed. Review the current draft before asking again."
                    .into(),
            );
        }
        let proposals = changes::parse(
            raw,
            &request.before,
            request.scope.as_deref(),
            &request.references,
        )?;
        if request.trial && !proposals.is_empty() {
            return Err(
                "This is a read-only trial. Choose Refine style to suggest changes.".into(),
            );
        }
        let variants = proposals.iter().map(|p| p.variant).collect();
        let first = proposals.into_iter().next();
        let item = Exchange {
            charge: None,
            agent: request.agent,
            scope: request.scope,
            references: request.references,
            question: request.question,
            raw: raw.to_string(),
            fresh: self.fresh,
            variants,
            draft: request.before.draft,
            revision: request.before.revision,
        };
        if self.composer.text.trim() == item.question {
            self.composer = TextEdit::default();
        }
        self.history.push(item);
        if self.history.len() > HISTORY_LIMIT {
            self.history.remove(0);
        }
        self.goal = None;
        self.sources.clear();
        self.fresh = false;
        self.message.clear();
        Ok(first)
    }
}

impl Studio {
    pub fn close_dna_chat(&mut self) {
        self.dna_chat.stop();
        self.dna_chat.save(&self.dna_store());
    }

    pub fn reset_dna_chat(&mut self) {
        self.close_dna_chat();
        self.dna_chat = match &self.dna.current {
            Some(p) => Chat::read(&self.dna_store(), &p.id, self.chat.choice.clone()),
            None => Chat::default(),
        };
        self.default_writing_agent();
    }

    pub fn dna_chat_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.key != Key::Escape || self.dna_chat.composer.is_composing() {
            return false;
        }
        if self.dna_chat.approval.is_some() || self.dna_chat.clear_confirm {
            self.dna_chat.clear_confirm = false;
            self.dna_chat.approval = None;
            self.dna_chat.details = false;
            tx.focus("dna-message", false);
            return true;
        }
        false
    }

    fn draft_message(&self) -> Result<Request, String> {
        let choice = &self.dna_chat.choice;
        let model = match self.chat.found(choice.agent) {
            Some(Found::Ready(ready)) => choice.model(ready).and_then(|m| m.id.clone()),
            _ => choice.saved_model().map(str::to_string),
        };
        self.dna_chat.prepare(
            self.dna.current.as_ref().ok_or("Open a DNA first.")?,
            self.dna.selected.as_deref(),
            &self.dna.context,
            &self.dna.sources,
            model,
        )
    }

    pub fn review_dna_message(&mut self) {
        self.dna_chat.failed_charge = None;
        if self.dna_chat.blocked() {
            return;
        }
        if self.dna.proposal.is_some() {
            self.dna_chat.message = "Review or discard the pending changes first.".into();
            return;
        }
        match self.draft_message() {
            Ok(request) => {
                if !matches!(self.chat.found(request.agent), Some(Found::Ready(_))) {
                    self.chat.look_again(request.agent);
                }
                self.dna_chat.approval = Some(request);
                self.dna_chat.details = false;
                self.dna_chat.message.clear();
                self.dna_chat.clear_confirm = false;
            }
            Err(e) => self.dna_chat.message = e,
        }
    }

    pub fn send_dna_message(&mut self) {
        let Some(approved) = self.dna_chat.approval.take() else {
            return;
        };
        if self.dna_chat.job.is_some()
            || self.dna.proposal.is_some()
            || !matches!(self.chat.found(approved.agent), Some(Found::Ready(_)))
            || self.draft_message().as_ref() != Ok(&approved)
            || self.dna_store().load(&approved.before.id).as_ref() != Ok(&approved.before)
        {
            self.dna_chat.message =
                "The agent or context changed. Review the message again.".into();
            return;
        }
        let Ok(scratch) = tempfile::tempdir() else {
            self.dna_chat.message = "Unable to create an isolated working folder.".into();
            return;
        };

        let writing = Writing {
            agent: approved.agent,
            model: approved.model.clone(),
            prompt: approved.prompt.clone(),
            rules: changes::RULES,
        };
        if approved.agent == Agent::Emotion && !self.save_dna_draft() {
            return;
        }
        let (run, receipt) = match self.run_writing_chat(
            writing,
            emotion_harness::wire::Feature::Dna,
            scratch.path(),
        ) {
            Ok(pair) => pair,
            Err(e) => {
                self.dna_chat.message = e;
                return;
            }
        };
        self.dna_chat.job = Some(Job {
            request: approved,
            run,
            receipt,
            _scratch: scratch,
            text: String::new(),
        });
        self.dna_chat.save(&self.dna_store());
        self.wait_for_writing();
    }
    pub(crate) fn settle_dna(&mut self, id: &str, bill: Option<&emotion_harness::wire::Turn>) {
        if let Some(cost) = self.dna_chat.failed_charge.as_mut().filter(|c| c.id == id) {
            cost.update(bill);
        }
        if let Some(charge) = self
            .dna_chat
            .history
            .iter_mut()
            .filter_map(|i| i.charge.as_mut())
            .find(|c| c.id == id)
        {
            charge.update(bill);
            self.save_dna_draft();
        }
    }
    fn save_dna_draft(&mut self) -> bool {
        self.dna_chat.save(&self.dna_store())
    }

    pub fn poll_dna_chat(&mut self) -> bool {
        let Some(job) = self.dna_chat.job.as_mut() else {
            return false;
        };
        let size = job.text.len();
        let Some(result) = job.poll() else {
            return size != job.text.len();
        };
        let job = self.dna_chat.job.take().expect("polled the running turn");
        let receipt = self.writing_receipt(job.receipt);
        let mut charge = None;
        let result = receipt
            .and_then(|cost| {
                charge = cost;
                result.map_err(str::to_string)
            })
            .and_then(|()| {
                self.dna_chat.complete(
                    job.request,
                    &job.text,
                    self.dna.current.as_ref(),
                    &self.dna.sources,
                )
            });
        if result.is_ok()
            && let Some(last) = self.dna_chat.history.last_mut()
        {
            last.charge = charge.take();
        }
        match result {
            Ok(Some(proposal)) if self.dna.proposal.is_none() => self.dna_propose(proposal),
            Ok(Some(_)) => {
                self.dna_chat.message =
                    "Open the suggestion in chat after the current review.".into()
            }
            Ok(None) => {}
            Err(error) => {
                self.dna_chat.failed_charge = charge;
                self.dna_chat.message = error
            }
        }
        self.dna_chat.save(&self.dna_store());
        true
    }

    pub fn recover_dna_change(&mut self, index: usize, variant: usize) {
        let Some(profile) = &self.dna.current else {
            return;
        };
        let Some(item) = self.dna_chat.history.get(index) else {
            return;
        };
        if self.dna_chat.blocked() || self.dna_chat.id != profile.id {
            return;
        }
        match item.recover(profile, variant) {
            Ok(proposal) => self.dna_propose(proposal),
            Err(e) => self.dna_chat.message = e,
        }
    }

    pub fn clear_dna_history(&mut self) {
        if !self.dna_chat.blocked() && self.dna_chat.clear_confirm {
            self.dna_chat.history.clear();
            self.dna_chat.clear_confirm = false;
            self.dna_chat.save(&self.dna_store());
        }
    }
}
