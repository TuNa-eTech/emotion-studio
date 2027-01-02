//! Conversations with agents: what was said, what is being said, and which agent says it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Instant;

use crate::chat_local::{Local, Options};
use emotion_agent::{Agent, Ask, Missing, Model, Ready, Run, Step, Tools};
use emotion_project::Project;
use rune::{TextEdit, Waker};
use serde::{Deserialize, Serialize};

use crate::replies::{Outcome, Replies, may_bill, plain};
use crate::request::{Message, Request};
use crate::watch::Watcher;

/// Where to look for agents instead of where the person's terminal does, for tests.
const PATH: &str = "EMOTION_STUDIO_AGENTS";
/// How much of an older conversation an agent that was not part of it gets to read.
const CATCH_UP: usize = 16_000;
/// How much of what a failed step said is kept.
const OUTPUT: usize = 2_000;

mod persistence;
pub use persistence::Chats;
use persistence::Entry;

impl Chats {
    pub(crate) fn index(&self) -> usize {
        self.open
    }
    pub(crate) fn slot(&self, index: usize) -> Option<&Conversation> {
        self.all.get(index)?.known()
    }
    pub(crate) fn slot_mut(&mut self, index: usize) -> Option<&mut Conversation> {
        match self.all.get_mut(index)? {
            Entry::Known(c) => Some(c),
            _ => None,
        }
    }
    pub fn settle(&mut self, id: &str, bill: Option<&emotion_harness::wire::Turn>) {
        for entry in &mut self.all {
            if let Entry::Known(chat) = entry {
                for c in chat
                    .outcomes
                    .iter_mut()
                    .filter_map(|o| o.charge.as_mut())
                    .filter(|c| c.id == id)
                {
                    c.confirming = false;
                    if let Some(bill) = bill {
                        c.amount = bill.charged_credits;
                        c.estimated = bill.estimated;
                    }
                }
            }
        }
    }
    pub fn now(&self) -> &Conversation {
        self.all[self.open].known().expect("open chat")
    }

    pub fn now_mut(&mut self) -> &mut Conversation {
        let Entry::Known(chat) = &mut self.all[self.open] else {
            unreachable!("open chat")
        };
        chat
    }

    /// Titles with their place, the newest first. Empty ones are left out.
    pub fn titles(&self) -> Vec<(usize, String)> {
        let titles = self.all.iter().enumerate().rev();
        titles
            .filter_map(|(index, chat)| Some((index, chat.known()?.title()?)))
            .collect()
    }

    pub fn is_open(&self, index: usize) -> bool {
        self.open == index
    }

    pub fn open(&mut self, index: usize) {
        if matches!(self.all.get(index), Some(Entry::Known(_))) {
            self.open = index;
        }
    }

    pub fn fork(&mut self) {
        let mut next = self.now().clone();
        next.sessions.clear();
        next.pending.clear();
        next.waiting.clear();
        next.branch = true;
        self.open = self.all.len();
        self.all.push(Entry::Known(Box::new(next)));
    }

