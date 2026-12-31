//! Project chat runs Emotion natively and Claude Code, Codex and Antigravity locally.
//!
//! Personal agents are command line programs with their own sign-in. [`Run::start`] starts one for one
//! turn in a project's folder and turns what it prints into [`Event`]s, which are the same for
//! all of them. No UI and no knowledge of projects.
//!
//! None of them gets a mode that skips its permission checks.

mod antigravity;
mod claude;
mod codex;
mod find;
mod run;
mod usage;
pub use usage::Usage;
mod writing;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use find::{Missing, Model, Ready, Tools};
pub use run::{Link, Run};
pub use writing::Writing;

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    #[default]
    Claude,
    Codex,
    Antigravity,
    Emotion,
}

impl Agent {
    pub const ALL: [Self; 4] = [Self::Claude, Self::Codex, Self::Antigravity, Self::Emotion];
    pub const PERSONAL: [Self; 3] = [Self::Claude, Self::Codex, Self::Antigravity];

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
            Self::Emotion => "Emotion",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::Emotion => "emotion",
        }
    }
    pub fn cli(self) -> Option<Cli> {
        Some(match self {
            Self::Claude => Cli {
                program: "claude",
                install: "curl -fsSL https://claude.ai/install.sh | bash",
                sign_in: "claude auth login",
            },
            Self::Codex => Cli {
                program: "codex",
                install: "npm install -g @openai/codex",
                sign_in: "codex login",
            },
            Self::Antigravity => Cli {
                program: "agy",
                install: "curl -fsSL https://antigravity.google/cli/install.sh | bash",
                sign_in: "agy login",
            },
            Self::Emotion => return None,
        })
    }
}
pub struct Cli {
    pub program: &'static str,
    pub install: &'static str,
    pub sign_in: &'static str,
}

/// Keep original media, undo data and Studio-managed files readable. CLI
/// adapters translate the trailing slash into their own directory rules.
pub(crate) const PROTECTED_PATHS: &[&str] = &[
    "assets/",
    ".annotations/",
    "chat.json",
    ".studio-save",
    ".cache/before.json",
    ".cache/chat.json.bak",
    ".cache/old-scenes/",
    ".cache/emotion/",
    "AGENTS.md",
    "CLAUDE.md",
    ".agents/",
    ".claude/",
    ".codex/",
    ".gemini/",
    ".antigravity/",
    ".git/",
    ".gitignore",
    ".cargo/",
    "Cargo.toml",
    "Cargo.lock",
    "build.rs",
    "src/lib.rs",
    "src/main.rs",
    "src/scenes/mod.rs",
];

/// One message for an agent, and where and how it works on it.
#[derive(Clone, Debug)]
pub struct Turn {
    pub agent: Agent,
    /// The folder it works in, and the only one it may change.
    pub folder: PathBuf,
    /// The main document. Claude can edit it even in manual mode.
    pub document: PathBuf,
    /// Studio verified the working folder identity, independent of send approval.
    pub verified_project: bool,
    /// A command it may run without asking, and the folder that has it.
    pub command: (String, PathBuf),
    /// How to work, for every turn.
    pub rules: String,
    pub prompt: String,
    /// `None` leaves the choice to the agent.
    pub model: Option<String>,
    pub effort: Option<String>,
    /// The session to go on with, from [`Event::Session`].
    pub session: Option<String>,
}

impl Turn {
    /// The temporary installation belongs to this turn. Never turn an
    /// unavailable helper into an empty PATH entry or a relative grant.
    fn helpers(&self) -> Option<&std::path::Path> {
        let (name, dir) = &self.command;
        (dir.is_absolute()
            && dir.parent().is_some()
            && dir
                .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
                .is_file())
        .then_some(dir)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The name to continue under.
    Session(String),
    /// More of the answer. A new paragraph starts with line breaks.
    Text(String),
    /// More of what the agent thinks, in its own summary.
    Thinking(String),
    Started(Step),
    Finished {
        id: String,
        /// What went wrong, if something did.
        error: Option<String>,
    },
    /// The agent waits for [`Run::answer`].
    Asks(Ask),
    /// How much of its memory the conversation takes.
    Context {
        tokens: u64,
        of: Option<u64>,
    },
    /// The last event.
    Ended(Result<(), Failure>),
}

/// Something an agent does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub id: String,
    pub kind: StepKind,
    /// The file, command or words it is about.
    pub what: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    Read,
    Edit,
    Command,
    Search,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    id: String,
    /// What the agent sent, as the answer has to repeat it.
    input: Value,
    pub about: About,
}

