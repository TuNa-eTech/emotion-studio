//! One blocking turn of the built-in project assistant. The app supplies the
//! service connection, scene compiler and renderer. Run it inside
//! [`emotion_agent::Run::native`] so the editor can keep responding to Stop.

mod changes;
mod edit;
mod editor;
pub use editor::Editor;
mod history;
mod pictures;
mod preview;
mod recovery;
mod scene;
#[cfg(not(windows))]
mod script;
mod session;
mod tools;
mod turn;
pub mod wire;
mod work;
pub use work::publication;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use emotion_agent::Link;
use emotion_project::Project;

pub use history::key;
pub use turn::run;
use wire::{Answer, Call, Fate, Outcome, Piece, Trouble, Turn};

/// The turn the service opened, with the selected model's advertised capabilities.
pub struct Terms {
    /// Whether to send pictures and offer the look tool.
    pub vision: bool,
    /// Context capacity for the Chat indicator and the history budget.
    pub context_tokens: u64,
    /// Includes the credits the service has put on hold for this message.
    pub turn: Turn,
}

/// The service's final turn record. A closing turn still awaits settlement.
pub type Bill = Turn;

/// One connection to the service for one message. The app owns authentication
/// and billing records. Bound all network waits, also for methods without a
/// [`Stop`]. Never log messages, pictures, provider responses or credentials.
pub trait Model: Send {
    fn prepare(&mut self, _session: &str) -> Result<(), String> {
        Ok(())
    }
    fn checkpoint(&mut self, _project: &Project) {}
    fn interrupted(&mut self) {}
    /// Opens one turn and holds credits. On refusal no turn was opened.
    /// Keep the same request key when resolving an uncertain opening.
    fn open(&mut self) -> Result<Terms, Trouble>;

    /// Sends one call with exactly this key. Forward stream updates through
    /// `tell` and return the complete answer, including unknown message fields.
    /// Use [`wire::listen`] with a 30 second silence limit and honor Stop.
    ///
    /// Never retry here. Report a refusal only when the call was rejected
    /// before streaming. Preserve the service's billed flag on stream errors.
    /// Return [`Trouble::Lost`] when the outcome is unknown.
    fn call(
        &mut self,
        key: &str,
        call: &Call,
        stop: &Stop<'_>,
        tell: &mut dyn FnMut(Piece),
    ) -> Result<Answer, Trouble>;

    /// Looks up a call without submitting it again. Only an explicit not-found
    /// reply permits reusing its key. A missing reply is [`Trouble::Lost`].
    fn look_up(&mut self, key: &str) -> Result<Fate, Trouble>;

    /// Called once for every opened turn, even after Stop or a worker panic.
    /// Keep the bill for the app. If closing fails, reconcile it later without
    /// replaying any call. The conversation's result stands either way.
    fn finish(&mut self, how: Outcome) -> Result<Bill, Trouble>;
}

/// Work only the app can do. Use the supplied project, which may contain
/// unsaved edits. Neither operation may publish it or change the open editor.
pub trait Host: Send {
    /// Local source measurements, never the file itself.
    fn analyze(
        &mut self,
        _project: &Project,
        _args: &serde_json::Value,
        _stop: &Stop<'_>,
    ) -> Result<String, String> {
        Err("Media analysis unavailable.".into())
    }
    fn editor(&mut self) -> Option<&mut dyn Editor> {
        None
    }
    /// Compile the draft's scenes, returning compiler diagnostics for repair.
    /// Check Stop while waiting and abandon the build promptly on cancellation.
    fn build(&mut self, project: &Project, stop: &Stop<'_>) -> Result<(), String>;

    /// Draw one picture from a checked version. Bound the output to 2 MiB
    /// and interrupt rendering promptly on Stop.
    fn still(&mut self, project: &Project, shot: &Shot, stop: &Stop<'_>)
    -> Result<Picture, String>;
}

/// What to draw for the look tool.
pub enum Shot {
    /// A zero-based timeline frame, optionally a close-up around a clip ID.
    Frame { frame: u32, clip: Option<String> },
    /// The cover, including its own layers.
    Cover,
}

/// An encoded still for the model. The bytes are used only in the current turn.
pub struct Picture {
    /// One of `image/jpeg`, `image/png` and `image/webp`.
    pub mime: String,
    /// Original encoded bytes, before base64, at most 2 MiB.
    pub bytes: Vec<u8>,
}

/// Cancellation and the active time limit of the current turn. A blocking
/// operation must check this regularly or set a short timeout of its own.
pub struct Stop<'a> {
    link: &'a Link,
    deadline: Instant,
    now: fn() -> Instant,
}

impl Stop<'_> {
    /// True once the app stopped the run or the turn ran out of active time.
    pub fn stopped(&self) -> bool {
        self.link.stopped() || (self.now)() >= self.deadline
    }

