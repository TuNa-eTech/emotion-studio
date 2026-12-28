//! Disposable offset-900 Worker only. All credits and settings here are simulated.
use super::*;
use crate::{
    brand_chat::tests as brand,
    chat::{Item, Note},
    dna_chat::tests as dna,
    studio::Studio,
};
use emotion_agent::Agent;
use emotion_harness::wire::{Feature, Open, Outcome};
use std::{
    env,
    process::Command,
    thread,
    time::{Duration, Instant},
};

const CMS: &str = "http://localhost:6073/api/apps/emotion-studio";
fn session() -> Arc<Session> {
    assert_eq!(
        env::var("EMOTION_STUDIO_API").unwrap(),
        "http://localhost:9687"
    );
    // Studio chooses the default model. Require the verified alias to be the only option.
    let state = get("ai/settings/agent");
    assert_eq!(
        state["published"]["settings"]["value"]["models"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    super::super::measure::simulated_api()
}
fn get(path: &str) -> Value {
    ureq::get(format!("{CMS}/{path}"))
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap()
}
fn publish(scope: &str, value: Value) {
    let path = format!("ai/settings/{scope}");
    let revision = get(&path)["revision"].clone();
    let reason = "Isolated simulated acceptance";
    let saved: Value = ureq::put(format!("{CMS}/{path}"))
        .send_json(
            json!({"revision":revision,"reason":reason,"settings":{"scope":scope,"value":value}}),
        )
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();
    ureq::post(format!("{CMS}/{path}/publish"))
        .send_json(
            json!({"revision":saved["revision"],"version":saved["draft"]["id"],"reason":reason}),
        )
        .unwrap();
}
fn turns() -> Vec<Value> {
    let user = env::var("EMOTION_STUDIO_TEST_USER").unwrap();
    let mut result = Vec::new();
    for page in 1.. {
        let rows = get(&format!(
            "studio/agent/turns?person={user}%40localhost.test&page={page}"
        ));
        for row in rows["items"].as_array().unwrap() {
            assert_eq!(row["email"], format!("{user}@localhost.test"));
            result.push(row.clone());
        }
        if rows["more"] == false {
            break;
        }
    }
    result
}
fn wallet(api: &Session) -> Access {
    api.get("ai/access").unwrap()
}
fn audit(api: &Session) {
    let models: Value = api.get("agent/models").unwrap();
    for model in models["models"].as_array().unwrap() {
        let public: emotion_harness::wire::Entry = serde_json::from_value(model.clone()).unwrap();
        let allowed = serde_json::to_value(public).unwrap();
        assert!(
            model
                .as_object()
                .unwrap()
                .keys()
                .all(|key| allowed.get(key).is_some())
        );
    }
    let w = wallet(api);
    let entries: Vec<Entry> = api.get("credits/entries?limit=100").unwrap();
    assert!(entries.len() < 100);
    let ledger = entries.iter().map(|e| e.amount).sum::<i64>();
    let rows = turns();
    let held = rows
        .iter()
        .filter(|r| r["state"] != "settled")
        .map(|r| r["heldCredits"].as_u64().unwrap())
        .sum::<u64>();
    println!(
        "{} turns, {} entries, ledger {ledger} available {} held {held}",
        rows.len(),
        entries.len(),
        w.available_credits
    );
    assert_eq!(held, w.held_credits);
    assert_eq!(held, 0);
    assert_eq!(ledger, w.available_credits as i64);
}
struct Start {
    balance: u64,
    rows: Vec<Value>,
}
impl Start {
    fn new(api: &Session) -> Self {
        let w = wallet(api);
        assert_eq!(w.held_credits, 0);
        Self {
            balance: w.available_credits,
            rows: turns(),
        }
    }
    fn added(&self) -> Value {
        let mut rows = turns();
        rows.retain(|r| !self.rows.iter().any(|t| t["id"] == r["id"]));
        assert_eq!(rows.len(), 1);
        rows.remove(0)
    }
    fn check(self, api: &Session, case: &str, charge: u64, calls: usize) -> Value {
        let row = self.added();
        let w = wallet(api);
        println!(
            "{case} {} - {charge} = {}, held {}, calls {}, feature {}, outcome {}",
            self.balance,
            w.available_credits,
            w.held_credits,
            row["calls"].as_array().unwrap().len(),
            row["feature"],
            row["outcome"]
        );
        assert_eq!(row["state"], "settled");
        assert_eq!(row["chargedCredits"], charge);
        assert_eq!(row["calls"].as_array().unwrap().len(), calls);
        assert_eq!(self.balance - charge, w.available_credits);
        assert_eq!(w.held_credits, 0);
        row
    }
}
fn until(s: &mut Studio, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(s) {
        assert!(
            start.elapsed() < Duration::from_secs(75),
            "timed out polling the app"
        );
        s.poll_scenes();
        s.poll_bridge();
        s.poll_chat();
        s.poll_dna_chat();
        s.poll_brand_chat();
        thread::sleep(Duration::from_millis(10));
    }
}
fn app(api: &Arc<Session>) -> Studio {
    let mut s = Studio::new();
    let email = format!(
        "{}@localhost.test",
        env::var("EMOTION_STUDIO_TEST_USER").unwrap()
    );
    s.account.state = State::In {
        email: email.clone(),
    };
    s.account.wallet.access = Some(wallet(api));
    s.account.wallet.email = Some(email);
    s.account.wallet.session = Some(api.clone());
    s.choose_agent(Agent::Emotion);
    s.refresh_emotion();
    s.poll_chat();
    until(&mut s, |s| s.emotion_entry().is_some());
    s
}
fn send(s: &mut Studio, steps: Value) {
    s.new_chat();
    s.chat.composer = rune::TextEdit::new(format!("Test\nsimulate:{steps}\nEnd"));
    s.send();
    s.allow_agent_turn();
    assert!(s.chat.is_working());
}
fn done(s: &mut Studio) {
    until(s, |s| {
        !s.chat.is_working()
            && s.dna_chat.job.is_none()
            && !s.brand.chat.busy()
            && s.chat.emotion.pending.is_empty()
            && !s.chat.emotion.recovery_pending()
    });
    s.projects.saver.flush();
}
fn project_charge(s: &mut Studio) -> u64 {
    until(s, |s| {
        s.chat
            .chats
            .now()
            .outcomes
            .first()
            .and_then(|o| o.charge.as_ref()?.amount)
            .is_some()
    });
    done(s);
    s.chat.chats.now().outcomes[0]
        .charge
        .as_ref()
        .unwrap()
        .amount
        .unwrap()
}
fn journals(path: &std::path::Path) -> usize {
    std::fs::read_dir(path)
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            if p.is_dir() {
                journals(&p)
            } else {
                usize::from(p.extension().is_some_and(|v| v == "turn"))
            }
        })
        .sum()
}
fn records() -> usize {
    journals(&PathBuf::from(
        env::var_os("EMOTION_STUDIO_LIBRARY").unwrap(),
    ))
}

