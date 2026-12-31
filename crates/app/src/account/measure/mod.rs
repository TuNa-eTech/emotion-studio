//! Explicit runs only. Each pair has its own disposable project and session.
mod fixtures;
use super::{cloud::Session, joined};
use emotion_agent::{About, Agent, Event, Reply, Run, StepKind, Tools, Turn};
use emotion_library::Library;
use emotion_project::{Author, Clip, Content, History, Project, Size};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant, SystemTime},
};

#[derive(Deserialize)]
struct Case {
    id: String,
    category: String,
    project: String,
    words: String,
    check: String,
    selection: Option<String>,
    frame: Option<u32>,
    answer: Option<String>,
    next: Option<String>,
}
fn cases() -> Vec<Case> {
    serde_json::from_str(include_str!("requests.json")).unwrap()
}

#[test]
fn starting_projects_and_solutions() {
    let root = tempfile::tempdir().unwrap();
    let lib = Library::open(root.path()).unwrap();
    let all = cases();
    assert_eq!(all.len(), 40);
    assert_eq!(all.iter().map(|c| &c.id).collect::<HashSet<_>>().len(), 40);
    assert_eq!(all.iter().filter(|c| c.category == "unusual").count(), 10);
    for (i, c) in all.iter().enumerate() {
        assert_eq!(i < 10, c.category == "core");
        let id = fixtures::make(c, &lib);
        let before = lib.load(&id).unwrap();
        assert_eq!(
            fixtures::passes(c, &before, &before, false),
            c.check == "unchanged",
            "{}",
            c.id
        );
        if i < 10 {
            let mut after = before.clone();
            fixtures::solve(c, &mut after);
            lib.save(&id, &after).unwrap();
            let checked = emotion_library::review(&lib.folder(&id), Some(&before)).unwrap();
            assert!(fixtures::passes(c, &before, &checked, true), "{}", c.id);
        }
    }
}

mod meter;
mod report;
mod runner;
mod templates;

#[derive(Default, Serialize, Deserialize)]
struct Row {
    id: String,
    category: String,
    agent: String,
    end: String,
    seconds: f64,
    first: Option<f64>,
    calls: Option<usize>,
    tools: usize,
    prior: Option<usize>,
    tokens: Option<u64>,
    credits: Option<u64>,
    opens: bool,
    review: bool,
    locked: bool,
    undo: Option<bool>,
    passed: bool,
    answer: String,
    frames: [u32; 3],
}

fn var(name: &str) -> Option<String> {
    env::var(format!("EMOTION_MEASURE_{name}")).ok()
}
fn required(name: &str) -> String {
    var(name)
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| panic!("Set EMOTION_MEASURE_{name}"))
}
fn output() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/measure")
}
fn isolated() {
    let home = env::home_dir().unwrap();
    assert!(
        home.is_absolute() && !home.is_symlink() && home.join("isolated-worker-test").is_file()
    );
    for (key, dir) in [
        ("EMOTION_STUDIO_JOINED_TEST", ""),
        ("EMOTION_STUDIO_LIBRARY", "projects"),
        ("RUNE_PREFS_DIR", "prefs"),
    ] {
        let path = PathBuf::from(env::var_os(key).unwrap());
        assert_eq!(path, home.join(dir));
        assert!(!path.is_symlink());
    }
    assert!(super::vault::app_dir().unwrap().starts_with(home));
}

pub(super) fn simulated_api() -> Arc<Session> {
    let origin = env::var("EMOTION_STUDIO_API").unwrap();
    let port = origin
        .strip_prefix("http://localhost:")
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|v| *v > 8787)
        .expect("isolated local API");
    let offset = port - 8787;
    let cms = 5173 + offset;
    let site = 4321 + offset;
    let get = |path: &str| -> Value {
        ureq::get(format!(
            "http://localhost:{cms}/api/apps/emotion-studio/ai/{path}"
        ))
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap()
    };
    let state = get("settings/agent");
    let model = state["published"]["settings"]["value"]["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == "emotion-1")
        .unwrap();
    assert!(
        get("connections")
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["provider"] == "simulated"
                && v["id"].is_string()
                && v["id"] == model["providerAccountId"])
    );
    joined::local_at(&origin, &format!("http://localhost:{site}")).0
}

fn authorized(simulated: bool, paid: Option<&str>, model: Option<&str>) -> bool {
    if simulated {
        model.is_none()
    } else {
        paid == Some("yes")
    }
}
#[test]
fn refuses_real_without_opt_in() {
    assert!(!authorized(false, None, Some("real")));
    assert!(!authorized(true, None, Some("real")));
    assert!(!authorized(false, Some("true"), None));
}