    /// Waits up to `time`. Returns true if Stop or the turn deadline intervened.
    pub fn wait(&self, time: Duration) -> bool {
        self.link
            .wait(time.min(self.deadline.saturating_duration_since((self.now)())))
            || self.stopped()
    }
}

/// Limits for a single message. The service can impose tighter limits.
#[derive(Clone)]
pub struct Limits {
    /// Monotonic clock used for deadlines.
    pub now: fn() -> Instant,
    /// Maximum model submissions, including retries. Lookups do not count.
    pub calls: usize,
    /// Active time, excluding waits for a person's answers.
    pub duration: Duration,
    /// Maximum UTF-8 bytes in each tool result and the initial project outline.
    pub result_bytes: usize,
    /// Maximum pictures attached to one message or returned by one look.
    pub pictures: usize,
    /// Chances to repair an invalid draft after the model tries to finish.
    pub nudges: usize,
    /// Delays for the two safe retries when the service suggests no delay.
    pub retries: [Duration; 2],
    /// Time between status checks for a lost call.
    pub poll: Duration,
    /// Additional status checks after the first, all within forty seconds.
    pub polls: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            now: Instant::now,
            calls: 40,
            duration: Duration::from_secs(900),
            result_bytes: 24 * 1024,
            pictures: 12,
            nudges: 2,
            retries: [Duration::from_secs(1), Duration::from_secs(4)],
            poll: Duration::from_secs(2),
            polls: 20,
        }
    }
}

/// One message as it was when the person pressed Send.
pub struct Request {
    /// Project folder. Flush pending editor saves before starting the run.
    pub folder: PathBuf,
    /// The saved project at Send, used as the baseline for all edits.
    pub base: Project,
    /// The person's words and the captured selection, pins and playhead.
    pub prompt: String,
    /// Labels and pictures in reading order, for this turn only.
    pub pictures: Vec<(String, Picture)>,
    /// The name reported by [`emotion_agent::Event::Session`], or a fresh chat.
    pub session: Option<String>,
    pub resume: bool,
    pub limits: Limits,
    /// With tools disabled the model gets no project outline or editing tools.
    pub tools: bool,
    pub instructions: Option<&'static str>,
}

impl Request {
    /// Starts a fresh project chat with tools enabled and no attachments.
    pub fn new(folder: PathBuf, base: Project, prompt: String) -> Self {
        Self {
            folder,
            base,
            prompt,
            pictures: Vec::new(),
            session: None,
            resume: false,
            limits: Limits::default(),
            tools: true,
            instructions: None,
        }
    }
}

/// The fixed instructions, including the editing and writing rules shared
/// with the command line agents.
pub fn rules() -> String {
    system(true)
}

fn system(tools: bool) -> String {
    let shared = emotion_library::skills::RULES;
    let preserve = shared
        .lines()
        .find_map(|line| line.strip_prefix("3. Preserve optional Text.font"))
        .expect("the shared rules include font preservation");
    let writing = shared
        .trim()
        .rsplit("\n\n")
        .next()
        .expect("the final paragraph describes how to reply");
    let scripting = if tools && cfg!(not(windows)) {
        "Use script for calculations or patterned edits across many clips. Return one edits list to change the draft.\n\n"
    } else {
        ""
    };
    format!(
        "{}\n{scripting}Preserve optional Text.font{preserve}\n\n{writing}",
        include_str!("rules.md")
    )
}

#[cfg(test)]
mod tests;
