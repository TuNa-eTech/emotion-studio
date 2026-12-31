//! Claude Code: `claude --print`, with JSON lines both ways.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::{
    About, Ask, Event, Failure, Question, Reader, Reply, Start, Step, StepKind, Turn, args,
    failure, number, text,
};

const ASK: &str = "AskUserQuestion";

/// File tools and Bash are checked separately by Claude. Require both
/// boundaries, even when a command runs indirectly or the session resumes.
fn project_settings(turn: &Turn) -> String {
    let mut deny_read = vec![std::path::PathBuf::from("~")];
    if let Some(library) = turn.folder.parent() {
        deny_read.push(library.to_owned());
    }
    let mut allow_read = vec![turn.folder.clone()];
    // A sandboxed shell needs Claude's own cwd marker under /tmp on macOS.
    #[cfg(target_os = "macos")]
    {
        deny_read
            .extend(["/Users", "/Volumes", "/private/tmp", "/private/var/folders"].map(Into::into));
        let uid = rustix::process::getuid().as_raw();
        allow_read.push(format!("/private/tmp/claude-{uid}").into());
    }
    let mut sockets = vec![];
    if let Some(dir) = turn.helpers() {
        let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
        sockets.push(dir.join("ai.sock"));
        allow_read.push(dir);
    }
    let mut deny_edits = Vec::new();
    let mut deny_writes = Vec::new();
    for path in crate::PROTECTED_PATHS {
        let glob = if path.ends_with('/') { "**" } else { "" };
        deny_edits.push(format!("Edit(./{path}{glob})"));
        deny_writes.push(format!("./{}", path.trim_end_matches('/')));
    }
    json!({
        "permissions": {
            "blockReadsOutsideWorkingDirectories": true,
            "blockWritesOutsideWorkingDirectories": true,
            "deny": deny_edits,
        },
        "sandbox": {
            "enabled": true,
            "failIfUnavailable": true,
            "allowUnsandboxedCommands": false,
            "autoAllowBashIfSandboxed": turn.verified_project,
            "filesystem": {
                "denyRead": deny_read,
                "allowRead": allow_read,
                "denyWrite": deny_writes,
            },
            "network": {"allowUnixSockets": sockets, "strictAllowlist": true}
        }
    })
    .to_string()
}

pub fn start(turn: &Turn) -> Start {
    let mut list = args(&[
        "--print",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--thinking-display",
        "summarized",
        // File tools stay in the folder, and the person's own settings, hooks, plugins and
        // servers, which are about other work, stay out.
        "--restricted",
        "--safe-mode",
        "--strict-mcp-config",
        "--permission-mode",
        if turn.verified_project {
            "acceptEdits"
        } else {
            "manual"
        },
        "--permission-prompt-tool",
        "stdio",
        "--tools",
    ]);
    list.push(format!("Read,Edit,Write,Glob,Grep,Bash,{ASK}"));
    list.push("--allowedTools".into());
    list.push(format!("Edit(/{})", turn.document.display()));
    // A single slash in a CLI rule anchors it at the project working directory.
    // Keep the glob independent of Windows separators and the folder's name.
    list.push("Edit(/src/scenes/**)".into());
    // The generated scene index also lives under src/scenes. Its deny
    // rule must take precedence over the scene grant in both modes.
    list.extend(["--settings".into(), project_settings(turn)]);
    list.extend(["--append-system-prompt".into(), turn.rules.clone()]);
    let chosen = [
        ("--model", &turn.model),
        ("--effort", &turn.effort),
        ("--resume", &turn.session),
    ];
    for (flag, value) in chosen {
        if let Some(value) = value {
            list.extend([flag.into(), value.clone()]);
        }
    }
    let message = json!({
        "type": "user",
        "message": { "role": "user", "content": [{ "type": "text", "text": turn.prompt }] },
    });
    Start {
        args: list,
        input: format!("{message}\n"),
        talks: true,
        reader: Box::<Claude>::default(),
    }
}

#[derive(Default)]
pub(super) struct Claude {
    /// Steps that were not told, because the question they ask is.
    silent: HashSet<String>,
    tokens: u64,
}

impl Reader for Claude {
    fn read(&mut self, line: &Value) -> Vec<Event> {
        // A helper's progress belongs to its parent step, but the CLI still
        // needs an explicit response to each permission or choice request.
        if line["parent_tool_use_id"].is_string() && line["type"] != "control_request" {
            return Vec::new();
        }
        match text(line, "/type") {
            "system" if text(line, "/subtype") == "init" => {
                vec![Event::Session(text(line, "/session_id").into())]
            }
            "stream_event" => partial(&line["event"]).into_iter().collect(),
            "assistant" => self.message(&line["message"]),
            "user" => self.results(&line["message"]),
            "control_request" => asks(line).into_iter().collect(),
            "result" => self.result(line),
            _ => Vec::new(),
        }
    }
}

