//! Conversations with agents: what was said, what is being said, and which agent says it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Instant;

use emotion_agent::{Agent, Ask, Missing, Model, Ready, Run, Step, Tools};
use emotion_project::Project;
use rune::{TextEdit, Waker};
use serde::{Deserialize, Serialize};

use crate::watch::Watcher;

/// Where to look for agents instead of where the person's terminal does, for tests.
const PATH: &str = "EMOTION_STUDIO_AGENTS";
/// How much of an older conversation an agent that was not part of it gets to read.
const CATCH_UP: usize = 16_000;
/// How much of what a failed step said is kept.
const OUTPUT: usize = 2_000;

/// The conversations of a project, as they are saved. Never empty.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chats {
    all: Vec<Conversation>,
    open: usize,
}

impl Default for Chats {
    fn default() -> Self {
        Self {
            all: vec![Conversation::default()],
            open: 0,
        }
    }
}

impl Chats {
    /// Reads what was saved. Conversations are not worth an error that keeps a project shut.
    pub fn read(json: Option<Vec<u8>>) -> Self {
        let saved = json.and_then(|json| match serde_json::from_slice::<Self>(&json) {
            Ok(chats) => Some(chats),
            Err(error) => {
                tracing::warn!(%error, "the conversations cannot be read");
                None
            }
        });
        saved
            .filter(|chats| chats.open < chats.all.len())
            .unwrap_or_default()
    }

    pub fn now(&self) -> &Conversation {
        &self.all[self.open]
    }

    pub fn now_mut(&mut self) -> &mut Conversation {
        &mut self.all[self.open]
    }

    /// Titles with their place, the newest first. Empty ones are left out.
    pub fn titles(&self) -> Vec<(usize, String)> {
        let titles = self.all.iter().enumerate().rev();
        titles
            .filter_map(|(index, chat)| Some((index, chat.title()?)))
            .collect()
    }

    pub fn is_open(&self, index: usize) -> bool {
        self.open == index
    }

    pub fn open(&mut self, index: usize) {
        if index < self.all.len() {
            self.open = index;
        }
    }