#[derive(Clone, Debug, PartialEq)]
pub enum About {
    /// It wants to do something it may not do by itself.
    Permission(Step),
    Questions(Vec<Question>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub question: String,
    /// What can be chosen: a label and what it means.
    pub options: Vec<(String, String)>,
    pub several: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Allow,
    Refuse,
    /// One for each question, in order.
    Answers(Vec<String>),
}

/// Why a turn ended early.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// Stopped with [`Run::stop`].
    Stopped,
    /// The session to go on with is gone. The same turn works without one.
    SessionGone,
    SignedOut,
    /// The agent gave up because it may not do this.
    Refused(String),
    /// In the agent's own words.
    Other(String),
}

/// Reads what one agent prints in one turn.
trait Reader: Send {
    fn read(&mut self, line: &Value) -> Vec<Event>;
}

/// How to start an agent for a turn.
struct Start {
    args: Vec<String>,
    /// What it reads first.
    input: String,
    /// Keeps the input open for answers.
    talks: bool,
    reader: Box<dyn Reader>,
}

fn start(turn: &Turn) -> Start {
    match turn.agent {
        Agent::Claude => claude::start(turn),
        Agent::Codex => codex::start(turn),
        Agent::Emotion => unreachable!("CLI only"),
        Agent::Antigravity => antigravity::start(turn),
    }
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

/// A text field, empty if it is not there.
fn text<'a>(value: &'a Value, path: &str) -> &'a str {
    value.pointer(path).and_then(Value::as_str).unwrap_or("")
}

fn number(value: &Value, path: &str) -> u64 {
    value.pointer(path).and_then(Value::as_u64).unwrap_or(0)
}