    /// Starts an empty conversation, or goes to the one there is.
    pub fn start(&mut self) {
        let empty = self.all.iter().position(|entry| {
            let Some(chat) = entry.known() else {
                return false;
            };
            chat.items.is_empty()
                && chat.dna_draft.is_none()
                && !chat.skip_dna
                && chat.steps.is_empty()
                && chat.pending.is_empty()
                && chat.waiting.is_empty()
                && chat.marks.is_empty()
                && chat.typed.is_empty()
                && chat.draft.is_empty()
        });
        self.open = empty.unwrap_or(self.all.len());
        if empty.is_none() {
            self.all.push(Entry::default());
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Conversation {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub interrupted: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub continued: BTreeSet<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dna_draft: Option<emotion_library::dna::Selection>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_dna: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<crate::local_tools::Step>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending: Vec<crate::chat_local::Draft>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact: Option<(usize, String)>,
    #[serde(default)]
    pub branch: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<Request>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<crate::annotation::Annotation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub draft: Vec<crate::request::Attachment>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub typed: String,
    #[serde(default)]
    pub next_number: u32,
    pub items: Vec<Item>,
    /// How the turns ended that came to an end here. Older conversations have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outcomes: Vec<Outcome>,
    /// How each agent that took part goes on.
    sessions: BTreeMap<Agent, Session>,
    #[serde(flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Item {
    You(Message),
    /// Kept on this device, never included in an agent's catch-up.
    Local(Message, String),
    /// Markdown.
    Agent(Agent, String),
    Thought(String),
    Step(Step, State),
    Note(Note),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum State {
    Going,
    Done,
    /// With what it said.
    Failed(String),
}

/// What the app itself says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Note {
    /// The turn changed the project.
    Changed,
    /// It brought fonts into the project, such as "Playfair Display (Regular, Bold)".
    Fonts(String),
    /// These texts left the font of their brand kit.
    Released(String),
    Stopped,
    Interrupted,
    /// The document was wrong, so the agent was asked to fix it.
    Fixing,
    /// It stayed wrong, and the last good one was kept.
    Broken(String),
    SignedOut(Agent),
    /// Something the agent may not do ended its turn.
    Refused(String),
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    /// How many items the agent knows.
    seen: usize,
    /// How much of its memory is used, and how much there is.
    pub tokens: u64,
    pub of: Option<u64>,
}

impl Conversation {
    /// The first thing that was asked.
    fn title(&self) -> Option<String> {
        let first = self
            .items
            .iter()
            .find_map(|item| match item {
                Item::You(message) | Item::Local(message, _) => Some(message.line()),
                _ => None,
            })
            .or_else(|| {
                (!self.steps.is_empty()
                    || self.dna_draft.is_some()
                    || self.skip_dna
                    || !self.pending.is_empty()
                    || !self.waiting.is_empty()
                    || !self.marks.is_empty()
                    || !self.draft.is_empty()
                    || !self.typed.is_empty())
                .then(|| {
                    format!(
                        "Draft · {}",
                        if self.typed.is_empty() {
                            self.marks
                                .first()
                                .map(|m| m.title())
                                .unwrap_or_else(|| "Attachments".into())
                        } else {
                            self.typed.clone()
                        }
                    )
                })
            })?;
        let line = first.as_str();
        let short: String = line.chars().take(48).collect();
        if self.branch {
            return Some(format!("Branch · {short}"));
        }
        Some(match short.len() < line.len() {
            true => format!("{}…", short.trim_end()),
            false => short,
        })
    }

    pub fn session(&self, agent: Agent) -> Option<&Session> {
        self.sessions.get(&agent)
    }

    pub fn session_mut(&mut self, agent: Agent) -> &mut Session {
        self.sessions.entry(agent).or_default()
    }

    pub fn forget_session(&mut self, agent: Agent) {
        self.sessions.remove(&agent);
    }

    /// The agent has read everything so far.
    pub fn is_up_to_date(&mut self, agent: Agent) {
        let seen = self.items.len();
        if let Some(session) = self.sessions.get_mut(&agent) {
            session.seen = seen;
        }
    }

    /// A local summary is never inserted into an agent's context.
    pub fn digest(&self, until: usize) -> String {
        let mut lines = self
            .items
            .iter()
            .take(until)
            .rev()
            .filter_map(|item| match item {
                Item::Local(m, r) => Some(format!("{} · {}", m.told(), r)),
                Item::You(m) => Some(m.told()),
                Item::Agent(_, s) => Some(s.clone()),
                _ => None,
            })
            .take(6)
            .map(|s| s.chars().take(320).collect::<String>())
            .collect::<Vec<_>>();
        lines.reverse();
        let notes = self.marks.iter().filter(|m| !m.resolved).count();
        format!(
            "{until} messages · {notes} open notes · {} waiting\n\n{}",
            self.pending.len() + self.waiting.len(),
            lines.join("\n\n")
        )
    }

    pub fn last_dna(&self) -> Option<&crate::dna_editor::Brief> {
        self.items
            .iter()
            .rev()
            .find_map(|item| match item {
                Item::You(m) => Some(m.dna()),
                _ => None,
            })
            .flatten()
    }

    /// A CLI session remembers earlier instructions even if we omit them from a prompt.
    pub fn begin_scope(&mut self, next: &Message) {
        if next.dna() != self.last_dna() {
            self.sessions.clear();
        }
    }

    // Drop replies, too. They can quote, interpret or amplify the selected style.
    fn shareable(&self, until: usize) -> impl Iterator<Item = (usize, &Item)> {
        let mut scoped = false;
        self.items
            .iter()
            .take(until)
            .enumerate()
            .filter(move |(_, item)| {
                if let Item::You(m) = item {
                    scoped = m.dna().is_some();
                }
                !scoped
            })
    }

    pub fn compact(&mut self) {
        let items = self.shareable(self.items.len()).collect::<Vec<_>>();
        let mut lines = items
            .into_iter()
            .rev()
            .filter_map(|(_, item)| match item {
                Item::You(m) => Some(format!("Request: {}", m.told())),
                Item::Agent(_, s) => Some(format!("Result: {s}")),
                // Private notes and local tool results stay private.
                _ => None,
            })
            .take(6)
            .map(|s| s.chars().take(320).collect::<String>())
            .collect::<Vec<_>>();
        lines.reverse();
        self.compact = Some((self.items.len(), lines.join("\n")));
        self.sessions.clear();
    }

    pub fn catch_up(&self, agent: Agent, until: usize) -> Option<String> {
        let seen = self.session(agent).map_or(0, |session| session.seen);
        let (offset, summary) = self
            .compact
            .as_ref()
            .filter(|(i, _)| *i > seen && *i <= until)
            .map_or((seen, ""), |(i, s)| (*i, s.as_str()));
        let items = self.shareable(until).filter(|(i, _)| *i >= offset);
        let said: Vec<String> = items
            .filter_map(|(_, item)| match item {
                Item::You(message) => Some(message.told()),
                Item::Agent(_, text) => Some(format!("Assistant: {text}")),
                _ => None,
            })
            .collect();
        let said = std::iter::once(summary)
            .chain(said.iter().map(String::as_str))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        let mut from = said.len().saturating_sub(CATCH_UP);
        while !said.is_char_boundary(from) {
            from += 1;
        }
        (!said.is_empty()).then(|| said[from..].into())
    }

    /// Adds words to the answer, or starts one.
    pub fn say(&mut self, agent: Agent, words: &str) {
        match self.items.last_mut() {
            Some(Item::Agent(by, text)) if *by == agent => text.push_str(words),
            _ if words.trim().is_empty() => {}
            _ => self
                .items
                .push(Item::Agent(agent, words.trim_start().into())),
        }
    }

    pub fn think(&mut self, words: &str) {
        match self.items.last_mut() {
            Some(Item::Thought(text)) => text.push_str(words),
            _ if words.trim().is_empty() => {}
            _ => self.items.push(Item::Thought(words.trim_start().into())),
        }
    }

    /// Starts a step. Some agents tell about the same one twice.
    pub fn begin_step(&mut self, step: Step) {
        let known = self.items.iter_mut().rev().find_map(|item| match item {
            Item::Step(known, State::Going) if known.id == step.id => Some(known),
            _ => None,
        });
        match known {
            Some(known) => *known = step,
            None => self.items.push(Item::Step(step, State::Going)),
        }
    }

    pub fn end_step(&mut self, id: &str, error: Option<String>) {
        let going = self.items.iter_mut().rev().find_map(|item| match item {
            Item::Step(step, state @ State::Going) if step.id == id => Some(state),
            _ => None,
        });
        if let Some(state) = going {
            *state = match error {
                Some(error) => State::Failed(error.chars().take(OUTPUT).collect()),
                None => State::Done,
            };
        }
    }

    /// Nothing goes on after a turn.
    pub fn end_steps(&mut self) {
        for item in &mut self.items {
            if let Item::Step(_, state @ State::Going) = item {
                *state = State::Done;
            }
        }
    }

    /// The items in groups: what an agent did between two answers is one.
    pub fn groups(&self) -> Vec<std::ops::Range<usize>> {
        let is_work = |item: &Item| matches!(item, Item::Thought(_) | Item::Step(..));
        let mut groups: Vec<std::ops::Range<usize>> = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            match groups.last_mut() {
                Some(last) if is_work(item) && is_work(&self.items[last.start]) => {
                    last.end = index + 1;
                }
                _ => groups.push(index..index + 1),
            }
        }
        groups
    }

    /// The turns that are over, each from the message that asked for it. `asked` is the message
    /// an agent works on now.
    pub fn turns(&self, asked: Option<usize>) -> Vec<std::ops::Range<usize>> {
        let ends = asked.unwrap_or(self.items.len()).min(self.items.len());
        let mut turns: Vec<std::ops::Range<usize>> = Vec::new();
        for (index, item) in self.items.iter().enumerate().take(ends) {
            // An answer to an agent's question belongs to the turn that asked it.
            let inside = |o: &Outcome| o.items.start < index && index < o.items.end;
            match item {
                Item::You(_) if !self.outcomes.iter().any(inside) => turns.push(index..index + 1),
                Item::Local(..) => {}
                _ => {
                    if let Some(turn) = turns.last_mut().filter(|t| t.end == index) {
                        turn.end = index + 1;
                    }
                }
            }
        }
        turns
    }

    pub fn outcome(&self, turn: &std::ops::Range<usize>) -> Option<&Outcome> {
        self.outcomes.iter().find(|o| o.items == *turn)
    }

    /// Everything an agent said in a turn, to paste elsewhere.
    pub fn answer(&self, turn: std::ops::Range<usize>) -> String {
        let said = self.items.get(turn).into_iter().flatten();
        let said = said.filter_map(|item| match item {
            Item::Agent(_, words) => Some(plain(words)),
            _ => None,
        });
        said.collect::<Vec<_>>().join("\n\n")
    }

    /// Whether a turn did not come to a good end, so it can be asked again.
    pub fn went_wrong(&self, turn: std::ops::Range<usize>) -> bool {
        let mut items = self.items.get(turn).into_iter().flatten();
        items
            .any(|i| matches!(i, Item::Note(note) if !matches!(note, Note::Changed | Note::Fonts(_) | Note::Released(_) | Note::Fixing)))
    }

    pub fn may_bill(&self, turn: std::ops::Range<usize>) -> bool {
        if self.outcome(&turn).is_some_and(|o| o.charge.is_some()) {
            return true;
        }
        let mut items = self.items.get(turn).into_iter().flatten();
        items.any(|item| matches!(item, Item::Step(step, _) if may_bill(step)) ||
            matches!(item,Item::You(message) if message.0.iter().any(|r|r.generation.is_some())))
    }

    /// What was said on both sides, without the steps in between.
    pub fn transcript(&self) -> String {
        let said = self.items.iter().filter_map(|item| match item {
            Item::You(message) => Some(format!("You:\n{}", message.words())),
            Item::Local(message, result) => {
                Some(format!("You:\n{}\n\nStudio:\n{result}", message.words()))
            }
            Item::Agent(agent, words) => Some(format!("{}:\n{}", agent.name(), plain(words))),
            _ => None,
        });
        said.collect::<Vec<_>>().join("\n\n")
    }
}

/// The agent and model the person chose, saved between runs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    #[serde(deserialize_with = "read_access")]
    pub access: Options,
    #[serde(deserialize_with = "persistence::agent")]
    pub agent: Agent,
    #[serde(deserialize_with = "persistence::models")]
    models: BTreeMap<Agent, (Option<String>, Option<String>)>,
}

// Older versions also had a global connection switch. Respect a previous
// opt-out for the optional voice service without carrying the switch forward.
fn read_access<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Options, D::Error> {
    #[derive(Deserialize)]
    struct Stored {
        connections: Option<bool>,
        #[serde(flatten)]
        options: Options,
    }
    let Stored {
        connections,
        mut options,
    } = Stored::deserialize(d)?;
    if connections == Some(false) {
        options.eleven = false;
    }
    Ok(options)
}

impl Choice {
    /// Takes over what was chosen in another project, but for the agent and model of a turn that
    /// still goes on here.
    pub fn follow(&mut self, other: &Self, goes_on: bool) {
        self.access.clone_from(&other.access);
        if !goes_on {
            self.agent = other.agent;
            self.models.clone_from(&other.models);
        }
    }
    pub fn saved_effort(&self) -> Option<String> {
        self.models.get(&self.agent)?.1.clone()
    }
    pub fn saved_model(&self) -> Option<&str> {
        self.models.get(&self.agent)?.0.as_deref()
    }