fn run(simulated: bool) {
    let model = var("MODEL");
    assert!(
        authorized(simulated, var("PAID").as_deref(), model.as_deref()),
        "Paid run disabled or model override in smoke test"
    );
    isolated();
    let (names, requests, limit) = if simulated {
        assert!(var("AGENTS").is_none() && var("REQUESTS").is_none());
        (
            "Emotion,Claude,Codex".to_owned(),
            "title,captions".to_owned(),
            6,
        )
    } else {
        (
            required("AGENTS"),
            required("REQUESTS"),
            required("LIMIT").parse::<usize>().unwrap(),
        )
    };
    assert!(limit > 0);
    let agents: Vec<_> = names
        .split(',')
        .map(|n| {
            [Agent::Emotion, Agent::Claude, Agent::Codex]
                .into_iter()
                .find(|a| a.name().eq_ignore_ascii_case(n))
                .expect("Unknown agent")
        })
        .collect();
    assert_eq!(agents.iter().collect::<HashSet<_>>().len(), agents.len());
    let all = cases();
    let chosen: Vec<_> = requests
        .split(',')
        .map(|id| all.iter().find(|c| c.id == id).expect("Unknown request"))
        .collect();
    assert_eq!(
        chosen.iter().map(|c| &c.id).collect::<HashSet<_>>().len(),
        chosen.len()
    );
    let resume = var("RESUME");
    let stamp = resume.clone().unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis()
            .to_string()
    });
    assert!(!stamp.is_empty() && stamp.bytes().all(|c| c.is_ascii_digit()));
    let root = output().join(&stamp);
    let config = json!({"simulated":simulated,"agents":names,"requests":requests,"model":model});
    fs::create_dir_all(output()).unwrap();
    if resume.is_some() {
        assert!(!root.is_symlink());
        assert_eq!(report::read(&root.join("run.json")), config)
    } else {
        fs::create_dir(&root).unwrap();
        report::write(&root.join("run.json"), &config)
    }
    println!("Run {stamp}");
    let mut jobs = vec![];
    // Reserve both messages even if a structured answer costs no extra message.
    // Count interrupted pairs too. A new process must not reset the spending cap.
    let cost = |c: &Case| 1 + usize::from(c.next.is_some() || c.answer.is_some());
    let mut remaining = limit;
    for c in &chosen {
        for agent in &agents {
            if root.join(format!("{}-{}", c.id, agent.name())).exists() {
                remaining = remaining.saturating_sub(cost(c));
            }
        }
    }
    let available = remaining;
    let mut totals = BTreeMap::new();
    let mut rows = vec![];
    for c in chosen {
        let mut order = agents.clone();
        order.sort_by_cached_key(|_| uuid::Uuid::new_v4());
        for agent in order {
            let path = root.join(format!("{}-{}", c.id, agent.name()));
            if path.join("result.json").is_file() {
                rows.push(serde_json::from_value(report::read(&path.join("result.json"))).unwrap());
                continue;
            }
            if path.exists() {
                println!("Unsettled pair {} {}, skipping", c.id, agent.name());
                continue;
            }
            let messages = cost(c);
            if messages <= remaining {
                remaining -= messages;
                *totals.entry(agent.name()).or_insert(0) += messages;
                jobs.push((agent, c, path))
            }
        }
    }
    println!("Up to {} messages {totals:?}", available - remaining);
    if !jobs.is_empty() {
        let api = jobs.iter().any(|j| j.0 == Agent::Emotion).then(|| {
            let session = if simulated {
                simulated_api()
            } else {
                let saved = super::Saved::read(&super::Server::chosen())
                    .expect("Sign in inside the isolated HOME");
                Session::connect(&saved.email).expect("signed in")
            };
            let entry = session
                .agent_models()
                .unwrap()
                .models
                .into_iter()
                .find(|e| e.id == model.as_deref().unwrap_or("emotion-1"))
                .expect("model unavailable");
            (session, entry)
        });
        let helpers = if !simulated && jobs.iter().any(|j| j.0 != Agent::Emotion) {
            let path = PathBuf::from(required("HELPERS"));
            assert!(path.is_absolute() && path.join("studio").is_file());
            path
        } else {
            root.join("no-helpers")
        };
        let setup = runner::Setup {
            api,
            simulated,
            helpers,
        };
        for (agent, c, path) in jobs {
            // Claim before any submission. A crash leaves an uncertain pair for manual inspection.
            fs::create_dir(&path).unwrap();
            let row = runner::pair(&setup, c, agent, &path);
            report::write(&path.join("result.json"), &row);
            rows.push(row);
            report::publish(&root, &rows);
        }
    } else {
        report::publish(&root, &rows)
    }
    if simulated {
        assert_eq!(rows.len(), 6);
        for r in rows {
            assert!(
                r.end == "completed"
                    && r.passed
                    && r.review
                    && r.opens
                    && r.locked
                    && r.undo == Some(true)
                    && r.first.is_some()
                    && r.tools == 1
                    && r.prior == Some(0)
                    && !r.answer.is_empty(),
                "{} {} {}",
                r.id,
                r.agent,
                r.end
            )
        }
    }
}
#[test]
#[ignore = "isolated local simulated Worker and fake programs"]
fn scripted() {
    run(true)
}
#[test]
#[ignore = "uses the selected accounts and costs money"]
fn paid() {
    run(false)
}