/// What a failure is about, from an agent's own words.
fn failure(words: &str) -> Failure {
    let lower = words.to_lowercase();
    let says = |parts: &[&str]| parts.iter().any(|part| lower.contains(part));
    if says(&[
        "no conversation found",
        "no rollout found",
        "session not found",
    ]) || (lower.contains("conversation \"") && lower.contains("not found"))
    {
        Failure::SessionGone
    } else if says(&[
        "not logged in",
        "please run /login",
        "invalid api key",
        "oauth token has expired",
        "401 unauthorized",
        "not signed in",
        "please sign in",
    ]) {
        Failure::SignedOut
    } else {
        Failure::Other(words.trim().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn turn(agent: Agent) -> Turn {
        Turn {
            agent,
            folder: "/My films/film".into(),
            document: "/My films/film/project.json".into(),
            verified_project: true,
            command: ("studio".into(), "/tools".into()),
            rules: "Be \"brief\".".into(),
            prompt: "Hello".into(),
            model: Some("m".into()),
            effort: Some("high".into()),
            session: Some("s1".into()),
        }
    }

    #[test]
    fn studio_video_defaults_reach_new_and_resumed_chats() {
        let rules = include_str!("../../library/project-template/AGENTS.md");
        let defaults = rules.split_once("# How to work").unwrap().0;
        assert!(defaults.contains("fframes-video/SKILL.md) by default"));
        assert!(defaults.contains("“Emotion Studio”"));
        for agent in Agent::PERSONAL {
            for session in [None, Some("s1".into())] {
                let mut turn = turn(agent);
                turn.rules = rules.into();
                turn.session = session;
                turn.prompt = "Emotion Studio, làm intro 5 giây".into();
                let launch = start(&turn);
                let payload = || serde_json::from_str::<serde_json::Value>(&launch.input).unwrap();
                match agent {
                    Agent::Claude => {
                        assert!(launch.args.windows(2).any(|pair| {
                            pair[0] == "--append-system-prompt" && pair[1] == rules
                        }));
                        assert_eq!(payload()["message"]["content"][0]["text"], turn.prompt);
                    }
                    Agent::Codex => {
                        let encoded = serde_json::to_string(rules).unwrap();
                        assert!(
                            launch
                                .args
                                .contains(&format!("developer_instructions={encoded}"))
                        );
                        assert_eq!(launch.input, turn.prompt);
                    }
                    Agent::Emotion => unreachable!("CLI only"),
                    Agent::Antigravity => assert_eq!(
                        payload()["message"]["content"],
                        format!("<rules>\n{rules}\n</rules>\n\n{}", turn.prompt)
                    ),
                }
            }
        }
    }

    #[test]
    fn each_adapter_keeps_the_preview_coordinates_and_reference() {
        let prompt = "Frame 75 · Arrow from [480, 540] to [1440, 540]\nDời chữ\n`studio annotation 00000000000000000000000000000001`";
        for agent in [Agent::Claude, Agent::Codex, Agent::Antigravity] {
            let mut turn = turn(agent);
            turn.prompt = prompt.into();
            let input = start(&turn).input;
            let payload = || serde_json::from_str::<serde_json::Value>(&input).unwrap();
            match agent {
                Agent::Claude => assert_eq!(payload()["message"]["content"][0]["text"], prompt),
                Agent::Codex => assert_eq!(input, prompt),
                Agent::Emotion => unreachable!("CLI only"),
                Agent::Antigravity => assert!(
                    payload()["message"]["content"]
                        .as_str()
                        .unwrap()
                        .ends_with(prompt)
                ),
            }
        }
    }

    /// What a recorded turn says, steps and words only, with neighbouring words joined.
    fn told(agent: Agent, lines: &str) -> (Vec<Event>, String) {
        let mut reader = start(&turn(agent)).reader;
        let (mut events, mut words) = (Vec::new(), String::new());
        for line in lines.lines() {
            for event in reader.read(&serde_json::from_str(line).unwrap()) {
                match event {
                    Event::Text(text) => words.push_str(&text),
                    event => events.push(event),
                }
            }
        }
        (events, words)
    }

    fn steps(events: &[Event]) -> Vec<(StepKind, &str, bool)> {
        let started = events.iter().filter_map(|event| match event {
            Event::Started(step) => Some(step),
            _ => None,
        });
        let failed = |id: &str| {
            let end = events.iter().find_map(|event| match event {
                Event::Finished { id: of, error } if of == id => Some(error.is_some()),
                _ => None,
            });
            end.expect("every step ends")
        };
        started
            .map(|s| (s.kind, s.what.as_str(), failed(&s.id)))
            .collect()
    }

    #[test]
    fn a_turn_of_claude_is_read() {
        let (events, words) = told(Agent::Claude, include_str!("lines/claude.jsonl"));
        assert!(matches!(&events[0], Event::Session(id) if id.starts_with("b74654f9")));
        assert_eq!(
            steps(&events),
            [
                (StepKind::Search, "words", false),
                (StepKind::Edit, "/film/project.json", false),
                (
                    StepKind::Command,
                    "studio check; echo \"---\"; ls /Users",
                    true
                ),
                (StepKind::Command, "studio check", false),
            ]
        );
        assert!(words.starts_with("\n\nI changed `words`"), "{words}");
        let context = events.iter().rev().find_map(|event| match event {
            Event::Context { tokens, of } => Some((*tokens, *of)),
            _ => None,
        });
        assert!(
            matches!(context, Some((5_000.., Some(1_000_000)))),
            "{context:?}"
        );
        assert_eq!(events.last(), Some(&Event::Ended(Ok(()))));
    }

    #[test]
    fn a_turn_of_codex_is_read() {
        let (events, words) = told(Agent::Codex, include_str!("lines/codex.jsonl"));
        assert_eq!(words, "\n\nDone.");
        assert!(events.contains(&Event::Thinking("\n\n**Reading the document**".into())));
        assert_eq!(
            steps(&events),
            [
                (StepKind::Command, "studio check", true),
                // Told at its start and again at its end; this one only at its end.
                (StepKind::Command, "studio check", true),
                (StepKind::Edit, "/film/project.json", false),
            ]
        );
        assert_eq!(events.last(), Some(&Event::Ended(Ok(()))));
    }

    #[test]
    fn a_turn_of_antigravity_is_read() {
        let (events, words) = told(Agent::Antigravity, include_str!("lines/antigravity.jsonl"));
        assert!(
            words.contains("shown on it.\n\n\nThe words on"),
            "{words:?}"
        );
        assert_eq!(
            steps(&events),
            [
                (StepKind::Command, "studio still 90", false),
                (StepKind::Read, "/film/.cache/still-90.png", false),
            ]
        );
        assert_eq!(events.last(), Some(&Event::Ended(Ok(()))));
    }

    #[test]
    fn failures_are_told_apart() {
        let says = |agent, line: &str| match told(agent, line).0.pop() {
            Some(Event::Ended(Err(failure))) => failure,
            other => panic!("{other:?}"),
        };
        let gone = r#"{"type":"result","subtype":"error_during_execution","is_error":true,
            "errors":["No conversation found with session ID: x"]}"#;
        let gone = gone.replace('\n', " ");
        assert_eq!(says(Agent::Claude, &gone), Failure::SessionGone);
        let gone = r#"{"event":"result","result":{"status":"ERROR","response":"","error":"conversation \"x\" not found"}}"#;
        assert_eq!(says(Agent::Antigravity, gone), Failure::SessionGone);
        let refused = r#"{"event":"result","result":{"status":"SUCCESS","response":"","denied_actions":[{"action":"command","display_name":"Bash"}]}}"#;
        assert_eq!(
            says(Agent::Antigravity, refused),
            Failure::Refused("Bash".into())
        );
        let full = r#"{"type":"turn.failed","error":{"message":"You've hit your usage limit."}}"#;
        assert_eq!(
            says(Agent::Codex, full),
            Failure::Other("You've hit your usage limit.".into())
        );
    }

    #[test]
    fn claude_asks_and_gets_answers() {
        let line = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Colour?","options":[{"label":"Red","description":"warm"}],"multiSelect":false}]}}}"#;
        let (events, _) = told(Agent::Claude, line);
        let [Event::Asks(ask)] = &events[..] else {
            panic!("{events:?}");
        };
        let About::Questions(questions) = &ask.about else {
            panic!("{ask:?}");
        };
        assert_eq!(questions[0].options, [("Red".into(), "warm".into())]);
        let answer = claude::answer(ask, &Reply::Answers(vec!["Red".into()]));
        let answer = &answer["response"];
        assert_eq!(answer["request_id"], "r1");
        assert_eq!(answer["response"]["behavior"], "allow");
        assert_eq!(
            answer["response"]["updatedInput"]["answers"]["Colour?"],
            "Red"
        );
        let refused = claude::answer(ask, &Reply::Refuse);
        assert_eq!(refused["response"]["response"]["behavior"], "deny");
    }

    #[test]
    fn claude_edits_working_files_but_keeps_permission_checks() {
        for (verified, mode) in [(true, "acceptEdits"), (false, "manual")] {
            for session in [None, Some("s1".into())] {
                let mut turn = turn(Agent::Claude);
                turn.session = session;
                turn.verified_project = verified;
                let launch = start(&turn);
                let args = &launch.args;
                let value =
                    |flag: &str| args.windows(2).find(|pair| pair[0] == flag).unwrap()[1].as_str();
                assert_eq!(value("--permission-mode"), mode);
                assert_eq!(value("--permission-prompt-tool"), "stdio");
                for flag in ["--restricted", "--safe-mode", "--strict-mcp-config"] {
                    assert!(args.iter().any(|arg| arg == flag));
                }
                let settings: Value = serde_json::from_str(value("--settings")).unwrap();
                let permissions = &settings["permissions"];
                let denied = permissions["deny"].as_array().unwrap();
                for path in [
                    "assets/**",
                    "chat.json",
                    ".cache/before.json",
                    ".cache/emotion/**",
                    ".annotations/**",
                    ".studio-save",
                    ".agents/**",
                    "Cargo.toml",
                    "src/main.rs",
                    "src/scenes/mod.rs",
                    ".gitignore",
                ] {
                    assert!(
                        denied.contains(&Value::String(format!("Edit(./{path})"))),
                        "{path}"
                    );
                }
                assert_eq!(permissions["blockReadsOutsideWorkingDirectories"], true);
                assert_eq!(permissions["blockWritesOutsideWorkingDirectories"], true);
                let sandbox = &settings["sandbox"];
                assert_eq!(sandbox["enabled"], true);
                assert_eq!(sandbox["failIfUnavailable"], true);
                assert_eq!(sandbox["allowUnsandboxedCommands"], false);
                assert_eq!(sandbox["autoAllowBashIfSandboxed"], verified);
                assert!(
                    sandbox["filesystem"]["denyRead"]
                        .as_array()
                        .unwrap()
                        .contains(&json!("/My films"))
                );
                assert!(
                    sandbox["filesystem"]["allowRead"]
                        .as_array()
                        .unwrap()
                        .contains(&json!("/My films/film"))
                );
                assert!(
                    sandbox["filesystem"]["denyWrite"]
                        .as_array()
                        .unwrap()
                        .contains(&json!("./assets"))
                );
                assert!(!args.iter().any(|s| s.starts_with("Bash(")));
                assert!(permissions.get("ask").is_none());
            }
        }
    }

    #[test]
    fn antigravity_only_automates_commands_inside_the_project_sandbox() {
        for session in [None, Some("s1".to_string())] {
            let mut turn = turn(Agent::Antigravity);
            turn.session = session;
            let args = start(&turn).args;
            assert!(args.iter().any(|a| a == "--no-server"));
            let value = &args[args.iter().position(|a| a == "--settings").unwrap() + 1];
            let settings: Value = serde_json::from_str(value).unwrap();
            assert_eq!(settings["toolPermission"], "proceed-in-sandbox");
            assert_eq!(settings["allowNonWorkspaceAccess"], false);
            let rules = &settings["permissions"];
            assert!(
                !rules["allow"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v.as_str().unwrap().starts_with("command("))
            );
            let assets = turn.folder.join("assets");
            assert!(
                rules["deny"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(format!("write_file({})", assets.display())))
            );
        }
    }

    #[test]
    fn no_agent_may_skip_its_permission_checks() {
        for agent in Agent::PERSONAL {
            let args = start(&turn(agent)).args.join(" ");
            for word in ["bypass", "dangerously", "full-access"] {
                assert!(!args.contains(word), "{agent:?}: {args}");
            }
            assert!(args.contains("s1"), "{args}");
        }
        let claude = start(&turn(Agent::Claude)).args;
        assert!(claude.contains(&"Edit(//My films/film/project.json)".into()));
        assert!(claude.contains(&"Edit(/src/scenes/**)".into()));
        let mut windows = turn(Agent::Claude);
        windows.folder = r"C:\My films\film".into();
        windows.document = r"C:\My films\film\project.json".into();
        let args = start(&windows).args;
        assert!(args.contains(&"Edit(/src/scenes/**)".into()));
        let codex = start(&turn(Agent::Codex)).args;
        assert!(codex.contains(&r#"default_permissions="studio""#.into()));
        assert!(codex.contains(&"permissions.studio.network.enabled=false".into()));
        assert!(codex.contains(&r#"approval_policy="never""#.into()));
        assert!(codex.contains(&r#"developer_instructions="Be \"brief\".""#.into()));
        let antigravity = start(&turn(Agent::Antigravity)).args;
        assert!(
            antigravity
                .windows(2)
                .any(|p| p == ["--mode", "accept-edits"])
        );
        assert!(antigravity.contains(&"--sandbox".into()));
        assert!(antigravity.contains(&"m-high".into()));
    }
}

#[test]
fn stable_agent_choices() {
    for agent in Agent::ALL {
        assert_eq!(
            serde_json::from_value::<Agent>(Value::from(agent.id())).unwrap(),
            agent
        );
        assert_eq!(serde_json::to_value(agent).unwrap(), agent.id());
        assert_eq!(agent.cli().is_none(), agent == Agent::Emotion);
    }
}