    /// The chosen model, as far as the agent still has it. `None` as a name is its own choice.
    pub fn model<'a>(&self, ready: &'a Ready) -> Option<&'a Model> {
        let chosen = self.saved_model();
        let found = ready.models.iter().find(|m| m.id.as_deref() == chosen);
        found.or(ready.models.first())
    }

    pub fn effort<'a>(&self, model: &'a Model) -> Option<&'a str> {
        let chosen = self.models.get(&self.agent).and_then(|(_, e)| e.as_ref());
        let found = model.efforts.iter().find(|e| Some(*e) == chosen);
        found.map(String::as_str)
    }

    pub fn set_model(&mut self, model: Option<String>) {
        self.models.entry(self.agent).or_default().0 = model;
    }

    pub fn set_effort(&mut self, effort: Option<String>) {
        self.models.entry(self.agent).or_default().1 = effort;
    }
}

/// What is known about an agent on this computer.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Looking,
    Ready(Ready),
    Missing(Missing),
}

/// An agent at work.
pub struct Working {
    pub snapshot: std::time::Instant,
    pub agent: Agent,
    pub run: Run,
    pub watcher: Watcher,
    /// The project as the turn found it, which is what undoing the turn brings back.
    pub before: Arc<Project>,
    /// What the agent was sent, to send it again.
    pub prompt: String,
    /// Place of the person's message among the items.
    pub asked: usize,
    /// How often it was asked to fix its document.
    pub fixes: u32,
    pub since: Instant,
    /// How long it takes, as last shown.
    pub seconds: u64,
}

