//! Tool-free conversations. No project, helper binary, or resumable CLI session is involved.
use std::path::Path;

use crate::{Agent, Run, Start, Tools, args, claude::Claude, codex::Codex};
use serde_json::json;

pub struct Writing {
    pub agent: Agent,
    pub rules: &'static str,
    pub prompt: String,
    pub model: Option<String>,
}

impl Writing {
    pub fn available(agent: Agent) -> bool {
        // Emotion uses the native harness without a project, tools or a previous session.
        matches!(agent, Agent::Claude | Agent::Codex | Agent::Emotion)
    }

    pub fn run(
        self,
        scratch: &Path,
        tools: &Tools,
        wake: impl Fn() + Send + 'static,
    ) -> Option<Run> {
        let agent = self.agent;
        let start = self.start()?;
        Some(Run::launch(agent, scratch, None, start, tools, wake))
    }

    fn start(self) -> Option<Start> {
        let mut start = match self.agent {
            Agent::Claude => Start {
                args: args(&[
                    "--print",
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                    "--verbose",
                    "--include-partial-messages",
                    "--restricted",
                    "--safe-mode",
                    "--strict-mcp-config",
                    "--no-session-persistence",
                    "--permission-mode",
                    "manual",
                    "--tools",
                    "",
                    "--append-system-prompt",
                    self.rules,
                ]),
                input: format!(
                    "{}\n",
                    json!({
                        "type":"user", "message":{"role":"user","content":[{"type":"text","text": self.prompt}]}
                    })
                ),
                talks: false,
                reader: Box::<Claude>::default(),
            },
            Agent::Codex => {
                // Read-only alone still allows shell reads. Reject CLI versions without
                // explicit opt-outs rather than retrying with broader permissions.
                let mut flags = args(&[
                    "exec",
                    "--json",
                    "--skip-git-repo-check",
                    "--sandbox",
                    "read-only",
                    "--ignore-user-config",
                    "--ephemeral",
                    "--no-subagents",
                    "-c",
                    "approval_policy=\"never\"",
                    "-c",
                    "web_search=\"disabled\"",
                    "-c",
                    &format!("developer_instructions={}", json!(self.rules)),
                ]);
                for feature in [
                    "shell_tool",
                    "unified_exec",
                    "apps",
                    "plugins",
                    "memories",
                    "view_image",
                    "image_generation",
                    "multi_agent_v2",
                ] {
                    flags.extend(args(&["--disable", feature]));
                }
                Start {
                    args: flags,
                    input: self.prompt,
                    talks: false,
                    reader: Box::<Codex>::default(),
                }
            }
            // Plan mode still exposes file reads. Never fall back to the editing adapter.
            Agent::Antigravity | Agent::Emotion => return None,
        };
        if let Some(model) = self.model {
            start.args.push(format!("--model={model}"));
        }
        if self.agent == Agent::Codex {
            start.args.push("-".into());
        }
        Some(start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writing_sessions_are_fresh_and_cannot_use_studio_or_shell_tools() {
        for agent in Agent::ALL {
            let launch = Writing {
                agent,
                rules: "Propose only.",
                prompt: "Private message".into(),
                model: Some("example".into()),
            }
            .start();
            assert_eq!(
                launch.is_some(),
                Writing::available(agent) && agent.cli().is_some()
            );
            let Some(launch) = launch else {
                assert!(matches!(agent, Agent::Antigravity | Agent::Emotion));
                continue;
            };
            assert!(launch.input.contains("Private message"));
            let flags = launch.args.join(" ");
            for forbidden in [
                "Private message",
                "studio",
                "project.json",
                "resume",
                "allowedTools",
                "bypass",
                "skip-permissions",
                "workspace-write",
            ] {
                assert!(!flags.contains(forbidden));
            }
            match agent {
                Agent::Codex => {
                    assert!(flags.contains("--sandbox read-only"));
                    assert!(flags.contains("--ephemeral --no-subagents"));
                    for feature in [
                        "shell_tool",
                        "unified_exec",
                        "plugins",
                        "apps",
                        "view_image",
                    ] {
                        assert!(flags.contains(&format!("--disable {feature}")));
                    }
                }
                Agent::Claude => {
                    assert!(launch.args.windows(2).any(|pair| pair == ["--tools", ""]));
                    assert!(flags.contains("--strict-mcp-config --no-session-persistence"));
                }
                _ => unreachable!(),
            }
        }
    }
}