    /// Starts an empty conversation, or goes to the one there is.
    pub fn start(&mut self) {
        let empty = self.all.iter().position(|chat| chat.items.is_empty());
        self.open = empty.unwrap_or(self.all.len());
        if empty.is_none() {
            self.all.push(Conversation::default());
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Conversation {
    pub items: Vec<Item>,
    /// How each agent that took part goes on.
    sessions: BTreeMap<Agent, Session>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Item {
    You(String),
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
    Stopped,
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
        let first = self.items.iter().find_map(|item| match item {
            Item::You(text) => Some(text),
            _ => None,
        })?;
        let line = first.lines().next().unwrap_or_default();
        let short: String = line.chars().take(48).collect();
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

    /// What was said before the item `until` that the agent does not know, if anything.
    pub fn catch_up(&self, agent: Agent, until: usize) -> Option<String> {
        let seen = self.session(agent).map_or(0, |session| session.seen);
        let items = self.items[..until].get(seen..)?.iter();
        let said: Vec<String> = items
            .filter_map(|item| match item {
                Item::You(text) => Some(format!("Person: {text}")),
                Item::Agent(_, text) => Some(format!("Assistant: {text}")),
                _ => None,
            })
            .collect();
        let said = said.join("\n\n");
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
}

/// The agent and model the person chose, saved between runs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub agent: Agent,
    models: BTreeMap<Agent, (Option<String>, Option<String>)>,
}

impl Choice {
    /// The chosen model, as far as the agent still has it. `None` as a name is its own choice.
    pub fn model<'a>(&self, ready: &'a Ready) -> Option<&'a Model> {
        let chosen = self.models.get(&self.agent).and_then(|(m, _)| m.as_ref());
        let found = ready.models.iter().find(|m| m.id.as_ref() == chosen);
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

/// Something in the project that a message can name with `@`.
#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    pub name: String,
    /// What it is, for the person.
    pub kind: &'static str,
    /// What it is, for the agent.
    pub means: String,
}

/// Everything `project` has to mention.
pub fn mentions(project: &Project) -> Vec<Mention> {
    let quoted = |text: &str| format!("{text:?}");
    let assets = project.assets.iter().map(|asset| Mention {
        name: asset.name.clone(),
        kind: "Media",
        means: format!("the asset {}", quoted(&asset.id)),
    });
    let clips = project.clips.iter().map(|clip| Mention {
        name: clip.label.clone(),
        kind: "Clip",
        means: format!("the clip {}", quoted(&clip.id)),
    });
    let tracks = project.tracks.iter().map(|track| Mention {
        name: track.name.clone(),
        kind: "Track",
        means: format!("the track {}", quoted(&track.id)),
    });
    assets.chain(clips).chain(tracks).collect()
}

/// The word with an `@` that ends at `caret`, without the `@`, and where that is.
pub fn typed_mention(text: &str, caret: usize) -> Option<(usize, &str)> {
    let before = text.get(..caret)?;
    let at = before.rfind('@')?;
    let starts = before[..at].chars().next_back();
    let word = &before[at + 1..];
    // An address is no mention, and names can have spaces but not many.
    let is_name = !word.contains('\n') && word.split(' ').count() <= 4;
    (starts.is_none_or(char::is_whitespace) && is_name).then_some((at, word))
}

/// An agent at work.
pub struct Working {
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
    /// To the questions before the one shown.
    pub answers: Vec<String>,
    /// What is ticked, where several can be.
    pub ticked: BTreeSet<String>,
}

/// State of the chat panel.
pub struct Chat {
    pub chats: Chats,
    pub composer: TextEdit,
    /// Messages that wait for the turn to end.
    pub queue: VecDeque<String>,
    pub working: Option<Working>,
    pub asking: Option<Asking>,
    pub choice: Choice,
    found: BTreeMap<Agent, Found>,
    /// Groups of steps that are unfolded, by their first item.
    pub unfolded: BTreeSet<usize>,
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
        Self {
            chats: Chats::default(),
            composer: TextEdit::default(),
            queue: VecDeque::new(),
            working: None,
            asking: None,
            choice,
            found: BTreeMap::new(),
            unfolded: BTreeSet::new(),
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
        self.chats = chats;
        self.queue.clear();
        self.unfolded.clear();
        self.asking = None;
        self.away = false;
    }

    pub fn is_working(&self) -> bool {
        self.working.is_some()
    }

    pub fn found(&self, agent: Agent) -> Option<&Found> {
        self.found.get(&agent)
    }

    pub fn set_found(&mut self, agent: Agent, found: Found) {
        self.found.insert(agent, found);
    }

    pub fn is_looking(&self) -> bool {
        matches!(self.found(self.choice.agent), Some(Found::Looking))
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

    /// Looks for agents that nobody looked for yet, in the background.
    pub fn look_for(&mut self, agents: &[Agent]) {
        for agent in agents {
            if !self.found.contains_key(agent) {
                self.look_again(*agent);
            }
        }
    }

    pub fn look_again(&mut self, agent: Agent) {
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
    pub fn tools(&self) -> &Tools {
        self.tools.get_or_init(Tools::find)
    }

    pub fn waker(&self) -> Option<Waker> {
        self.waker.get().cloned()
    }

    /// What fits the `@` being typed, and where that is. `None` if the list is not wanted.
    pub fn suggestions(&self, project: &Project) -> Option<(usize, Vec<Mention>)> {
        let (at, word) = typed_mention(&self.composer.text, self.composer.focus)?;
        if !self.composer.focused || self.unlisted == Some(at) {
            return None;
        }
        let word = word.to_lowercase();
        let mut found = mentions(project);
        found.retain(|m| m.name.to_lowercase().contains(&word));
        // Clips made by cutting one share its name, and one of them is enough to choose from.
        let mut names = BTreeSet::new();
        found.retain(|m| names.insert((m.kind, m.name.clone())));
        found.truncate(6);
        (!found.is_empty()).then_some((at, found))
    }
}

/// What an agent gets with the person's words: what they point at, and what it missed.
pub fn prompt(
    text: &str,
    project: &Project,
    playhead: u32,
    selected: &BTreeSet<String>,
    earlier: Option<String>,
) -> String {
    let mut context = vec![format!(
        "The playhead is at frame {playhead} ({:.2} s).",
        f64::from(playhead) / f64::from(project.fps)
    )];
    if !selected.is_empty() {
        let ids: Vec<_> = selected.iter().map(|id| format!("{id:?}")).collect();
        context.push(format!("Selected clips: {}.", ids.join(", ")));
    }
    for mention in mentions(project) {
        if text.contains(&format!("@{}", mention.name)) {
            context.push(format!("@{} is {}.", mention.name, mention.means));
        }
    }
    let mut parts = Vec::new();
    if let Some(earlier) = earlier {
        parts.push(format!(
            "<earlier_conversation>\n{earlier}\n</earlier_conversation>"
        ));
    }
    parts.push(format!("<context>\n{}\n</context>", context.join("\n")));
    parts.push(text.into());
    parts.join("\n\n")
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
    fn a_mention_is_found_as_it_is_typed() {
        assert_eq!(typed_mention("move @Tit", 9), Some((5, "Tit")));
        assert_eq!(typed_mention("@", 1), Some((0, "")));
        assert_eq!(typed_mention("me@home", 7), None);
        assert_eq!(typed_mention("@a b c d e f", 12), None);
        assert_eq!(typed_mention("no", 2), None);
    }

    #[test]
    fn a_prompt_says_what_is_meant() {
        let project = Project::demo();
        let label = project.clip("title").unwrap().label.clone();
        let text = format!("Move @{label}");
        let prompt = prompt(&text, &project, 60, &["glow".into()].into(), None);
        assert!(prompt.contains("frame 60 (2.00 s)"), "{prompt}");
        assert!(prompt.contains("Selected clips: \"glow\"."), "{prompt}");
        let mention = format!("@{label} is the clip \"title\".");
        assert!(prompt.contains(&mention), "{prompt}");
        assert!(prompt.ends_with(&text), "{prompt}");
    }

    /// The rules must not teach an agent a document the app refuses.
    #[test]
    fn the_rules_show_a_document_that_works() {
        let rules = crate::chat_actions::RULES;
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
