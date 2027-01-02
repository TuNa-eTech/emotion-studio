//! Private IPC per agent turn, beside that turn's copy of studio.
//! There is deliberately no approval, raw HTTP, key or file-read operation.
mod native;
#[cfg(unix)]
mod pipes;
use super::*;
pub use native::Handle;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::{io::Read, sync::Arc, time::Duration};
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

const LIMIT: u64 = 128 * 1024;
const CLOSED: &str = "Studio tools require the active Emotion Studio project and agent session.";
const UNKNOWN: &str =
    "Studio did not confirm the result. Check the project or pending plans before retrying.";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    #[serde(skip)]
    draft: Option<std::sync::Weak<emotion_project::Project>>,
    folder: PathBuf,
    args: Vec<String>,
    body: String,
}
impl Query {
    // Source analysis can decode uncached media for up to one minute. Fonts are downloaded.
    fn decode_budget(&self) -> Duration {
        match self.args.as_slice() {
            [cmd, op, _] if cmd == "template" && op == "measure" => Duration::from_secs(60),
            [cmd, ..] if cmd == "fonts" => crate::fonts::PATIENCE,
            _ => Duration::ZERO,
        }
    }
}
type Reply = mpsc::Sender<Answer<String>>;
pub struct Bridge {
    listener: Option<UnixListener>,
    #[cfg(unix)]
    inbox: Option<pipes::Inbox>,
    folder: PathBuf,
    pending: mpsc::Receiver<(Query, Reply)>,
    sender: mpsc::SyncSender<(Query, Reply)>,
    _dir: Option<Arc<tempfile::TempDir>>,
}
impl Bridge {
    pub fn open(dir: tempfile::TempDir, folder: PathBuf) -> Self {
        // If local IPC is unavailable, keep the turn's other studio commands installed.
        let listener = UnixListener::bind(dir.path().join("ai.sock"))
            .and_then(|listener| {
                listener.set_nonblocking(true)?;
                Ok(listener)
            })
            .map_err(|error| tracing::warn!(%error, "AI agent commands unavailable"))
            .ok();
        #[cfg(unix)]
        let inbox = pipes::Inbox::open(dir.path())
            .map_err(|error| tracing::warn!(%error, "Studio pipe transport unavailable"))
            .ok();
        let (sender, pending) = mpsc::sync_channel(4);
        Self {
            listener,
            #[cfg(unix)]
            inbox,
            folder,
            pending,
            sender,
            _dir: Some(Arc::new(dir)),
        }
    }
    fn receive(&self) -> Option<(Query, Reply)> {
        #[cfg(unix)]
        if let Some(inbox) = &self.inbox {
            inbox.poll(&self.sender);
        }
        if let Some(listener) = &self.listener
            && let Ok((stream, _)) = listener.accept()
        {
            let tx = self.sender.clone();
            std::thread::spawn(move || {
                // macOS can inherit the nonblocking listener flag. A fragmented
                // CLI request must wait for EOF on this worker, never on the UI.
                if stream.set_nonblocking(false).is_err() {
                    return;
                }
                let timeout = Some(Duration::from_secs(5));
                let _ = stream.set_read_timeout(timeout);
                let _ = stream.set_write_timeout(timeout);
                let mut buf = vec![];
                let mut stream = stream;
                if (&mut stream)
                    .take(2 * LIMIT + 1)
                    .read_to_end(&mut buf)
                    .is_err()
                    || buf.len() > 2 * LIMIT as usize
                {
                    return;
                }
                let _ = serde_json::to_writer(stream, &dispatch(&tx, &buf));
            });
        }
        self.pending.try_recv().ok()
    }
}

fn dispatch(tx: &mpsc::SyncSender<(Query, Reply)>, bytes: &[u8]) -> Answer<String> {
    let q: Query = serde_json::from_slice(bytes).map_err(|_| "Invalid Studio request")?;
    if q.body.len() > LIMIT as usize {
        return Err("Plan exceeds 128 KiB".into());
    }
    let (send, rx) = mpsc::channel();
    let timeout = Duration::from_secs(10) + q.decode_budget();
    tx.try_send((q, send))
        .map_err(|_| "Studio session closed or busy")?;
    rx.recv_timeout(timeout).map_err(|_| UNKNOWN)?
}

