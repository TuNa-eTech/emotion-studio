//! Codex: `codex exec --json`. It takes the prompt as plain text and cannot ask anything.

use std::path::Path;

use serde_json::Value;

use crate::{Event, Reader, Start, Step, StepKind, Turn, args, failure, text};

/// A TOML inline table keeps dots in filenames out of the config key path.
/// Codex's built-in workspace-write sandbox can still read sibling projects.
fn filesystem(turn: &Turn) -> String {
    let mut rules = vec![r#"":minimal"="read""#.to_owned()];
    let mut grant = |path: &Path, access: &str| {
        let key = Value::from(path.to_string_lossy().as_ref());
        rules.push(format!(r#"{key}="{access}""#));
    };
    // Libraries may be inside the system temp directory. A more specific
    // grant for this project wins over the deny rule for its parent.
    if let Some(parent) = turn.folder.parent() {
        grant(parent, "deny");
    }
    if turn.verified_project {
        grant(&turn.folder, "write");
        for file in crate::PROTECTED_PATHS {
            grant(&turn.folder.join(file.trim_end_matches('/')), "read");
        }
        // The private helper uses per-call FIFOs beside the executable.
        if let Some(helpers) = turn.helpers() {
            let name = &turn.command.0;
            grant(helpers, "write");
            grant(
                &helpers.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
                "read",
            );
        }
    } else {
        grant(&turn.folder, "read");
    }
    format!("permissions.studio.filesystem={{{}}}", rules.join(","))
}

pub fn start(turn: &Turn) -> Start {
    let mut list = args(&[
        "exec",
        "--json",
        "--skip-git-repo-check",
        // --sandbox overrides the named profile, including its read limits.
        "--strict-config",
        "-c",
        r#"default_permissions="studio""#,
        "-c",
        "permissions.studio.network.enabled=false",
        // The person's servers and hooks are about other work. The sign-in is kept.
        "--ignore-user-config",
        "-C",
    ]);
    list.push(turn.folder.display().to_string());
    list.extend(["-c".into(), filesystem(turn)]);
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

    fn project_turn(library: &Path) -> Turn {
        let folder = library.join("My film, part 2");
        let helpers = library.join("Turn helpers");
        std::fs::create_dir(&folder).unwrap();
        std::fs::create_dir(&helpers).unwrap();
        std::fs::write(
            helpers.join(format!("studio{}", std::env::consts::EXE_SUFFIX)),
            [],
        )
        .unwrap();
        Turn {
            agent: crate::Agent::Codex,
            document: folder.join("project.json"),
            folder,
            verified_project: true,
            command: ("studio".into(), helpers),
            rules: String::new(),
            prompt: "Edit this draft".into(),
            model: None,
            effort: None,
            session: None,
        }
    }

    #[test]
    fn codex_confines_new_and_resumed_turns_to_the_project() {
        let library = tempfile::tempdir().unwrap();
        let library = library.path().canonicalize().unwrap();
        let mut turn = project_turn(&library);
        let folder = &turn.folder;
        let helpers = &turn.command.1;
        for verified in [true, false] {
            turn.verified_project = verified;
            for session in [None, Some("s1".into())] {
                turn.session = session;
                let args = start(&turn).args;
                assert!(args.iter().any(|flag| flag == "--strict-config"));
                assert!(!args.iter().any(|flag| flag == "--sandbox"));
                for setting in [
                    r#"default_permissions="studio""#,
                    r#"approval_policy="never""#,
                    "permissions.studio.network.enabled=false",
                ] {
                    assert!(args.windows(2).any(|pair| pair == ["-c", setting]));
                }
                let rules = args
                    .iter()
                    .find_map(|arg| arg.strip_prefix("permissions.studio.filesystem="))
                    .unwrap();
                let check = |path: &Path, access: &str| {
                    let key = Value::from(path.to_str().unwrap());
                    assert!(rules.contains(&format!(r#"{key}="{access}""#)), "{rules}");
                };
                check(&library, "deny");
                check(folder, if verified { "write" } else { "read" });
                if verified {
                    check(helpers, "write");
                    check(
                        &helpers.join(format!("studio{}", std::env::consts::EXE_SUFFIX)),
                        "read",
                    );
                    for path in crate::PROTECTED_PATHS {
                        check(&folder.join(path.trim_end_matches('/')), "read");
                    }
                } else {
                    assert!(!rules.contains(r#""write""#));
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires Codex CLI with named permission profiles"]
    fn codex_opens_a_session_when_it_is_installed_as_a_link() {
        use std::{
            io::{BufRead, BufReader},
            os::unix::fs::symlink,
            process::Stdio,
        };
        let tmp = tempfile::tempdir().unwrap();
        let library = tmp.path().canonicalize().unwrap();
        let turn = project_turn(&library);
        // Codex reads this file through its sandbox before it opens a session.
        std::fs::write(turn.folder.join("AGENTS.md"), "Rules").unwrap();
        // The sandbox lets programs start from the system temp directory, even by a link.
        let other = tempfile::tempdir_in("/tmp").unwrap();
        let installed = crate::Tools::find().program(crate::Agent::Codex).unwrap();
        symlink(
            installed.canonicalize().unwrap(),
            other.path().join("codex"),
        )
        .unwrap();
        let tools = crate::Tools::at(format!("{}:/usr/bin:/bin", other.path().display()));
        let Start {
            args: mut list,
            input,
            ..
        } = start(&turn);
        let prompt = other.path().join("prompt");
        std::fs::write(&prompt, input).unwrap();
        // No sign-in, and a provider that is not there: nothing is sent to a model.
        let offline = args(&[
            "-c",
            r#"model_provider="offline""#,
            "-c",
            r#"model_providers.offline={name="offline",base_url="http://127.0.0.1:9/v1",wire_api="responses"}"#,
        ]);
        list.splice(1..1, offline);
        let mut child = tools
            .command(crate::Agent::Codex, None)
            .unwrap()
            .current_dir(&turn.folder)
            .env("CODEX_HOME", other.path())
            .args(list)
            .stdin(std::fs::File::open(prompt).unwrap())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let opened = lines
            .map_while(Result::ok)
            .any(|line| line.contains("thread.started"));
        let _ = child.kill();
        let _ = child.wait();
        assert!(opened);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires Codex CLI with named permission profiles"]
    fn codex_sandbox_blocks_neighboring_projects_in_temp() {
        use std::{fs, os::unix::fs::symlink, process::Command};
        let tmp = tempfile::tempdir_in("/tmp").unwrap();
        let library = tmp.path().canonicalize().unwrap();
        let turn = project_turn(&library);
        let sibling = library.join("other");
        fs::create_dir(&sibling).unwrap();
        fs::write(sibling.join("draft"), "private").unwrap();
        symlink(&sibling, turn.folder.join("link")).unwrap();
        fs::create_dir(turn.folder.join("assets")).unwrap();
        fs::write(turn.folder.join("assets/clip"), "original").unwrap();
        let launch = start(&turn);
        let mut command = Command::new("codex");
        command
            .current_dir(&turn.folder)
            .env("HOME", &library)
            .env("CODEX_HOME", &library)
            .arg("sandbox");
        for pair in launch.args.windows(2).filter(|p| p[0] == "-c") {
            command.args(pair);
        }
        let output = command
            .args([
                "--",
                "/bin/sh",
                "-c",
                r#"
            echo working > draft && cat draft || exit 1
            cat assets/clip || exit 1
            echo changed > assets/clip && exit 1
            for dir in ../other link; do
                cat "$dir/draft" && exit 1
                echo changed > "$dir/draft" && exit 1
            done
            exit 0
        "#,
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"working\noriginal");
        assert_eq!(
            fs::read_to_string(sibling.join("draft")).unwrap(),
            "private"
        );
        assert_eq!(
            fs::read_to_string(turn.folder.join("assets/clip")).unwrap(),
            "original"
        );
    }

    #[test]
    fn commands_show_without_their_shell() {
        assert_eq!(plain("/bin/zsh -lc 'studio check'"), "studio check");
        assert_eq!(plain("bash -lc \"studio still 75\""), "studio still 75");
        assert_eq!(plain("bash -lc ls"), "ls");
        assert_eq!(plain("grep -lc x"), "grep -lc x");
        assert_eq!(plain("a b -lc 'x'"), "a b -lc 'x'");
    }
}