/// A question that waits for the person.
pub struct Asking {
    pub ask: Ask,
    /// Only the current permission prompt can reveal its technical details.
    pub show_details: bool,
    /// To the questions before the one shown.
    pub answers: Vec<String>,
    /// What is ticked, where several can be.
    pub ticked: BTreeSet<String>,
}

/// Send approval lasts only while the message is in memory. Restarting
/// restores the requests as drafts, without this approval.
pub struct Queued {
    pub message: Message,
    pub automatic: bool,
}

/// State of the chat panel.
pub struct Chat {
    pub emotion: crate::emotion::State,
    pub local: Local,
    pub chats: Chats,
    pub composer: TextEdit,
    pub attachments: Vec<crate::request::Attachment>,
    /// Messages that wait for the turn to end.
    pub queue: VecDeque<Queued>,
    /// Waiting requests loaded with a conversation may come from another device.
    pub review_waiting: bool,
    pub working: Option<Working>,
    pub asking: Option<Asking>,
    pub queued_asks: VecDeque<Ask>,
    pub choice: Choice,
    pub selected_agent: bool,
    finding_programs: bool,
    found: BTreeMap<Agent, Found>,
    pub pending_models: Option<Agent>,
    /// Groups of steps and long messages that are unfolded, by their first item.
    pub unfolded: BTreeSet<usize>,
    /// Steps and notes that show their technical side.
    pub detailed: BTreeSet<usize>,
    /// The turn to ask again once the person agrees that it can cost money again.
    pub billing: Option<usize>,
    /// Of all conversations with agents, also those about styles and brand kits.
    pub replies: Replies,
    /// Which of the things that fit the typed `@` is marked, and whether the list was closed.
    pub marked: usize,
    pub unlisted: Option<usize>,
    /// Whether the end of the conversation is out of sight.
    pub away: bool,
    tools: Arc<OnceLock<Tools>>,
    tell: mpsc::Sender<(Agent, Found)>,
    told: mpsc::Receiver<(Agent, Found)>,
    waker: Arc<OnceLock<Waker>>,
}