#[test]
#[ignore = "isolated offset-900 simulated Worker"]
fn project() {
    let api = session();
    let mut s = app(&api);
    let before = s.history.project().clone();
    let start = Start::new(&api);
    let edit = json!({"edits":[{"op":"project","fields":{"title":"Summer lights"}}]});
    send(
        &mut s,
        json!([{"toolCalls":[{"function":{"name":"edit_project","arguments":edit.to_string()}}]},{"text":"Done"}]),
    );
    let charge = project_charge(&mut s);
    assert_eq!(s.history.project().title, "Summer lights");
    s.undo();
    assert!(s.history.project() == &before);
    assert_eq!(start.check(&api, "project", charge, 2)["feature"], "chat");
    audit(&api);
}

#[test]
#[ignore = "isolated offset-900 simulated Worker"]
fn writing() {
    let api = session();
    let mut s = app(&api);
    let start = Start::new(&api);
    dna::begin_emotion(&mut s);
    done(&mut s);
    assert_eq!(
        start.check(&api, "DNA", dna::joined_charge(&s).unwrap(), 1)["feature"],
        "dna"
    );
    assert_eq!(records(), 0);
    let start = Start::new(&api);
    brand::begin_emotion(&mut s);
    done(&mut s);
    assert_eq!(
        start.check(&api, "Brand", brand::joined_charge(&s).unwrap(), 1)["feature"],
        "brand"
    );
    assert_eq!(records(), 0);
    audit(&api);
}
#[test]
#[ignore = "isolated offset-900 simulated Worker"]
fn duplicate() {
    let api = session();
    let start = Start::new(&api);
    let open = Open {
        request_key: emotion_harness::key(),
        model: "emotion-1".into(),
        effort: None,
        feature: Feature::Chat,
    };
    let a = api.open_turn(&open).unwrap();
    let b = api.open_turn(&open).unwrap();
    assert_eq!(a.id, b.id);
    let w = wallet(&api);
    println!("duplicate hold {}", w.held_credits);
    assert!(w.held_credits > 0);
    assert_eq!(a.held_credits, w.held_credits);
    assert_eq!(start.added()["heldCredits"], w.held_credits);
    api.finish_turn(&a.id, Outcome::Stopped).unwrap();
    start.check(&api, "duplicate", 0, 0);
    audit(&api);
}

