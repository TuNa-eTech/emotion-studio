//! Antigravity: `agy`, with JSON lines both ways. It cannot ask anything in this mode.

use serde_json::{Value, json};

use crate::{Event, Failure, Reader, Start, Step, StepKind, Turn, args, failure, number, text};

pub fn start(turn: &Turn) -> Start {
    let mut list = args(&[
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        // Edits in the folder need no question, and commands run in a sandbox. What is not
        // allowed here is refused.
        "--mode",
        "accept-edits",
        "--sandbox",
        "--no-server",
        "--settings",
    ]);
    // An unconditional command(studio) rule also authorizes unsandboxed
    // calls. Mount only the private helper and keep commands in the sandbox.
    let mut allow = Vec::new();
    if let Some(dir) = turn.helpers() {
        allow.push(format!("read_file({})", dir.display()));
    }
    let deny: Vec<_> = crate::PROTECTED_PATHS
        .iter()
        .map(|file| {
            format!(
                "write_file({})",
                turn.folder.join(file.trim_end_matches('/')).display()
            )
        })
        .collect();
    list.push(json!({
        "allowNonWorkspaceAccess": false,
        "toolPermission": if turn.verified_project { "proceed-in-sandbox" } else { "request-review" },
        "permissions": {"allow": allow, "deny": deny}
    }).to_string());
    // Its models have one name for each effort.
    if let Some(model) = &turn.model {
        let effort = turn.effort.iter().map(|effort| format!("-{effort}"));
        list.extend([
            "--model".into(),
            model.clone() + &effort.collect::<String>(),
        ]);
    }
    if let Some(session) = &turn.session {
        list.extend(["--conversation".into(), session.clone()]);
    }
    // It has no place for rules of its own.
    let content = format!("<rules>\n{}\n</rules>\n\n{}", turn.rules, turn.prompt);
    let message = json!({ "event": "user", "message": { "content": content } });
    Start {
        args: list,
        input: format!("{message}\n"),
        talks: false,
        reader: Box::<Antigravity>::default(),
    }
}

#[derive(Default)]
struct Antigravity {
    /// The step whose words are coming in.
    speaking: Option<u64>,
}

impl Reader for Antigravity {
    fn read(&mut self, line: &Value) -> Vec<Event> {
        match text(line, "/event") {
            "init" => vec![Event::Session(text(line, "/conversation_id").into())],
            "step_update" => self.step(&line["step_update"]),
            "result" => vec![Event::Ended(end(&line["result"]))],
            _ => Vec::new(),
        }
    }
}

impl Antigravity {
    fn step(&mut self, update: &Value) -> Vec<Event> {
        let index = number(update, "/step_index");
        match text(update, "/step_type") {
            "agent_response" => {
                let mut events = Vec::new();
                let words = text(update, "/text_delta");
                if !words.is_empty() {
                    let new = self.speaking.replace(index) != Some(index);
                    let space = if new { "\n\n" } else { "" };
                    events.push(Event::Text(format!("{space}{words}")));
                }
                let usage = &update["usage"];
                let tokens = number(usage, "/input_tokens") + number(usage, "/cache_read_tokens");
                if tokens > 0 {
                    events.push(Event::Context { tokens, of: None });
                }
                events
            }
            "tool" => {
                let info = &update["tool_info"];
                let id = index.to_string();
                let error = match text(update, "/state") {
                    "ACTIVE" => {
                        let tool = text(update, "/tool_name");
                        return vec![Event::Started(step(id, tool, &info["parameters"]))];
                    }
                    "ERROR" => Some(text(info, "/error/message").into()),
                    _ => exit(text(info, "/output")),
                };
                vec![Event::Finished { id, error }]
            }
            _ => Vec::new(),
        }
    }
}

/// The output of a command that failed, which counts as a finished step.
fn exit(output: &str) -> Option<String> {
    let code = output.strip_prefix("Command exited with code ")?;
    let (code, output) = code.split_once('.')?;
    let output = output.trim_start().trim_start_matches("Command output:");
    (code != "0").then(|| output.trim().into())
}

fn step(id: String, tool: &str, parameters: &Value) -> Step {
    let first = |names: &[&str]| {
        let found = names.iter().find_map(|name| parameters[name].as_str());
        found.unwrap_or(tool).to_owned()
    };
    let (kind, what) = match tool {
        "read_file" | "view_file" | "list_dir" => (
            StepKind::Read,
            first(&["Path", "AbsolutePath", "DirectoryPath"]),
        ),
        "edit_file"
        | "write_file"
        | "write_to_file"
        | "replace_file_content"
        | "multi_replace_file_content" => (StepKind::Edit, first(&["Path", "TargetFile"])),
        "run_command" => (StepKind::Command, first(&["CommandLine"])),
        "grep_search" | "search_web" => (StepKind::Search, first(&["Query", "query"])),
        _ => (StepKind::Other, tool.into()),
    };
    Step { id, kind, what }
}

fn end(result: &Value) -> Result<(), Failure> {
    if text(result, "/status") != "SUCCESS" {
        return Err(failure(text(result, "/error")));
    }
    // It ends without a word after something was refused.
    let refused = text(result, "/denied_actions/0/display_name");
    match text(result, "/response").trim().is_empty() && !refused.is_empty() {
        true => Err(Failure::Refused(refused.into())),
        false => Ok(()),
    }
}