impl Chat {
    pub fn new(choice: Choice, waker: Arc<OnceLock<Waker>>) -> Self {
        let (tell, told) = mpsc::channel();
        let tools = OnceLock::new();
        if let Some(path) = std::env::var_os(PATH) {
            let _ = tools.set(Tools::at(path));
        }
        let eleven = crate::services::Panel::new();
        Self {
            emotion: Default::default(),
            local: Local {
                key: rune::TextEdit::default().secure(),
                needs_key: choice.access.eleven && !eleven.stored,
                eleven,
                voice: rune::TextEdit::new(choice.access.voice.clone()),
                ..Default::default()
            },
            chats: Chats::default(),
            composer: TextEdit::default(),
            attachments: Vec::new(),
            queue: VecDeque::new(),
            review_waiting: false,
            working: None,
            asking: None,
            queued_asks: VecDeque::new(),
            choice,
            selected_agent: false,
            finding_programs: false,
            found: BTreeMap::new(),
            pending_models: None,
            unfolded: BTreeSet::new(),
            detailed: BTreeSet::new(),
            billing: None,
            replies: Replies::default(),
            marked: 0,
            unlisted: None,
            away: false,
            tools: Arc::new(tools),
            tell,
            told,
            waker,
        }
    }

    /// Starts over with another project's conversations.
    pub fn show(&mut self, chats: Chats) {
        self.local.reset();
        self.chats = chats;
        self.pending_models = None;
        self.attachments.clear();
        self.queue.clear();
        self.fold();
        self.asking = None;
        self.queued_asks.clear();
        self.away = false;
    }

    /// Another conversation is on screen, where the places of the items mean something else.
    pub fn fold(&mut self) {
        self.review_waiting = !self.chats.now().waiting.is_empty();
        self.unfolded.clear();
        self.detailed.clear();
        self.billing = None;
        self.replies.open.clear();
    }

