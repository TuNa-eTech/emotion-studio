use super::*;

#[cfg(unix)]
use emotion_agent::Tools;
use emotion_library::dna::{Group, Rule, uid};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::time::{Duration, Instant};

fn setup() -> (Chat, Profile) {
    let p = Profile {
        id: uid(),
        name: "Cuisine".into(),
        groups: vec![
            Group {
                id: "g1".into(),
                name: "Voice".into(),
                rules: vec![Rule {
                    id: "r1".into(),
                    instruction: "Keep the pauses".into(),
                    source: "ORIGINAL_SOURCE".into(),
                    ..Rule::default()
                }],
            },
            Group {
                id: "g2".into(),
                name: "OTHER_GROUP".into(),
                ..Group::default()
            },
        ],
        ..Default::default()
    };
    let chat = Chat {
        id: p.id.clone(),
        composer: TextEdit::new("Create a rule"),
        ..Default::default()
    };
    (chat, p)
}

#[test]
fn sends_only_approved_text_and_does_not_forward_a_revoked_source() {
    let (mut chat, p) = setup();
    chat.sources = vec!["OBSERVATION_1".into()];
    chat.goal = Some("Refine style");
    let sources = vec!["OBSERVATION_1".into(), "OBSERVATION_2".into()];
    let prepare = |chat: &Chat| {
        chat.prepare(&p, Some("g1"), &Context::default(), &sources, None)
            .unwrap()
    };
    let approved = prepare(&chat);
    assert!(approved.prompt.contains("OBSERVATION_1"));
    assert!(approved.prompt.contains("Keep the pauses"));
    for excluded in [
        "OTHER_GROUP",
        "ORIGINAL_SOURCE",
        "OBSERVATION_2",
        "project.json",
        "studio ai",
    ] {
        assert!(!approved.prompt.contains(excluded));
    }
    let mut changed = p.clone();
    changed.draft += 1;
    assert!(
        chat.complete(approved.clone(), "Reply", Some(&changed), &sources)
            .is_err()
    );
    assert!(
        chat.complete(approved.clone(), "Reply", Some(&p), &[])
            .is_err()
    );
    assert!(chat.history.is_empty());
    chat.complete(approved, "PRIVATE_DETAIL", Some(&p), &sources)
        .unwrap();
    chat.composer = TextEdit::new("Next");
    let follow = prepare(&chat);
    assert!(chat.goal.is_none());
    assert!(chat.sources.is_empty());
    assert!(!follow.prompt.contains("PRIVATE_DETAIL"));
    chat.complete(follow, "TIP FROM AGENT", Some(&p), &[])
        .unwrap();
    chat.composer = TextEdit::new("Next");
    let previous = prepare(&chat);
    assert!(previous.prompt.contains("TIP FROM AGENT"));
    chat.set_agent(Agent::Codex);
    assert!(previous != prepare(&chat));
    assert!(!prepare(&chat).prompt.contains("TIP FROM AGENT"));
}

#[test]
fn variants_remain_reviewable_after_reopening_only_this_profile() {
    let (mut chat, mut p) = setup();
    let root = tempfile::tempdir().unwrap();
    let store = Store::new(root.path());
    store.publish(&mut p).unwrap();
    let req = chat.prepare(&p, None, &Context::new(), &[], None).unwrap();
    let raw = r#"Two variants.
```dna
{"proposals":[{"name":"JP","language":"ja","variant":true,"changes":[]},{"name":"VN","language":"vi","variant":true,"changes":[]}]}
```"#;
    let first = chat.complete(req, raw, Some(&p), &[]).unwrap().unwrap();
    assert_eq!(first.after.language, "ja");
    chat.composer = TextEdit::new("Unsent");
    chat.save(&store);
    let again = Chat::read(&store, &p.id, Choice::default());
    assert_eq!(again.composer.text, "Unsent");
    assert!(again.job.is_none() && again.approval.is_none());
    assert_eq!(
        again.history[0].recover(&p, 1).unwrap().after.language,
        "vi"
    );
    let other = store.copy(&p, false).unwrap();
    assert!(
        Chat::read(&store, &other.id, Choice::default())
            .history
            .is_empty()
    );
    assert_eq!(store.load(&p.id).unwrap(), p);
}

