//! Finds the agents on this computer, and what they offer.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::{Agent, args, text};

/// Where installers put programs. An app started from the Finder knows none of these.
#[cfg(unix)]
const FOLDERS: [&str; 6] = [
    ".local/bin",
    ".bun/bin",
    ".npm-global/bin",
    ".volta/bin",
    "/opt/homebrew/bin",
    "/usr/local/bin",
];
/// Around the path in what a login shell prints, as its start files may print too.
#[cfg(unix)]
const MARK: &str = "__emotion_path__";
const PATIENCE: Duration = Duration::from_secs(20);

/// Where to look for programs.
#[derive(Clone, Debug)]
pub struct Tools {
    path: OsString,
}

/// An agent that can work.
#[derive(Clone, Debug, PartialEq)]
pub struct Ready {
    /// The agent's own choice first, then the others.
    pub models: Vec<Model>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    /// `None` is the agent's own choice.
    pub id: Option<String>,
    pub name: String,
    /// From little to much thinking. Empty if it cannot be chosen.
    pub efforts: Vec<String>,
}

/// Why an agent cannot work.
#[derive(Clone, Debug, PartialEq)]
pub enum Missing {
    NotInstalled,
    SignedOut,
    /// It is there but does not answer.
    Broken(String),
}

impl Tools {
    #[cfg(windows)]
    pub fn find() -> Self {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let npm = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("npm"));
        let local = std::env::home_dir().map(|p| p.join(".local/bin"));
        let paths = std::env::split_paths(&path)
            .chain(npm)
            .chain(local)
            .filter(|p| p.is_absolute());
        Self::at(std::env::join_paths(paths).unwrap_or_default())
    }

    /// Looks where the person's terminal does. Starts a shell, so it can take a second.
    #[cfg(unix)]
    pub fn find() -> Self {
        let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/zsh".into());
        let mut command = Command::new(shell);
        command.args(["-lic", &format!("printf '{MARK}%s{MARK}' \"$PATH\"")]);
        let mut said = String::new();
        let _ = converse(&mut command, "", Duration::from_secs(5), |line| {
            said.push_str(line);
            said.matches(MARK).count() >= 2
        });
        let login = said.split(MARK).nth(1).unwrap_or_default();
        let home = std::env::home_dir().unwrap_or_default();
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let folders = std::env::split_paths(login)
            .chain(std::env::split_paths(&inherited))
            .chain(FOLDERS.iter().map(|f| home.join(f)));
        let mut unique: Vec<PathBuf> = Vec::new();
        for folder in folders.filter(|f| f.is_absolute()) {
            if !unique.contains(&folder) {
                unique.push(folder);
            }
        }
        Self {
            path: std::env::join_paths(unique).unwrap_or(inherited),
        }
    }

    /// Looks in these folders only.
    pub fn at(path: impl Into<OsString>) -> Self {
        Self { path: path.into() }
    }

    pub fn program(&self, agent: Agent) -> Option<PathBuf> {
        #[cfg(windows)]
        let extensions = ["exe", "cmd", "bat"];
        #[cfg(unix)]
        let extensions = [""];
        let program = agent.cli()?.program;
        std::env::split_paths(&self.path)
            .flat_map(|folder| extensions.map(|ext| folder.join(program).with_extension(ext)))
            .find(|file| file.is_file())
    }

    /// A command that runs an agent's program, with `first` before the other folders.
    pub(crate) fn command(&self, agent: Agent, first: Option<&Path>) -> Option<Command> {
        let mut program = self.program(agent)?;
        if agent == Agent::Codex {
            program = unlinked(program);
        }
        let mut command = Command::new(program);
        let folders = first.map(Path::to_path_buf).into_iter();
        let path = std::env::join_paths(folders.chain(std::env::split_paths(&self.path)));
        command.env("PATH", path.as_deref().unwrap_or(&self.path));
        // Set when Claude Code itself started this app: the rest is about that session.
        if std::env::var_os("CLAUDECODE").is_some() {
            for (name, _) in std::env::vars_os() {
                if name.to_string_lossy().starts_with("CLAUDE") {
                    command.env_remove(name);
                }
            }
        }
        Some(command)
    }

    /// Whether an agent is there and signed in, and its models. Takes seconds and uses nothing
    /// of the person's allowance.
    pub fn check(&self, agent: Agent) -> Result<Ready, Missing> {
        let command = |list: &[&str]| {
            let mut command = self.command(agent, None).ok_or(Missing::NotInstalled)?;
            // Not in a folder that could have settings for the agent.
            command.args(args(list)).current_dir(std::env::temp_dir());
            Ok(command)
        };
        match agent {
            Agent::Claude => {
                let status = all(&mut command(&["auth", "status"])?)?;
                let status: Value = serde_json::from_str(&status).unwrap_or_default();
                if status["loggedIn"] == false {
                    return Err(Missing::SignedOut);
                }
                claude_models(&mut command(&[
                    "--print",
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                    "--verbose",
                    "--no-session-persistence",
                    "--restricted",
                    "--safe-mode",
                    "--strict-mcp-config",
                ])?)
            }
            Agent::Codex => {
                let status = command(&["login", "status"])?
                    .stdin(Stdio::null())
                    .output()
                    .map_err(|e| Missing::Broken(e.to_string()))?;
                if !status.status.success() {
                    return Err(Missing::SignedOut);
                }
                codex_models(&mut command(&["app-server"])?)
            }
            Agent::Emotion => Err(Missing::Broken("Emotion uses your account".into())),
            Agent::Antigravity => {
                let list = all(&mut command(&["models"])?)?;
                let models = antigravity_models(&list);
                // Signed out, it prints how to sign in instead.
                match models.len() {
                    1 => Err(Missing::SignedOut),
                    _ => Ok(Ready { models }),
                }
            }
        }
    }
}