    pub fn show_details(&mut self, index: usize) {
        if !self.detailed.remove(&index) {
            self.detailed.insert(index);
        }
    }

    pub fn is_working(&self) -> bool {
        self.working.is_some()
    }

    /// Whether a message can be sent, if only to wait for the turn to end.
    pub fn takes_messages(&self) -> bool {
        self.is_working()
            || if self.choice.agent == Agent::Emotion {
                matches!(self.found(Agent::Emotion), Some(Found::Ready(_)))
            } else {
                self.missing().is_none()
            }
    }

    pub fn found(&self, agent: Agent) -> Option<&Found> {
        self.found.get(&agent)
    }

    pub fn set_found(&mut self, agent: Agent, found: Found) {
        self.found.insert(agent, found);
    }

    /// Why the chosen agent cannot work, as far as is known.
    pub fn missing(&self) -> Option<&Missing> {
        match self.found(self.choice.agent)? {
            Found::Missing(missing) => Some(missing),
            _ => None,
        }
    }

    /// The chosen model and effort, once the agent's models are known.
    pub fn model(&self) -> (Option<&Model>, Option<&str>) {
        let Some(Found::Ready(ready)) = self.found(self.choice.agent) else {
            return (None, None);
        };
        let model = self.choice.model(ready);
        (model, model.and_then(|model| self.choice.effort(model)))
    }

    /// Only probe a CLI on explicit selection, manual check or turn approval.
    pub fn check_selected_agent(&mut self) {
        let agent = self.choice.agent;
        if self.found(agent).is_none() {
            self.look_again(agent);
        }
    }

    pub fn look_again(&mut self, agent: Agent) {
        if agent == Agent::Emotion {
            self.emotion.requested = true;
            return;
        }
        if matches!(self.found(agent), Some(Found::Looking)) {
            return;
        }
        // Snapshots do not depend on what this computer has.
        if rune::is_headless() && self.tools.get().is_none() {
            return;
        }
        self.found.insert(agent, Found::Looking);
        let (tools, tell) = (self.tools.clone(), self.tell.clone());
        let waker = self.waker.clone();
        let look = move || {
            let found = match tools.get_or_init(Tools::find).check(agent) {
                Ok(ready) => Found::Ready(ready),
                Err(missing) => Found::Missing(missing),
            };
            let _ = tell.send((agent, found));
            if let Some(waker) = waker.get() {
                waker();
            }
        };
        if rune::is_headless() {
            look();
            self.poll_found();
        } else {
            std::thread::spawn(look);
        }
    }

    /// Takes in what was found. Returns whether that is news.
    pub fn poll_found(&mut self) -> bool {
        let found: Vec<_> = self.told.try_iter().collect();
        let news = !found.is_empty();
        self.found.extend(found);
        news
    }

    /// Where the agents are. Looks now if nobody did.
    pub fn writing_programs(&mut self) -> Option<bool> {
        if let Some(tools) = self.tools.get() {
            return Some(
                [Agent::Claude, Agent::Codex]
                    .into_iter()
                    .any(|a| tools.program(a).is_some()),
            );
        }
        if !self.finding_programs {
            self.finding_programs = true;
            let tools = self.tools.clone();
            let wake = self.waker();
            std::thread::spawn(move || {
                tools.get_or_init(Tools::find);
                if let Some(w) = wake {
                    w()
                }
            });
        }
        None
    }
    pub fn tools(&self) -> &Tools {
        self.tools.get_or_init(Tools::find)
    }

    pub fn waker(&self) -> Option<Waker> {
        self.waker.get().cloned()
    }
}

#[cfg(test)]
mod tests {
    use emotion_agent::StepKind;

    use super::*;

    fn step(id: &str) -> Step {
        Step {
            id: id.into(),
            kind: StepKind::Edit,
            what: "project.json".into(),
        }
    }

    #[test]
    fn words_join_and_steps_come_between_them() {
        let mut chat = Conversation::default();
        chat.items.push(Item::You("hello".into()));
        chat.think("\n\n");
        chat.say(Agent::Claude, "\n\n");
        chat.say(Agent::Claude, "One");
        chat.say(Agent::Claude, " two");
        chat.begin_step(step("a"));
        chat.begin_step(step("a"));
        chat.end_step("a", Some("no".into()));
        chat.begin_step(step("b"));
        chat.end_steps();
        chat.say(Agent::Claude, "\n\nThree");
        assert_eq!(
            chat.items,
            [
                Item::You("hello".into()),
                Item::Agent(Agent::Claude, "One two".into()),
                Item::Step(step("a"), State::Failed("no".into())),
                Item::Step(step("b"), State::Done),
                Item::Agent(Agent::Claude, "Three".into()),
            ]
        );
        assert_eq!(chat.groups(), [0..1, 1..2, 2..4, 4..5]);
    }