pub fn command(args: &[&str], folder: &Path) -> Answer<String> {
    if let ["wait", plan] = args {
        // Poll read-only snapshots on the CLI side. Never hold an IPC call open
        // across a provider request or resubmit work on timeout.
        let until = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            let report = command(&["status", plan], folder)?;
            let rows: Vec<Value> =
                serde_json::from_str(&report).map_err(|_| "Invalid plan status")?;
            if !rows
                .iter()
                .any(|r| matches!(r["state"].as_str(), Some("Running" | "Queued")))
                || std::time::Instant::now() >= until
            {
                return Ok(report);
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    let body = match args {
        ["image" | "video", _, "--stdin"]
        | ["propose" | "generate", "--stdin"]
        | ["tools", "run" | "place", "--stdin"]
        | ["template", "save" | "fill", "--stdin"] => {
            let mut data = String::new();
            std::io::stdin()
                .take(LIMIT + 1)
                .read_to_string(&mut data)
                .map_err(|_| "Expected JSON on stdin")?;
            data
        }
        ["image" | "video", _, json]
        | ["propose" | "generate", json]
        | ["tools", "run" | "place", json]
        | ["template", "save" | "fill", json] => json.to_string(),
        _ => String::new(),
    };
    if body.len() > LIMIT as usize {
        return Err("Plan exceeds 128 KiB".into());
    }
    let q = Query {
        draft: None,
        folder: folder.canonicalize().map_err(|_| CLOSED)?,
        args: match args {
            [op @ ("generate" | "propose"), _] => vec![op.to_string()],
            ["tools", op @ ("run" | "place"), _] => vec!["tools".into(), op.to_string()],
            ["template", op @ ("save" | "fill"), _] => vec!["template".into(), op.to_string()],
            [tool @ ("image" | "video"), n, _] => vec![tool.to_string(), n.to_string()],
            _ => args.iter().map(|s| s.to_string()).collect(),
        },
        body,
    };
    let path = std::env::current_exe()
        .map_err(|_| CLOSED)?
        .with_file_name("ai.sock");
    // Switch only before sending any bytes. A lost reply must never replay a
    // proposal or a timeline edit, including when Studio returns an error.
    let mut stream = match UnixStream::connect(&path) {
        Ok(stream) => stream,
        #[cfg(unix)]
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            return pipes::call(path.parent().ok_or(CLOSED)?, &q).map_err(|e| match e.kind() {
                std::io::ErrorKind::PermissionDenied => {
                    "Studio IPC denied by the sandbox. Do not repeat this command."
                }
                std::io::ErrorKind::NotFound => CLOSED,
                _ => UNKNOWN,
            })?;
        }
        Err(_) => return Err(CLOSED.into()),
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15) + q.decode_budget()));
    serde_json::to_writer(&mut stream, &q).map_err(|_| UNKNOWN)?;
    stream
        .shutdown(std::net::Shutdown::Write)
        .map_err(|_| UNKNOWN)?;
    serde_json::from_reader(stream).map_err(|_| UNKNOWN)?
}
impl Studio {
    pub(crate) fn poll_bridge(&mut self) -> bool {
        if !self.chat.is_working() {
            self.ai.bridge = None;
            return false;
        }
        let Some(b) = &self.ai.bridge else {
            return false;
        };
        let Some((q, reply)) = b.receive() else {
            return false;
        };
        // Stop or a lost reply may have retired a queued request before the UI picked it up.
        let draft = match q.draft {
            Some(weak) => match weak.upgrade() {
                Some(doc) if !self.chat.emotion.stopping => Some(doc),
                _ => return true,
            },
            None => None,
        };
        let valid = q.folder == b.folder
            && self
                .projects
                .library()
                .folder(&self.projects.open)
                .canonicalize()
                .ok()
                == Some(q.folder);
        let answer = if valid && self.projects.verify_trust_folder() {
            let args: Vec<_> = q.args.iter().map(String::as_str).collect();
            if let ["template", "measure", id] = args.as_slice() {
                // Only one decoder per CLI turn. Dropping the bridge cancels it.
                let result = match b._dir.as_ref() {
                    Some(dir) if Arc::weak_count(dir) == 0 && !self.chat.emotion.stopping => {
                        self.measure_template_source(id, Arc::downgrade(dir), reply.clone())
                    }
                    Some(_) => Err("Media analysis is busy or stopping.".into()),
                    None => Err(CLOSED.into()),
                };
                if let Err(error) = result {
                    let _ = reply.send(Err(error));
                }
                return true;
            }
            if let ["fonts", rest @ ..] = args.as_slice()
                && rest.first() != Some(&"release")
            {
                if let Err(error) = self.add_fonts(rest, draft.as_ref(), &reply) {
                    let _ = reply.send(Err(error));
                }
                return true;
            }
            match args.as_slice() {
                ["fonts", "release", ids @ ..] => self.release_fonts(ids),
                ["tools", rest @ ..] => self.agent_tools(rest, &q.body, draft.as_deref()),
                ["template", rest @ ..] => self.template_command(rest, &q.body, draft.as_deref()),
                _ => self.ai_command(&args, &q.body),
            }
            .and_then(|v| serde_json::to_string(&v).map_err(|_| "Result too large".into()))
        } else {
            Err(CLOSED.into())
        };
        let _ = reply.send(answer);
        true
    }
    pub(crate) fn ai_command(&mut self, args: &[&str], body: &str) -> Answer<Value> {
        if matches!(args, ["image" | "video" | "observe", _] | ["visual"]) {
            return self.visual_command(args, body);
        }
        self.sync_speech();
        let project = self.ai_project()?;
        let d = self.ai.data().ok_or("AI storage unavailable")?;
        match args {
            ["providers"] => {
                let mut ids: Vec<_> = providers::ALL.iter().map(|p| p.id()).collect();
                if d.config.offers(Task::Speech).any(|(a,_)| a.id == EMOTION) { ids.push(EMOTION); }
                Ok(json!(ids))
            }
            ["list"] | ["models"] | ["list", "--capability", _] => {
                let filter = args.get(2).map(|v| parse_task(v)).transpose()?;
                let mut items = vec![];
                for task in Task::ALL.into_iter().filter(|t| filter.is_none_or(|f| *t == f)) {
                    for (a, o) in d.config.offers(task) {
                        items.push(json!({
                            "provider": a.provider, "connection": a.id, "offer": o
                        }));
                    }
                }
                let report=json!({
                    "available": items, "defaults": d.config.defaults,
                    "project_defaults": d.config.projects.get(&project),
                    "speech_source": d.config.speech_source,
                    "selection": "Honor an explicit provider, voice and model. For narration omit unspecified target and voice. Studio uses compatible project and account defaults, then Emotion credits if available, then an enabled personal key. Submit directly without asking. Never substitute an explicit choice.",
                    "next": "studio ai describe TASK for inputs and submission. studio ai voices CONNECTION for exact voice IDs."
                });
                Ok(report)
            }
            ["usage"] => {
                let mut counts = std::collections::BTreeMap::<&str, usize>::new();
                for j in d.jobs.iter().filter(|j| j.project == project && j.reserved()) {
                    *counts.entry(j.connection()).or_default() += 1;
                }
                Ok(json!({
                    "project_request_limit": d.config.project_limit,
                    "reserved_or_submitted_by_connection": counts
                }))
            }
            ["voices", id] => {
                let a = [Task::Speech,Task::Dialogue].into_iter().flat_map(|t| d.config.offers(t))
                    .find(|(a,_)| a.id == *id).map(|(a,_)| a).ok_or("Unknown or disabled voice account")?;
                let aliases: Vec<_> = d.config.characters.iter()
                    .filter(|(_, b)| b.connection == *id)
                    .map(|(name, _)| format!("@{name}")).collect();
                let selected = (a.id == PRIMARY && a.catalog.voices.contains_key(&self.chat.choice.access.voice))
                    .then_some(&self.chat.choice.access.voice);
                Ok(json!({"voices": a.catalog.voices, "aliases": aliases, "selected_voice":selected}))
            }
            ["describe", name] => {
                let t = parse_task(name)?;
                Ok(json!({
                    "capability": t, "input": t.schema(),
                    "target": "Optional object with provider, connection, model. Omit for defaults.",
                    "placement": "at_ms is absolute or relative to the end of after (earlier zero-based step index)",
                    "fresh": "Set true to require a new generation.",
                    "submit": if t.generates_audio() {
                        "studio ai generate JSON_ARRAY runs immediately and places audio after the turn. Charges may apply."
                    } else {
                        "studio ai propose JSON_ARRAY runs transcription or alignment on selected or pinned recordings directly."
                    }
                }))
            }
            [op @ ("propose" | "generate")] => {
                let steps: Vec<Request> = serde_json::from_str(body).map_err(|e| {
                    format!("Invalid plan at line {}, column {}. Use studio ai describe.", e.line(), e.column())
                })?;
                let generate = *op == "generate" || steps.iter().all(|r| r.capability.generates_audio());
                let id = self.submit_ai(steps, generate)?;
                if generate {
                    Ok(json!({"plan":id, "status":"accepted", "next":format!("studio ai wait {id}"),
                        "placement":"Studio adds completed audio to the timeline when the chat turn ends. Do not insert it again."}))
                } else {
                    Ok(json!({"plan":id, "status":"accepted", "next":format!("studio ai wait {id}")}))
                }
            }
            [op @ ("status" | "results"), id] => {
                let plan = id.parse().map_err(|_| "Invalid plan number")?;
                plan_report(d, &project, plan, *op == "results")
            }
            _ => Err(concat!(
                "studio ai providers | list [--capability TASK] | models | voices CONNECTION | ",
                "describe TASK | generate JSON or --stdin | propose JSON or --stdin | wait PLAN | status PLAN | results PLAN | usage"
            ).into())
        }
    }
}