/// What to send to answer a question.
pub fn answer(ask: &Ask, reply: &Reply) -> Value {
    let response = match (reply, &ask.about) {
        (Reply::Allow, _) => json!({ "behavior": "allow", "updatedInput": ask.input }),
        (Reply::Answers(answers), About::Questions(questions)) => {
            let questions = questions.iter().map(|q| q.question.clone());
            let answers = questions.zip(answers.iter().map(|a| a.as_str().into()));
            let mut input = ask.input.clone();
            input["answers"] = answers.collect::<serde_json::Map<_, _>>().into();
            json!({ "behavior": "allow", "updatedInput": input })
        }
        _ => json!({ "behavior": "deny", "message": "The person said no." }),
    };
    json!({
        "type": "control_response",
        "response": { "subtype": "success", "request_id": ask.id, "response": response },
    })
}

/// Words as they come. Whole messages repeat them, so text is only read here.
fn partial(event: &Value) -> Option<Event> {
    match text(event, "/type") {
        "content_block_start" => match text(event, "/content_block/type") {
            "text" => Some(Event::Text("\n\n".into())),
            "thinking" => Some(Event::Thinking("\n\n".into())),
            _ => None,
        },
        "content_block_delta" => match text(event, "/delta/type") {
            "text_delta" => Some(Event::Text(text(event, "/delta/text").into())),
            "thinking_delta" => Some(Event::Thinking(text(event, "/delta/thinking").into())),
            _ => None,
        },
        _ => None,
    }
}

impl Claude {
    fn message(&mut self, message: &Value) -> Vec<Event> {
        let mut events = Vec::new();
        for block in message["content"].as_array().into_iter().flatten() {
            if text(block, "/type") != "tool_use" {
                continue;
            }
            let id = text(block, "/id");
            if text(block, "/name") == ASK {
                self.silent.insert(id.into());
                continue;
            }
            events.push(Event::Started(step(
                id,
                text(block, "/name"),
                &block["input"],
            )));
        }
        let usage = &message["usage"];
        let tokens = number(usage, "/input_tokens")
            + number(usage, "/cache_read_input_tokens")
            + number(usage, "/cache_creation_input_tokens");
        if tokens > 0 && tokens != self.tokens {
            self.tokens = tokens;
            events.push(Event::Context { tokens, of: None });
        }
        events
    }

    fn results(&mut self, message: &Value) -> Vec<Event> {
        let blocks = message["content"].as_array().into_iter().flatten();
        let results = blocks.filter(|b| text(b, "/type") == "tool_result");
        let told = results.filter_map(|result| {
            let id = text(result, "/tool_use_id");
            if self.silent.remove(id) {
                return None;
            }
            let failed = result["is_error"].as_bool().unwrap_or(false);
            Some(Event::Finished {
                id: id.into(),
                error: failed.then(|| words(&result["content"])),
            })
        });
        told.collect()
    }

    fn result(&self, line: &Value) -> Vec<Event> {
        let models = line["modelUsage"].as_object();
        let windows = models.into_iter().flat_map(|m| m.values());
        let of = windows.map(|m| number(m, "/contextWindow")).max();
        let mut events = Vec::new();
        if self.tokens > 0 {
            events.push(Event::Context {
                tokens: self.tokens,
                of: of.filter(|of| *of > 0),
            });
        }
        events.push(Event::Ended(match line["is_error"].as_bool() {
            Some(true) => Err(reason(line)),
            _ => Ok(()),
        }));
        events
    }
}

fn reason(line: &Value) -> Failure {
    let errors = line["errors"].as_array().into_iter().flatten();
    let errors: Vec<_> = errors.filter_map(Value::as_str).collect();
    match (text(line, "/result"), errors.is_empty()) {
        ("", true) => Failure::Other(text(line, "/subtype").replace('_', " ")),
        ("", false) => failure(&errors.join("\n")),
        (result, _) => failure(result),
    }
}

/// The text of a tool's answer, which is a string or a list of blocks.
fn words(content: &Value) -> String {
    match content {
        Value::String(words) => words.clone(),
        Value::Array(blocks) => blocks.iter().map(|b| text(b, "/text")).collect(),
        _ => String::new(),
    }
}

fn step(id: &str, tool: &str, input: &Value) -> Step {
    let (kind, what) = match tool {
        "Read" => (StepKind::Read, text(input, "/file_path")),
        "Edit" | "Write" => (StepKind::Edit, text(input, "/file_path")),
        "Bash" => (StepKind::Command, text(input, "/command")),
        "Glob" | "Grep" => (StepKind::Search, text(input, "/pattern")),
        _ => (StepKind::Other, tool),
    };
    Step {
        id: id.into(),
        kind,
        what: what.into(),
    }
}

fn asks(line: &Value) -> Option<Event> {
    let request = &line["request"];
    if text(request, "/subtype") != "can_use_tool" {
        return None;
    }
    let (tool, input) = (text(request, "/tool_name"), &request["input"]);
    let about = if tool == ASK {
        let questions = input["questions"].as_array().into_iter().flatten();
        About::Questions(questions.map(question).collect())
    } else {
        About::Permission(step(text(request, "/tool_use_id"), tool, input))
    };
    Some(Event::Asks(Ask {
        id: text(line, "/request_id").into(),
        input: input.clone(),
        about,
    }))
}

fn question(question: &Value) -> Question {
    let options = question["options"].as_array().into_iter().flatten();
    Question {
        question: text(question, "/question").into(),
        options: options
            .map(|o| (text(o, "/label").into(), text(o, "/description").into()))
            .collect(),
        several: question["multiSelect"].as_bool().unwrap_or(false),
    }
}
