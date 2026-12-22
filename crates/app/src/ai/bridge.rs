//! One private socket per agent turn, beside that turn's copy of studio.
//! There is deliberately no approval, raw HTTP, key or file-read operation.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::Read,
    os::unix::net::{UnixListener, UnixStream},
    time::Duration,
};

const LIMIT: u64 = 128 * 1024;
const CLOSED: &str = "AI commands require the active Emotion Studio project and agent session.";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    folder: PathBuf,
    args: Vec<String>,
    body: String,
}
type Reply = mpsc::Sender<Answer<String>>;
pub struct Bridge {
    listener: Option<UnixListener>,
    folder: PathBuf,
    pending: mpsc::Receiver<(Query, Reply)>,
    sender: mpsc::SyncSender<(Query, Reply)>,
    _dir: tempfile::TempDir,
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
        let (sender, pending) = mpsc::sync_channel(4);
        Self {
            listener,
            folder,
            pending,
            sender,
            _dir: dir,
        }
    }
    fn receive(&self) -> Option<(Query, Reply)> {
        if let Ok((stream, _)) = self.listener.as_ref()?.accept() {
            let tx = self.sender.clone();
            std::thread::spawn(move || {
                let timeout = Some(Duration::from_secs(5));
                let _ = stream.set_read_timeout(timeout);
                let _ = stream.set_write_timeout(timeout);
                let (send, rx) = mpsc::channel();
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
                if let Ok(q) = serde_json::from_slice::<Query>(&buf)
                    && tx.try_send((q, send)).is_ok()
                    && let Ok(r) = rx.recv_timeout(Duration::from_secs(10))
                {
                    let _ = serde_json::to_writer(stream, &r);
                }
            });
        }
        self.pending.try_recv().ok()
    }
}
pub fn command(args: &[&str], folder: &Path) -> Answer<String> {
    let body = match args {
        ["propose", "--stdin"] => {
            let mut data = String::new();
            std::io::stdin()
                .take(LIMIT + 1)
                .read_to_string(&mut data)
                .map_err(|_| "Expected JSON on stdin")?;
            data
        }
        ["propose", json] => json.to_string(),
        _ => String::new(),
    };
    if body.len() > LIMIT as usize {
        return Err("Plan exceeds 128 KiB".into());
    }
    let q = Query {
        folder: folder.canonicalize().map_err(|_| CLOSED)?,
        args: if args.first() == Some(&"propose") {
            vec!["propose".into()]
        } else {
            args.iter().map(|s| s.to_string()).collect()
        },
        body,
    };
    let path = std::env::current_exe()
        .map_err(|_| CLOSED)?
        .with_file_name("ai.sock");
    let mut stream = UnixStream::connect(path).map_err(|_| CLOSED)?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    serde_json::to_writer(&mut stream, &q).map_err(|_| CLOSED)?;
    stream
        .shutdown(std::net::Shutdown::Write)
        .map_err(|_| CLOSED)?;
    serde_json::from_reader(stream).map_err(|_| CLOSED)?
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
        let valid = q.folder == b.folder
            && self
                .projects
                .library()
                .folder(&self.projects.open)
                .canonicalize()
                .ok()
                == Some(q.folder);
        let answer = if valid {
            self.ai_command(
                &q.args.iter().map(String::as_str).collect::<Vec<_>>(),
                &q.body,
            )
            .and_then(|v| serde_json::to_string(&v).map_err(|_| "Result too large".into()))
        } else {
            Err(CLOSED.into())
        };
        let _ = reply.send(answer);
        true
    }
    fn ai_command(&mut self, args: &[&str], body: &str) -> Answer<Value> {
        let project = self.ai_project()?;
        let d = self.ai.data().ok_or("AI storage unavailable")?;
        match args {
            ["providers"] => {
                let ids: Vec<_> = providers::ALL.iter().map(|p| p.id()).collect();
                Ok(json!(ids))
            }
            ["list"] | ["models"] | ["list", "--capability", _] => {
                let filter = args.get(2).map(|v| parse_task(v)).transpose()?;
                let mut items = vec![];
                for a in d.config.accounts.iter().filter(|a| a.enabled) {
                    for o in &a.catalog.offers {
                        if filter.is_none_or(|t| t == o.task) && !a.disabled.contains(&o.task) {
                            items.push(json!({
                                "provider": a.provider, "connection": a.id, "offer": o
                            }));
                        }
                    }
                }
                Ok(json!({
                    "available": items, "defaults": d.config.defaults,
                    "project_defaults": d.config.projects.get(&project)
                }))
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
                let a = d.config.account(id).filter(|a| a.enabled).ok_or("Unknown account")?;
                let aliases: Vec<_> = d.config.characters.iter()
                    .filter(|(_, b)| b.connection == *id)
                    .map(|(name, _)| format!("@{name}")).collect();
                Ok(json!({"voices": a.catalog.voices, "aliases": aliases}))
            }
            ["describe", name] => {
                let t = parse_task(name)?;
                Ok(json!({
                    "capability": t, "input": t.schema(),
                    "target": "Optional object with provider, connection, model. Omit for defaults.",
                    "placement": "at_ms is absolute or relative to the end of after (earlier zero-based step index)",
                    "fresh": "Set true to require a new generation.",
                    "review": "Propose a JSON array of steps. Only the person can approve in Studio."
                }))
            }
            ["propose"] => {
                let steps: Vec<Request> = serde_json::from_str(body).map_err(|e| {
                    format!("Invalid plan at line {}, column {}. Use studio ai describe.", e.line(), e.column())
                })?;
                let id = self.propose_ai(steps)?;
                Ok(json!({"plan": id, "status": "Review in Studio. No requests sent."}))
            }
            [op @ ("status" | "results"), id] => {
                let plan = id.parse().map_err(|_| "Invalid plan number")?;
                plan_report(d, &project, plan, *op == "results")
            }
            _ => Err(concat!(
                "studio ai providers | list [--capability TASK] | models | voices CONNECTION | ",
                "describe TASK | propose JSON | propose --stdin | status PLAN | results PLAN | usage"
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
        .map_err(|_| "Use a versioned task ID from studio ai list".into())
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
                offers: vec![Offer::new(Task::Analyze, "test-model", false, 0)],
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
        let plan = queue.change(|d| {
            d.config.accounts.push(Account {
                id:"one".into(), provider: adapter.id().into(), label: adapter.title().into(),
                revision:"local-revision".into(), enabled:true, request_limit:1,
                disabled:Default::default(), catalog:adapter.discover("")?
            });
            let step:Request=serde_json::from_value(json!({
                "capability":"audio.analyze.v1", "input":{"asset":"example","text":"How many speakers?"}
            })).unwrap();
            adapter.validate(&step)?;
            d.propose("p",vec![(step,"sample.wav".into())])
        }).unwrap();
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

    #[test]
    fn turn_socket_transmits_only_typed_requests_and_closes_with_turn() {
        let dir = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
        let path = dir.path().join("ai.sock");
        let folder = dir.path().to_owned();
        let b = Bridge::open(dir, folder.clone());
        let mut client = UnixStream::connect(&path).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        serde_json::to_writer(
            &mut client,
            &Query {
                folder,
                args: vec!["list".into()],
                body: String::new(),
            },
        )
        .unwrap();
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
    }
}