    #[test]
    fn an_agent_reads_what_it_missed_and_nothing_else() {
        let mut chat = Conversation::default();
        chat.items.push(Item::You("one".into()));
        chat.say(Agent::Claude, "first");
        chat.session_mut(Agent::Claude).id = "s".into();
        chat.is_up_to_date(Agent::Claude);
        chat.items.push(Item::You("two".into()));
        assert_eq!(chat.catch_up(Agent::Claude, 2), None);
        let all = "Person: one\n\nAssistant: first";
        assert_eq!(chat.catch_up(Agent::Codex, 2).as_deref(), Some(all));
        chat.say(Agent::Codex, "ệ".repeat(CATCH_UP).as_str());
        let missed = chat.catch_up(Agent::Claude, chat.items.len()).unwrap();
        assert!(missed.len() <= CATCH_UP && missed.ends_with('ệ'));
    }

    #[test]
    fn conversations_are_kept_when_a_new_one_starts() {
        let mut chats = Chats::default();
        chats.start();
        assert!(chats.titles().is_empty());
        chats.now_mut().items.push(Item::You("First\nline".into()));
        chats.start();
        assert!(chats.now().items.is_empty());
        assert_eq!(chats.titles(), [(0, "First".into())]);
        chats.open(0);
        let json = serde_json::to_vec(&chats).unwrap();
        assert_eq!(Chats::read(Some(json)), chats);
        assert_eq!(Chats::read(Some(b"{".into())), Chats::default());
    }

    #[test]
    fn a_turn_is_told_from_the_answers_inside_it() {
        let step = |what: &str| Step {
            id: "s".into(),
            kind: StepKind::Command,
            what: what.into(),
        };
        let mut chat = Conversation::default();
        chat.items.push(Item::You("one".into()));
        chat.say(Agent::Claude, "Which **colour**?");
        chat.items.push(Item::You("Red".into()));
        chat.begin_step(step("studio ai generate '[]'"));
        chat.say(Agent::Claude, "Done.");
        chat.items.push(Item::Note(Note::Changed));
        chat.items
            .push(Item::Local("split".into(), "One cut".into()));
        chat.items.push(Item::You("two".into()));
        chat.items.push(Item::Note(Note::Stopped));

        // Without a record every message of the person begins a turn.
        assert_eq!(chat.turns(None), [0..2, 2..6, 7..9]);
        let outcome = Outcome {
            charge: None,
            items: 0..6,
            seconds: 65,
            place: None,
        };
        chat.outcomes.push(outcome.clone());
        assert_eq!(chat.turns(None), [0..6, 7..9]);
        assert_eq!(
            chat.turns(Some(7)).as_slice(),
            std::slice::from_ref(&(0..6))
        );
        assert_eq!(chat.outcome(&(0..6)), Some(&outcome));
        assert_eq!(chat.answer(0..6), "Which colour?\n\nDone.");
        assert!(chat.may_bill(0..6) && !chat.may_bill(7..9));
        assert!(chat.went_wrong(7..9) && !chat.went_wrong(0..6));
        assert_eq!(
            chat.transcript(),
            "You:\none\n\nClaude:\nWhich colour?\n\nYou:\nRed\n\nClaude:\nDone.\n\n\
             You:\nsplit\n\nStudio:\nOne cut\n\nYou:\ntwo"
        );
    }