fn plan_report(d: &Data, project: &str, plan: u64, include_text: bool) -> Answer<Value> {
    let mut rows = vec![];
    for j in d
        .jobs
        .iter()
        .filter(|j| j.project == project && j.plan == plan)
    {
        let mut row = json!({
            "id": j.id, "state": j.state, "reason": j.reason,
            "target": j.request.target, "task": j.request.capability,
            "reused": j.reused
        });
        if let Some(o) = &j.output {
            row["duration_ms"] = json!(o.duration_ms);
            row["usage"] = json!(o.usage);
            if include_text {
                row["text"] = json!(o.text);
                row["captions"] = json!(o.captions);
                row["asset_hash"] = json!(o.checksum);
            }
        }
        rows.push(row);
    }
    if rows.is_empty() {
        return Err("No such plan in this project".into());
    }
    Ok(json!(rows))
}

fn parse_task(name: &str) -> Answer<Task> {
    serde_json::from_value(json!(name))
        .ok()
        .filter(|t| Task::ALL.contains(t))
        .ok_or("Use a versioned task ID from studio ai list".into())
}

#[cfg(test)]
pub(crate) fn check_parity(s: &mut Studio) {
    use crate::local_tools::Op;
    let doc = s.history.project().clone();
    let mut table = Op::ALL
        .iter()
        .map(|op| {
            (
                vec!["tools", "run"],
                json!({"steps":[{"id":op.id()}],"text":"Hello","frame":45,"clips":["title"]})
                    .to_string(),
            )
        })
        .collect::<Vec<_>>();
    for args in [
        vec!["providers"],
        vec!["list"],
        vec!["models"],
        vec!["list", "--capability", "audio.transcribe.v1"],
        vec!["voices", "missing"],
        vec!["describe", "audio.transcribe.v1"],
        vec!["usage"],
        vec!["generate"],
        vec!["propose"],
        vec!["status", "7"],
        vec!["results", "7"],
        vec!["visual"],
        vec!["observe", "missing"],
        vec!["image", "1"],
        vec!["video", "1"],
        vec!["tools", "place"],
    ] {
        table.push((args, "{}".into()));
    }
    for (args, body) in table {
        let mut ask = |native: bool| -> Answer<Value> {
            let b = s.ai.bridge.as_ref().unwrap();
            let q = Query {
                folder: b.folder.clone(),
                args: args.iter().map(|s| s.to_string()).collect(),
                body: body.clone(),
                draft: native.then(|| std::sync::Arc::downgrade(&doc)),
            };
            let q = if native {
                q
            } else {
                serde_json::from_slice(&serde_json::to_vec(&q).unwrap()).unwrap()
            };
            let (tx, rx) = mpsc::channel();
            b.sender.try_send((q, tx)).ok().unwrap();
            assert!(s.poll_bridge());
            let mut reply: Value = serde_json::from_str(&rx.recv().unwrap()?).unwrap();
            if let Some(map) = reply.as_object_mut() {
                map.remove("setup");
            }
            Ok(reply)
        };
        let cli = ask(false);
        let native = ask(true);
        assert_eq!(cli, native, "{args:?} {body}");
        if let Ok(plan) = native
            && plan.get("edit").is_some()
        {
            let mut copy = (*doc).clone();
            let applied = crate::agent_tools::apply_draft(&mut copy, &plan);
            let temp = tempfile::tempdir().unwrap();
            let lib = emotion_library::Library::open(temp.path()).unwrap();
            let id = lib.create(&doc).unwrap();
            let written = crate::agent_tools::apply(
                &lib.folder(&id),
                &serde_json::from_value(plan["edit"].clone()).unwrap(),
                plan["before"].as_str().unwrap(),
            );
            assert_eq!(applied.err(), written.err(), "{body}");
            assert!(lib.load(&id).unwrap() == copy, "{body}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Offline;

    impl Adapter for Offline {
        fn id(&self) -> &'static str {
            "offline"
        }
        fn title(&self) -> &'static str {
            "Test adapter"
        }
        fn discover(&self, _: &str) -> Answer<Catalog> {
            Ok(Catalog {
                offers: vec![Offer::new(Task::Transcribe, "test-model", false, 0)],
                ..Default::default()
            })
        }
        fn generate(&self, _: &str, _: &Request, audio: Option<Audio>) -> Answer<Output> {
            assert_eq!(audio.unwrap().bytes, b"audio");
            Ok(Output {
                text: "One speaker".into(),
                ..Default::default()
            })
        }
    }

    #[test]
    fn third_adapter_uses_the_same_queue_and_limits_reports_to_current_project() {
        let dir = tempfile::tempdir().unwrap();
        let mut queue = Queue::open(dir.path().join("ai")).unwrap();
        let adapter: &dyn Adapter = &Offline;
        let plan = queue
            .change(|d| {
                d.config.accounts.push(Account {
                    id: "one".into(),
                    provider: adapter.id().into(),
                    label: adapter.title().into(),
                    revision: "local-revision".into(),
                    enabled: true,
                    request_limit: 1,
                    disabled: Default::default(),
                    catalog: adapter.discover("")?,
                });
                let step: Request = serde_json::from_value(json!({
                    "capability":"audio.transcribe.v1", "input":{"asset":"example"}
                }))
                .unwrap();
                adapter.validate(&step)?;
                d.propose("p", vec![(step, "sample.wav".into())])
            })
            .unwrap();
        assert!(queue.claim("p").unwrap().is_none());
        queue.change(|d| d.approve("p", plan, None)).unwrap();
        let job = queue.claim("p").unwrap().unwrap();
        let audio = Audio {
            mime: "audio/wav",
            bytes: b"audio".to_vec(),
        };
        let out = adapter.generate("", &job.request, Some(audio)).unwrap();
        queue
            .change(|d| {
                d.complete(
                    plan,
                    Ok(ResultInfo {
                        text: out.text,
                        ..Default::default()
                    }),
                )
            })
            .unwrap();
        assert!(plan_report(queue.data(), "other", plan, true).is_err());
        let status = plan_report(queue.data(), "p", plan, false).unwrap();
        assert_eq!(status[0]["state"], "Ready");
        assert!(status[0].get("text").is_none());
        let report = plan_report(queue.data(), "p", plan, true).unwrap();
        assert_eq!(report[0]["text"], "One speaker");
        assert!(!report.to_string().contains("local-revision"));
    }

    // Exercise the actual CLI transport selection without an account or model.
    // Run with cargo test -p emotion-studio codex_workspace_ipc -- --ignored
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires the Codex CLI and its macOS sandbox"]
    fn codex_workspace_ipc() {
        use crate::tools;
        use std::{process::Command, thread, time::Instant};

        // Run this test again as the turn's private copy of studio.
        let exe = std::env::current_exe().unwrap();
        if exe.file_name().unwrap() == tools::NAME {
            assert_eq!(
                UnixStream::connect(exe.with_file_name("ai.sock"))
                    .unwrap_err()
                    .kind(),
                std::io::ErrorKind::PermissionDenied
            );
            assert_eq!(
                command(&["tools", "list"], Path::new(".")).unwrap(),
                "tools"
            );
            assert_eq!(command(&["list"], Path::new(".")).unwrap(), "audio");
            return;
        }

        let project = tempfile::tempdir().unwrap();
        let bin = tools::install().unwrap();
        let studio = bin.path().join(tools::NAME);
        let bridge = Bridge::open(bin, project.path().canonicalize().unwrap());
        let mut child = Command::new("codex")
            .current_dir(&bridge.folder)
            .env("CODEX_HOME", project.path())
            .args(["sandbox", "-c", "sandbox_mode=\"workspace-write\"", "--"])
            .arg(studio)
            .args(["--ignored", "--exact", thread::current().name().unwrap()])
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut expected = [("tools", vec!["tools", "list"]), ("audio", vec!["list"])].into_iter();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                assert!(expected.next().is_none());
                break;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("sandbox client timed out");
            }
            if let Some((q, tx)) = bridge.receive() {
                let (result, args) = expected.next().expect("unexpected duplicate");
                assert_eq!(q.folder, bridge.folder);
                assert_eq!(q.args, args);
                tx.send(Ok(result.into())).unwrap();
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn turn_socket_transmits_only_typed_requests_and_closes_with_turn() {
        let dir = crate::tools::command_dir().unwrap();
        let path = dir.path().join("ai.sock");
        let folder = dir.path().to_owned();
        let b = Bridge::open(dir, folder.clone());
        let mut client = UnixStream::connect(&path).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        use std::io::Write;
        let query = serde_json::to_vec(&Query {
            draft: None,
            folder,
            args: vec!["list".into()],
            body: String::new(),
        })
        .unwrap();
        client.write_all(&query[..1]).unwrap();
        assert!(b.receive().is_none());
        std::thread::sleep(Duration::from_millis(30));
        client.write_all(&query[1..]).unwrap();
        client.shutdown(std::net::Shutdown::Write).unwrap();
        let mut got = false;
        for _ in 0..100 {
            if let Some((q, tx)) = b.receive() {
                assert_eq!(q.folder, b.folder);
                assert_eq!(q.args, ["list"]);
                tx.send(Ok("available".into())).unwrap();
                got = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5))
        }
        assert!(got);
        let response: Answer<String> = serde_json::from_reader(client).unwrap();
        assert_eq!(response.unwrap(), "available");
        drop(b);
        assert!(!path.exists());
        assert!(parse_task("shell").is_err());
        assert!(parse_task("audio.analyze.v1").is_err());
        assert!(parse_task("image.generate.v1").is_err());
    }
}