#[test]
#[cfg(unix)]
fn simulated_cli_runs_in_scratch_and_a_stopped_result_cannot_commit() {
    let (mut chat, p) = setup();
    chat.set_agent(Agent::Codex);
    let bin = tempfile::tempdir().unwrap();
    let exe = bin.path().join("codex");
    std::fs::write(
        &exe,
        r#"#!/bin/sh
        test ! -e project.json || exit 1
        command -v studio >/dev/null && exit 2
        cat >/dev/null
        echo '{"type":"item.completed","item":{"type":"agent_message","text":"Ready"}}'
        echo '{"type":"turn.completed"}'
    "#,
    )
    .unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
    let tools = Tools::at(format!("{}:/bin", bin.path().display()));
    let request = chat.prepare(&p, None, &Context::new(), &[], None).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let run = Writing {
        agent: request.agent,
        rules: changes::RULES,
        prompt: request.prompt.clone(),
        model: None,
    }
    .run(scratch.path(), &tools, || {})
    .unwrap();
    let mut job = Job {
        receipt: None,
        request,
        run,
        _scratch: scratch,
        text: String::new(),
    };
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(10) {
        if let Some(result) = job.poll() {
            result.unwrap();
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(job.progress(), "Ready");
    chat.job = Some(job);
    chat.stop();
    assert!(chat.job.is_none());
    assert!(chat.history.is_empty());
    assert_eq!(chat.composer.text, "Create a rule");
}

#[test]
fn trial_uses_the_same_rule_filter_and_refuses_edits() {
    let (mut chat, mut p) = setup();
    p.groups[0].rules[0].when = vec![emotion_library::dna::Condition {
        key: "dish".into(),
        op: "eq".into(),
        value: "sauce".into(),
    }];
    chat.goal = Some("Try a brief");
    for (dish, count) in [("sauce", 1), ("bread", 0)] {
        let context = Context::from([("dish".to_owned(), dish.to_owned())]);
        let req = chat.prepare(&p, None, &context, &[], None).unwrap();
        let payload: serde_json::Value = serde_json::from_str(&req.prompt).unwrap();
        assert_eq!(
            payload["trial"]["matchedIds"].as_array().unwrap().len(),
            count
        );
        let raw = r#"Unexpected changes.
```dna
{"proposals":[{"changes":[{"op":"remove","id":"r1"}]}]}
```"#;
        assert!(chat.complete(req, raw, Some(&p), &[]).is_err());
        assert!(chat.history.is_empty());
    }
}

#[test]
fn restart_can_detect_when_a_conversation_could_not_be_saved() {
    let (mut chat, mut profile) = setup();
    let root = tempfile::tempdir().unwrap();
    let store = Store::new(root.path());
    assert!(!chat.save(&store));
    store.publish(&mut profile).unwrap();
    assert!(chat.save(&store));
}

#[test]
fn future_chat_dna_remains_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let (_, mut profile) = setup();
    store.publish(&mut profile).unwrap();
    let id = profile.id;
    let data = json!({"id":id,"agent":"future-agent","draft":"","exchanges":[]});
    store.write_chat(&id, &data).unwrap();
    let mut chat = Chat::read(&store, &id, Choice::default());
    assert!(chat.read_failed);
    assert!(chat.save(&store));
    assert_eq!(store.read_chat::<serde_json::Value>(&id).unwrap(), data);
}

#[test]
fn emotion_choice_carries_over_in_dna() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let (_, mut profile) = setup();
    store.publish(&mut profile).unwrap();
    let mut choice = Choice::default();
    choice.agent = Agent::Emotion;
    let chat = Chat::read(&store, &profile.id, choice);
    assert_eq!(chat.choice.agent, Agent::Emotion);
}

pub(crate) fn begin_emotion(s: &mut Studio) -> serde_json::Value {
    let (_, mut p) = setup();
    s.dna_store().save(&mut p).unwrap();
    s.dna.current = Some(p);
    s.dna.proposal = None;
    s.reset_dna_chat();
    assert_eq!(s.dna_chat.choice.agent, Agent::Emotion);
    s.dna_chat.composer = TextEdit::new("Create a rule");
    s.review_dna_message();
    let req = s.dna_chat.approval.as_ref().unwrap();
    let messages =
        json!([{"role":"system","content":changes::RULES},{"role":"user","content":req.prompt}]);
    s.send_dna_message();
    assert!(s.dna_chat.job.is_some());
    messages
}

pub(crate) fn confirming(s: &Studio) -> bool {
    s.dna_chat
        .failed_charge
        .as_ref()
        .is_some_and(|c| c.label() == "Finishing the charge…")
}
pub(crate) fn verify_emotion(s: &mut Studio, mode: &str) -> bool {
    let success = !s.dna_chat.history.is_empty();
    if success {
        assert_eq!(s.dna.proposal.is_some(), mode != "emotion-plain");
        let saved = s.dna_store().read_chat::<File>(&s.dna_chat.id).unwrap();
        assert_eq!(
            saved.exchanges[0].charge.as_ref().unwrap().amount,
            Some(1240)
        );
        #[derive(Deserialize, Serialize)]
        struct Old {
            agent: Agent,
            scope: Option<String>,
            references: Vec<String>,
            question: String,
            raw: String,
            variants: Vec<bool>,
            fresh: bool,
            draft: u64,
            revision: u64,
        }
        let old: Old =
            serde_json::from_value(serde_json::to_value(&saved.exchanges[0]).unwrap()).unwrap();
        let read: Exchange = serde_json::from_value(serde_json::to_value(old).unwrap()).unwrap();
        assert!(read.charge.is_none());
    } else {
        assert!(s.dna.proposal.is_none());
        assert_eq!(s.dna_chat.composer.text, "Create a rule");
        if mode != "emotion-comments" {
            assert_eq!(
                s.dna_chat.failed_charge.as_ref().map(|c| c.label()),
                (mode != "emotion-one").then(|| "1,240 credits".to_owned())
            );
        }
        assert!(!s.dna_chat.message.is_empty());
        s.reset_dna_chat();
        assert_eq!(s.dna_chat.composer.text, "Create a rule");
    }
    success
}

#[cfg(unix)]
pub(crate) fn joined_charge(s: &Studio) -> Option<u64> {
    let chat = &s.dna_chat;
    if chat.history.is_empty() {
        assert!(chat.message.contains("used all 1 Emotion"));
        assert!(chat.failed_charge.is_none());
        None
    } else {
        Some(
            chat.history
                .last()
                .unwrap()
                .charge
                .as_ref()
                .unwrap()
                .amount
                .unwrap(),
        )
    }
}