/// Codex starts itself again inside its sandbox, by the path it was started with. macOS refuses
/// that for a link, so the file behind the link is used.
#[cfg(unix)]
fn unlinked(program: PathBuf) -> PathBuf {
    match program.canonicalize() {
        // Volta, mise and others link to one program that goes by the name it is called with.
        Ok(file)
            if file
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("codex")) =>
        {
            file
        }
        _ => program,
    }
}

#[cfg(windows)]
fn unlinked(program: PathBuf) -> PathBuf {
    program
}

/// Runs a command, gives it `input` and reads lines until `done` says so. The command is then
/// ended.
fn converse(
    command: &mut Command,
    input: &str,
    patience: Duration,
    mut done: impl FnMut(&str) -> bool,
) -> Result<(), Missing> {
    let broken = |e: std::io::Error| Missing::Broken(e.to_string());
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(broken)?;
    let mut to = child.stdin.take();
    if let Some(to) = &mut to {
        // It may have ended already; then there is nothing to read either.
        let _ = to.write_all(input.as_bytes());
    }
    if input.is_empty() {
        to = None;
    }
    let from = child.stdout.take().expect("stdout is piped");
    let (send, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(from).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line).into_owned();
            if send.send(line).is_err() {
                return;
            }
        }
    });
    let until = Instant::now() + patience;
    let result = loop {
        let left = until.saturating_duration_since(Instant::now());
        match lines.recv_timeout(left) {
            Ok(line) if done(&line) => break Ok(()),
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                break Err(Missing::Broken("no answer".into()));
            }
        }
    };
    drop(to);
    let _ = child.kill();
    let _ = child.wait();
    result
}

/// All a command prints.
fn all(command: &mut Command) -> Result<String, Missing> {
    let mut said = String::new();
    converse(command, "", PATIENCE, |line| {
        said.push_str(line);
        said.push('\n');
        false
    })?;
    Ok(said)
}

/// The answer to the request `id` among JSON lines.
fn answer(
    command: &mut Command,
    input: &str,
    found: impl Fn(&Value) -> Option<Value>,
) -> Result<Value, Missing> {
    let mut answer = None;
    converse(command, input, PATIENCE, |line| {
        let line = serde_json::from_str::<Value>(line).unwrap_or_default();
        answer = found(&line);
        answer.is_some()
    })?;
    answer.ok_or_else(|| Missing::Broken("no list of models".into()))
}

fn claude_models(command: &mut Command) -> Result<Ready, Missing> {
    let hello = json!({
        "type": "control_request",
        "request_id": "models",
        "request": { "subtype": "initialize" },
    });
    let list = answer(command, &format!("{hello}\n"), |line| {
        line.pointer("/response/response/models").cloned()
    })?;
    let list = list.as_array().cloned().unwrap_or_default();
    let model = |m: &Value| Model {
        id: Some(text(m, "/value").into()),
        name: text(m, "/displayName").into(),
        efforts: strings(&m["supportedEffortLevels"]),
    };
    let (own, others): (Vec<_>, Vec<_>) = list.iter().partition(|m| m["value"] == "default");
    let own = own.first().map(|own| {
        let same = others
            .iter()
            .find(|m| m["resolvedModel"] == own["resolvedModel"]);
        Model {
            id: None,
            name: same.map_or("", |m| text(m, "/displayName")).into(),
            ..model(own)
        }
    });
    let models = std::iter::once(own.unwrap_or_default());
    Ok(Ready {
        models: models.chain(others.into_iter().map(model)).collect(),
    })
}