#[test]
#[ignore = "isolated offset-900 simulated Worker"]
fn stop() {
    let api = session();
    let mut s = app(&api);
    let start = Start::new(&api);
    send(&mut s, json!([{"text":"Working","delayMs":4000}]));
    until(&mut s, |s| {
        s.chat
            .chats
            .now()
            .items
            .iter()
            .any(|i| matches!(i,Item::Agent(_,t) if t.contains("Working")))
    });
    s.stop_agent();
    let charge = project_charge(&mut s);
    assert_eq!(start.check(&api, "stop", charge, 1)["outcome"], "stopped");
    audit(&api);
}
#[test]
#[ignore = "isolated offset-900 simulated Worker"]
fn crash() {
    let api = session();
    if env::var_os("EMOTION_CRASH_CHILD").is_some() {
        let mut s = app(&api);
        send(&mut s, json!([{"text":"Working","delayMs":2000}]));
        done(&mut s);
        panic!("crash boundary missed")
    }
    let start = Start::new(&api);
    let status = Command::new(env::current_exe().unwrap())
        .args(["--exact", "account::joined::acceptance::crash", "--ignored"])
        .env("EMOTION_CRASH_CHILD", "1")
        .env("EMOTION_TEST_CUT", "stream")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(73));
    assert_eq!(records(), 1);
    let mut s = app(&api);
    let charge = project_charge(&mut s);
    assert_eq!(start.check(&api, "crash", charge, 1)["outcome"], "stopped");
    until(&mut s, |_| records() == 0);
    audit(&api);
}
#[test]
#[ignore = "isolated offset-900 simulated Worker"]
fn pause() {
    let api = session();
    let mut s = app(&api);
    let start = Start::new(&api);
    let settings = get("ai/settings/agent")["published"]["settings"]["value"].clone();
    let mut paused = settings.clone();
    paused["enabled"] = json!(false);
    send(
        &mut s,
        json!([{"text":"Working","delayMs":4000,"toolCalls":[{"function":{"name":"read_project","arguments":"{}"}}]}]),
    );
    until(&mut s, |s| {
        s.chat
            .chats
            .now()
            .items
            .iter()
            .any(|i| matches!(i,Item::Agent(_,t) if t.contains("Working")))
    });
    publish("agent", paused);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| project_charge(&mut s)));
    publish("agent", settings);
    let charge = result.unwrap();
    assert_eq!(start.check(&api, "pause", charge, 1)["outcome"], "failed");
    assert!(
        s.chat.chats.now().items.iter().any(
            |i| matches!(i,Item::Note(Note::Failed(t)|Note::Refused(t)) if t.contains("paused"))
        )
    );
    audit(&api);
}
#[test]
#[ignore = "fresh offset-900 simulated Worker, separate disposable Trial user"]
fn trial() {
    assert_eq!(env::var("EMOTION_STUDIO_TEST_USER").unwrap(), "trialaccept");
    let api = session();
    publish(
        "trial",
        json!({"enabled":true,"credits":30000,"limits":{"chat":1,"image":1,"audio":1,"video":1}}),
    );
    ureq::post(format!("{CMS}/licenses"))
        .send_json(json!({"email":"trialaccept@localhost.test","plan":"trial","expiresAt":null}))
        .unwrap();
    let mut s = app(&api);
    let q = api.agent_models().unwrap().quota.unwrap();
    assert_eq!((q.used, q.held, q.limit), (0, 0, 1));
    let start = Start::new(&api);
    dna::begin_emotion(&mut s);
    brand::begin_emotion(&mut s);
    done(&mut s);
    let receipts = [dna::joined_charge(&s), brand::joined_charge(&s)];
    assert_eq!(receipts.iter().flatten().count(), 1);
    start.check(
        &api,
        "Trial",
        receipts.into_iter().flatten().next().unwrap(),
        1,
    );
    let q = api.agent_models().unwrap().quota.unwrap();
    assert_eq!((q.used, q.held, q.limit), (1, 0, 1));
    audit(&api);
}
#[test]
#[ignore = "isolated offset-900 simulated Worker"]
fn ledger() {
    audit(&session())
}