    /// The rules must not teach an agent a document the app refuses.
    #[test]
    fn the_rules_show_a_document_that_works() {
        let rules = emotion_library::skills::PROJECT_FORMAT;
        let json = rules.split("```json").nth(1).unwrap();
        let json = json.split("```").next().unwrap();
        let folder = std::env::temp_dir().join(format!("emotion-rules-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("project.json"), json).unwrap();
        let read = emotion_library::review(&folder, None);
        std::fs::remove_dir_all(folder).unwrap();
        assert!(read.is_ok(), "{read:?}");
        for name in [
            "Text",
            "Rect",
            "Glow",
            "FrameCounter",
            "Image",
            "Video",
            "Audio",
        ] {
            assert!(rules.contains(&format!("- `{name}`:")), "{name}");
        }
    }
}

#[cfg(test)]
mod offline_tests {
    use super::*;
    #[test]
    fn old_preferences_keep_the_agent_and_respect_voice_opt_out() {
        let choice: Choice = serde_json::from_str(
            r#"{"agent":"codex","access":{"connections":false,"agents":false,"eleven":true,"voice":"old_voice"}}"#,
        ).unwrap();
        assert_eq!(choice.agent, Agent::Codex);
        assert!(!choice.access.eleven);
        assert_eq!(choice.access.voice, "old_voice");
        let saved = serde_json::to_value(&choice).unwrap();
        assert!(saved["access"].get("agents").is_none());
        assert!(saved["access"].get("connections").is_none());
        let mut chat = Chat::new(choice, Arc::new(OnceLock::new()));
        assert!(chat.takes_messages());
        assert!(chat.found.is_empty());
        chat.set_found(Agent::Codex, Found::Missing(Missing::NotInstalled));
        assert!(!chat.takes_messages());
        chat.choice.agent = Agent::Claude;
        assert!(chat.takes_messages());
    }

    #[test]
    fn agent_and_model_survive_voice_settings_changes() {
        use crate::chat_actions::CHAT;
        let mut prefs = rune::prefs::Prefs::memory();
        let mut choice: Choice = serde_json::from_str(
            r#"{"agent":"antigravity","access":{"connections":true,"agents":false,"eleven":true}}"#,
        )
        .unwrap();
        assert!(choice.access.eleven);
        choice.set_model(Some("editor".into()));
        choice.set_effort(Some("high".into()));
        for enabled in [false, true] {
            choice.access.eleven = enabled;
            prefs.set(CHAT, &choice).unwrap();
            let loaded: Choice = prefs.get(CHAT).unwrap();
            assert_eq!(loaded, choice);
        }
    }

    #[test]
    fn switching_agents_restores_only_supported_models_and_efforts() {
        let mut chat = Chat::new(Choice::default(), Arc::new(OnceLock::new()));
        let default = Model::default();
        let named = Model {
            id: Some("editor".into()),
            name: "Editor".into(),
            efforts: vec!["high".into()],
        };
        let ready = |models| Found::Ready(Ready { models });
        chat.choice.agent = Agent::Claude;
        chat.choice.set_model(named.id.clone());
        chat.choice.set_effort(Some("high".into()));
        assert_eq!(chat.choice.saved_model(), Some("editor"));
        assert_eq!(chat.model(), (None, None));
        chat.set_found(Agent::Claude, ready(vec![default.clone(), named.clone()]));
        assert_eq!(chat.model(), (Some(&named), Some("high")));
        chat.choice.agent = Agent::Codex;
        chat.set_found(Agent::Codex, ready(vec![default.clone(), named.clone()]));
        assert_eq!(chat.choice.saved_model(), None);
        assert_eq!(chat.model(), (Some(&default), None));
        chat.choice.agent = Agent::Claude;
        assert_eq!(chat.model(), (Some(&named), Some("high")));
        chat.set_found(Agent::Claude, ready(vec![default.clone()]));
        assert_eq!(chat.model(), (Some(&default), None));
    }

    #[test]
    fn old_chats_and_empty_preferences_still_load() {
        let choice: Choice = serde_json::from_str("{}").unwrap();
        assert_eq!(choice, Choice::default());
        let chats = Chats::read(Some(
            br#"{"all":[{"items":[{"You":"Old message"}],"sessions":{}}],"open":0}"#.to_vec(),
        ));
        assert_eq!(chats.titles(), [(0, "Old message".into())]);
        assert!(chats.now().steps.is_empty() && chats.now().outcomes.is_empty());
    }
    #[test]
    fn branching_does_not_leak_local_notes_or_duplicate_work() {
        let mut c = Chats::default();
        let now = c.now_mut();
        now.items
            .push(Item::Local("private note".into(), "saved".into()));
        now.waiting.push(Message::from("queued").0.remove(0));
        now.typed = "draft".into();
        now.compact();
        assert!(now.digest(1).contains("private note"));
        assert!(now.catch_up(Agent::ALL[0], 1).is_none());
        c.fork();
        assert!(c.now().waiting.is_empty() && c.now().branch);
        c.now_mut().typed.clear();
        c.open(0);
        assert_eq!(c.now().typed, "draft");
        assert_eq!(c.now().waiting.len(), 1);
    }
}

#[cfg(test)]
mod persistence_tests;
