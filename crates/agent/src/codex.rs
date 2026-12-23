//! Codex: `codex exec --json`. It takes the prompt as plain text and cannot ask anything.

use serde_json::Value;

use crate::{Event, Reader, Start, Step, StepKind, Turn, args, failure, text};

pub fn start(turn: &Turn) -> Start {
    let mut list = args(&[
        "exec",
        "--json",
        "--skip-git-repo-check",
        // Commands and edits can only write in the folder, and what the sandbox stops is
        // refused: nobody is there to ask.
        "--sandbox",
        "workspace-write",
        // The person's servers and hooks are about other work. The sign-in is kept.
        "--ignore-user-config",
        "-C",
    ]);
    list.push(turn.folder.display().to_string());
    let mut set = |key: &str, value: &str| {
        // A JSON string is also a TOML string.
        list.extend(["-c".into(), format!("{key}={}", Value::from(value))]);
    };
    set("approval_policy", "never");
    set("developer_instructions", &turn.rules);
    if let Some(effort) = &turn.effort {
        set("model_reasoning_effort", effort);
    }
    if let Some(model) = &turn.model {
        list.extend(["-m".into(), model.clone()]);
    }
    if let Some(session) = &turn.session {
        list.extend(["resume".into(), session.clone()]);
    }
    list.push("-".into());
    Start {
        args: list,
        input: turn.prompt.clone(),
        talks: false,
        reader: Box::<Codex>::default(),
    }
}

#[derive(Default)]
pub(super) struct Codex {
    /// The last complaint, for a turn that fails without saying why.
    error: String,
}

impl Reader for Codex {
    fn read(&mut self, line: &Value) -> Vec<Event> {
        match text(line, "/type") {
            "thread.started" => vec![Event::Session(text(line, "/thread_id").into())],
            "item.started" => started(&line["item"]).into_iter().collect(),
            "item.completed" => completed(&line["item"]),
            "error" => {
                self.error = text(line, "/message").into();
                Vec::new()
            }
            // Its token counts add up over the turn, so they do not say how full the context is.
            "turn.completed" => vec![Event::Ended(Ok(()))],
            "turn.failed" => {
                let words = match text(line, "/error/message") {
                    "" => &self.error,
                    words => words,
                };
                vec![Event::Ended(Err(failure(words)))]
            }
            _ => Vec::new(),
        }
    }
}

fn started(item: &Value) -> Option<Event> {
    let (kind, what) = match text(item, "/type") {
        "command_execution" => (StepKind::Command, plain(text(item, "/command"))),
        "file_change" => (StepKind::Edit, text(item, "/changes/0/path")),
        "web_search" => (StepKind::Search, text(item, "/query")),
        "mcp_tool_call" => (StepKind::Other, text(item, "/tool")),
        _ => return None,
    };
    Some(Event::Started(Step {
        id: text(item, "/id").into(),
        kind,
        what: what.into(),
    }))
}

fn completed(item: &Value) -> Vec<Event> {
    match text(item, "/type") {
        "agent_message" => vec![Event::Text(format!("\n\n{}", text(item, "/text")))],
        "reasoning" => vec![Event::Thinking(format!("\n\n{}", text(item, "/text")))],
        _ => {
            // Some items only come when they are done, so the start is told again. Telling a
            // step twice changes nothing.
            let Some(start) = started(item) else {
                return Vec::new();
            };
            let failed = matches!(text(item, "/status"), "failed" | "declined");
            let error = failed.then(|| {
                let output = [
                    text(item, "/aggregated_output"),
                    text(item, "/error/message"),
                ];
                output.concat()
            });
            let id = text(item, "/id").into();
            vec![start, Event::Finished { id, error }]
        }
    }
}

/// A command without the shell around it: `/bin/zsh -lc 'studio check'`.
fn plain(command: &str) -> &str {
    let Some((shell, inner)) = command.split_once(" -lc ") else {
        return command;
    };
    if shell.contains(' ') || !shell.ends_with("sh") {
        return command;
    }
    let quoted = ['\'', '"'].iter().find_map(|q| {
        let inner = inner.strip_prefix(*q)?.strip_suffix(*q)?;
        (!inner.contains(*q)).then_some(inner)
    });
    quoted.unwrap_or(inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_show_without_their_shell() {
        assert_eq!(plain("/bin/zsh -lc 'studio check'"), "studio check");
        assert_eq!(plain("bash -lc \"studio still 75\""), "studio still 75");
        assert_eq!(plain("bash -lc ls"), "ls");
        assert_eq!(plain("grep -lc x"), "grep -lc x");
        assert_eq!(plain("a b -lc 'x'"), "a b -lc 'x'");
    }
}