fn codex_models(command: &mut Command) -> Result<Ready, Missing> {
    let lines = [
        json!({ "id": 0, "method": "initialize", "params": {
            "clientInfo": { "name": "emotion_studio", "version": env!("CARGO_PKG_VERSION") },
        } }),
        json!({ "method": "initialized" }),
        json!({ "id": 1, "method": "model/list", "params": { "includeHidden": false } }),
    ];
    let input: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let list = answer(command, &input, |line| {
        (line["id"] == 1).then(|| line["result"]["data"].clone())
    })?;
    let list = list.as_array().cloned().unwrap_or_default();
    let model = |m: &Value| {
        let efforts = m["supportedReasoningEfforts"].as_array();
        let efforts = efforts.into_iter().flatten();
        Model {
            id: Some(text(m, "/model").into()),
            name: text(m, "/displayName").into(),
            efforts: efforts
                .map(|e| text(e, "/reasoningEffort").into())
                .collect(),
        }
    };
    let own = list.iter().find(|m| m["isDefault"] == true);
    let own = own.map(|own| Model {
        id: None,
        ..model(own)
    });
    let models = std::iter::once(own.unwrap_or_default());
    Ok(Ready {
        models: models.chain(list.iter().map(model)).collect(),
    })
}

/// `agy models` prints `gemini-x-high <tab> Gemini X (High)`: one line for each effort.
fn antigravity_models(list: &str) -> Vec<Model> {
    let mut models = vec![Model::default()];
    for (id, name) in list.lines().filter_map(|line| line.split_once('\t')) {
        let (id, name) = (id.trim(), name.trim());
        let split = name.strip_suffix(')').and_then(|n| n.rsplit_once(" ("));
        let split = split.and_then(|(name, effort)| {
            let effort = effort.to_lowercase();
            let id = id.strip_suffix(&effort)?.strip_suffix('-')?;
            Some((id, name, effort))
        });
        let (id, name, effort) = match split {
            Some((id, name, effort)) => (id, name, Some(effort)),
            None => (id, name, None),
        };
        match models.iter_mut().find(|m| m.id.as_deref() == Some(id)) {
            Some(model) => model.efforts.extend(effort),
            None => models.push(Model {
                id: Some(id.into()),
                name: name.into(),
                efforts: effort.into_iter().collect(),
            }),
        }
    }
    let order = ["none", "low", "medium", "high", "xhigh", "max"];
    for model in &mut models {
        let place = |effort: &String| order.iter().position(|o| o == effort);
        model.efforts.sort_by_key(place);
    }
    models
}

fn strings(list: &Value) -> Vec<String> {
    let list = list.as_array().into_iter().flatten();
    list.filter_map(|s| Some(s.as_str()?.to_owned())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_agent_is_found_in_a_directory_with_spaces() {
        let root = tempfile::tempdir().unwrap();
        let bin = root.path().join("agent tools");
        std::fs::create_dir(&bin).unwrap();
        let exe = bin.join(format!("codex{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&exe, "").unwrap();
        let tools = Tools::at(std::env::join_paths([bin]).unwrap());
        assert_eq!(tools.program(Agent::Codex), Some(exe));
        assert_eq!(tools.program(Agent::Claude), None);
    }

    #[cfg(unix)]
    #[test]
    fn codex_is_started_from_the_file_behind_a_link() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let started = |agent: Agent, file: &str| {
            let folder = tempfile::tempdir_in(&root).unwrap().keep();
            let (file, bin) = (folder.join(file), folder.join("bin"));
            std::fs::write(&file, "").unwrap();
            std::fs::create_dir(&bin).unwrap();
            let link = bin.join(agent.cli().unwrap().program);
            // Installers link to a link that follows the current version.
            symlink(&file, folder.join("current")).unwrap();
            symlink(folder.join("current"), &link).unwrap();
            let command = Tools::at(&bin).command(agent, None).unwrap();
            let program = PathBuf::from(command.get_program());
            (program == file, program == link)
        };
        for file in ["codex", "codex.js", "codex-aarch64-apple-darwin"] {
            assert_eq!(started(Agent::Codex, file), (true, false), "{file}");
        }
        // A version manager needs to be called by the name of the link.
        for file in ["volta-shim", "mise"] {
            assert_eq!(started(Agent::Codex, file), (false, true), "{file}");
        }
        assert_eq!(started(Agent::Claude, "2.1.0"), (false, true));
    }

    #[test]
    fn antigravity_lists_each_model_once() {
        let list = "Fetching available models...\n\
                    gemini-helium-high\tGemini Helium (High)\n\
                    gemini-helium-low\tGemini Helium (Low)\n\
                    plain\tPlain\n";
        let models = antigravity_models(list);
        assert_eq!(models.len(), 3);
        assert_eq!(models[1].id.as_deref(), Some("gemini-helium"));
        assert_eq!(models[1].efforts, ["low", "high"]);
        assert_eq!(
            (models[2].name.as_str(), models[2].efforts.len()),
            ("Plain", 0)
        );
    }
}
