use super::*;
use emotion_library::brand::{Item, Store, uid};

fn fixture() -> (Chat, Kit) {
    let k = Kit {
        id: uid(),
        name: "Coffee".into(),
        items: vec![
            Item {
                id: "a".into(),
                name: "Captions".into(),
                source: "private-media.mov".into(),
                group: "Social".into(),
                color: "#ffffff".into(),
                ..Default::default()
            },
            Item {
                id: "b".into(),
                name: "Other".into(),
                note: "Other language".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let chat = Chat {
        id: k.id.clone(),
        composer: TextEdit::new("Change the color"),
        ..Default::default()
    };
    (chat, k)
}

#[test]
fn partial_changes_preserve_previous_items_and_moves() {
    let (_, k) = fixture();
    let raw = r##"Updated.
```brand
{"changes":[{"id":"a","group":"Other group","color":"#123456"},{"id":"b","remove":true},{"name":"Logo note","note":"Only on dark backgrounds."}]}
```"##;
    let Some(Plan::Items(mut deltas)) = changes::parse(raw, &k, false, &[], false).unwrap() else {
        panic!()
    };
    let all = changes::merge(&k, &deltas).unwrap();
    assert_eq!(all.items.len(), 2);
    assert_eq!(all.items[0].group, "Other group");
    deltas[0].selected = false;
    deltas[1].selected = false;
    let selected = changes::merge(&k, &deltas).unwrap();
    assert_eq!(selected.items.len(), 3);
    assert_eq!(selected.items[..2], k.items);
    assert_eq!(selected.items[2].name, "Logo note");
    assert!(changes::parse(raw, &k, false, &["a".into()], false).is_err());
    assert!(changes::parse(raw, &k, true, &[], false).is_err());
}

#[test]
fn no_invented_files_ids_or_duplicate_mutations() {
    let (_, k) = fixture();
    for bad in [
        r#"{"id":"a","logo":"/tmp/logo.png"}"#,
        r#"{"id":"b","name":"X"},{"id":"b","remove":true}"#,
        r#"{"id":"missing","name":"X"}"#,
        r#"{"name":"Title","size":12}"#,
        r#"{"name":"Title","run":"echo"}"#,
        r#"{"name":"Title","when":"unknown"}"#,
    ] {
        let raw = format!("```brand\n{{\"changes\":[{bad}]}}\n```");
        assert!(
            changes::parse(&raw, &k, false, &[], false).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn editor_proposal_cannot_expand_the_target_or_turn_off_audit() {
    let (mut chat, k) = fixture();
    chat.editor = true;
    let target = Target {
        id: "Private project".into(),
        project: Arc::new(Project::new("Private title")),
        selection: vec!["Private clip".into()],
        at: 45,
        range: Some(40..80),
        scope: Scope::Selection,
        excluded: BTreeSet::from(["b".into()]),
        check: true,
    };
    let req = chat.prepare(&k, Some(target), String::new(), None).unwrap();
    assert!(!req.prompt.contains("Private"));
    assert!(!req.prompt.contains("Other language"));
    let reply = r#"```brand
{"editor":{"ids":["a"],"color":true,"size":false,"position":false,"logo":false,"check":false}}
```"#;
    assert!(changes::parse(reply, &k, false, &[], false).is_err());
    assert!(changes::parse(reply, &k, true, &["b".into()], false).is_err());
    chat.complete(req, reply).unwrap();
    let Some((r, Plan::Editor(e))) = chat.proposal else {
        panic!()
    };
    assert!(e.check && e.color && !e.position);
    assert_eq!(r.target.unwrap().at, 45);
}

#[test]
fn scoped_history_does_not_leak_into_a_later_turn() {
    let (mut chat, k) = fixture();
    chat.refs = vec!["a".into()];
    let first = chat.prepare(&k, None, String::new(), None).unwrap();
    assert!(!first.prompt.contains("Other language"));
    assert!(!first.prompt.contains("private-media.mov"));
    chat.complete(first, "Scoped text").unwrap();
    chat.composer = TextEdit::new("Next");
    let second = chat.prepare(&k, None, String::new(), None).unwrap();
    assert!(!second.prompt.contains("Scoped text"));
    chat.complete(second, "Explain colors").unwrap();
    chat.composer = TextEdit::new("Another");
    assert!(
        chat.prepare(&k, None, String::new(), None)
            .unwrap()
            .prompt
            .contains("Explain colors")
    );
    chat.choice.agent = Agent::Antigravity;
    assert!(chat.prepare(&k, None, String::new(), None).is_err());
}

#[test]
#[cfg(unix)]
fn fake_codex_proposes_without_writing_and_stop_cannot_replay() {
    use std::{
        os::unix::fs::PermissionsExt,
        time::{Duration, Instant},
    };
    let (mut chat, mut k) = fixture();
    chat.choice.agent = Agent::Codex;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    store.save(&mut k).unwrap();
    let exe = dir.path().join("codex");
    std::fs::write(&exe,r##"#!/bin/sh
test ! -e project.json || exit 1
command -v studio >/dev/null && exit 2
cat >/dev/null
echo '{"type":"item.completed","item":{"type":"agent_message","text":"Try this. ```brand {\"changes\":[{\"id\":\"a\",\"color\":\"#112233\"}]} ```"}}'
echo '{"type":"turn.completed"}'
"##).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
    let tools = emotion_agent::Tools::at(format!("{}:/bin", dir.path().display()));
    let start = |chat: &Chat| {
        let request = chat.prepare(&k, None, String::new(), None).unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let run = Writing {
            agent: Agent::Codex,
            rules: changes::RULES,
            prompt: request.prompt.clone(),
            model: None,
        }
        .run(scratch.path(), &tools, || {})
        .unwrap();
        Job {
            receipt: None,
            request,
            run,
            _scratch: scratch,
            text: String::new(),
        }
    };
    chat.job = Some(start(&chat));
    chat.stop();
    assert!(chat.job.is_none() && chat.proposal.is_none());
    let mut job = start(&chat);
    let then = Instant::now();
    loop {
        if let Some(result) = job.poll() {
            result.unwrap();
            break;
        }
        assert!(then.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    chat.complete(job.request, &job.text).unwrap();
    assert!(matches!(chat.proposal, Some((_, Plan::Items(_)))));
    assert_eq!(store.draft(&k.id).unwrap(), k);
}

#[test]
fn naming_a_kit_requires_whole_kit_scope_and_a_separate_approval() {
    let (_, k) = fixture();
    let raw = r#"```brand
{"kitName":"Mây","changes":[{"name":"Monogram","group":"Symbols"}]}
```"#;
    assert!(changes::parse(raw, &k, false, &["a".into()], false).is_err());
    let Some(Plan::Items(mut d)) = changes::parse(raw, &k, false, &[], false).unwrap() else {
        panic!()
    };
    assert_eq!(changes::merge(&k, &d).unwrap().name, "Mây");
    d[0].selected = false;
    let revised = changes::merge(&k, &d).unwrap();
    assert_eq!(revised.name, k.name);
    assert_eq!(revised.items.len(), 3);
}

#[test]
fn duplicate_evidence_is_local_and_scoped() {
    let (mut chat, mut kit) = fixture();
    for item in &mut kit.items {
        item.logo = "a".repeat(64);
    }
    let req = chat.prepare(&kit, None, String::new(), None).unwrap();
    let payload: serde_json::Value = serde_json::from_str(&req.prompt).unwrap();
    assert_eq!(payload["items"][1]["sameLogoAs"], "a");
    assert!(!req.prompt.contains(&kit.items[0].logo));
    chat.refs = vec!["b".into()];
    let req = chat.prepare(&kit, None, String::new(), None).unwrap();
    let payload: serde_json::Value = serde_json::from_str(&req.prompt).unwrap();
    assert!(payload["items"][0]["sameLogoAs"].is_null());
}

#[test]
fn editing_a_draft_invalidates_prior_chat_context() {
    let (mut chat, mut kit) = fixture();
    let first = chat.prepare(&kit, None, String::new(), None).unwrap();
    chat.complete(first, "Former client data").unwrap();
    kit.draft += 1;
    kit.items.pop();
    chat.composer = TextEdit::new("Next");
    assert!(
        !chat
            .prepare(&kit, None, String::new(), None)
            .unwrap()
            .prompt
            .contains("Former client data")
    );
}

#[test]
fn scoped_font_reuse_and_explicit_clear() {
    let (_, mut k) = fixture();
    k.items[0].font = "a".repeat(64);
    k.items[1].position = Some([0.2, 0.3]);
    let raw = r#"```brand
{"tags":"VN","changes":[{"id":"b","fontFrom":"a","term":"Studio","clear":["position"]}]}
```"#;
    assert!(changes::parse(raw, &k, false, &["b".into()], false).is_err());
    assert!(
        changes::parse(
            &raw.replace("\"tags\":\"VN\",", ""),
            &k,
            false,
            &["b".into()],
            false
        )
        .is_err()
    );
    let Some(Plan::Items(d)) = changes::parse(raw, &k, false, &[], false).unwrap() else {
        panic!()
    };
    let next = changes::merge(&k, &d).unwrap();
    assert_eq!(next.tags, "VN");
    assert_eq!(next.items[1].font, k.items[0].font);
    assert_eq!(next.items[1].position, None);
    assert_eq!(next.items[1].term, "Studio");
    assert!(changes::parse(&raw.replace("fontFrom", "font"), &k, false, &[], false).is_err());
}

#[test]
fn brand_sources_handoff_scopes_chat_without_disclosing_source() {
    let (mut chat, mut kit) = fixture();
    kit.items[0].source = "https://example.org/private".into();
    chat.set_brand_refs(vec![kit.items[0].id.clone()]);
    let request = chat.prepare(&kit, None, String::new(), None).unwrap();
    assert!(request.prompt.contains("#ffffff"));
    assert!(!request.prompt.contains("example.org"));
    assert!(!request.prompt.contains("Other language"));
    assert!(chat.approval.is_none() && chat.job.is_none());
}

#[test]
fn future_chat_brand_refuses_unknown_history() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let id = uid();
    let data = json!({"id":id,"history":[{"agent":"future-agent","question":"Q","answer":"A","revision":1,"scoped":false}]});
    store.write_chat(&id, &data).unwrap();
    assert!(store.read_chat::<Transcript>(&id).is_err());
    assert_eq!(store.read_chat::<serde_json::Value>(&id).unwrap(), data);
}

pub(crate) fn begin_emotion(s: &mut Studio) -> serde_json::Value {
    let mut k = Kit {
        id: uid(),
        name: "Coffee".into(),
        ..Default::default()
    };
    s.brand_store().save(&mut k).unwrap();
    s.brand.kit = Some(k);
    s.open_brand_chat();
    assert_eq!(s.brand.chat.choice.agent, Agent::Emotion);
    s.brand.chat.composer = TextEdit::new("Suggest coffee captions");
    s.review_brand_message();
    let req = s.brand.chat.approval.as_ref().unwrap();
    let messages =
        json!([{"role":"system","content":changes::RULES},{"role":"user","content":req.prompt}]);
    s.send_brand_message();
    assert!(s.brand.chat.busy());
    messages
}
pub(crate) fn stop_emotion(s: &mut Studio) {
    s.brand.chat.stop();
}
pub(crate) fn confirming(s: &Studio) -> bool {
    s.brand
        .chat
        .failed_charge
        .as_ref()
        .is_some_and(|c| c.label() == "Finishing the charge…")
}
pub(crate) fn verify_emotion(s: &mut Studio, mode: &str) -> bool {
    let success = !s.brand.chat.history.is_empty();
    if success {
        assert_eq!(s.brand.chat.proposal.is_some(), mode != "emotion-plain");
        let saved = s
            .brand_store()
            .read_chat::<Transcript>(&s.brand.chat.id)
            .unwrap();
        assert_eq!(saved.history[0].charge.as_ref().unwrap().amount, Some(1240));
        #[derive(Deserialize, Serialize)]
        struct Old {
            agent: Agent,
            question: String,
            answer: String,
            revision: u64,
            draft: u64,
            scoped: bool,
        }
        let old: Old =
            serde_json::from_value(serde_json::to_value(&saved.history[0]).unwrap()).unwrap();
        let read: Exchange = serde_json::from_value(serde_json::to_value(old).unwrap()).unwrap();
        assert!(read.charge.is_none());
    } else {
        assert!(s.brand.chat.proposal.is_none());
        assert_eq!(s.brand.chat.composer.text, "Suggest coffee captions");
        if mode != "emotion-comments" {
            assert_eq!(
                s.brand.chat.failed_charge.as_ref().map(|c| c.label()),
                (mode != "emotion-one").then(|| "1,240 credits".to_owned())
            );
        }
        assert!(!s.brand.chat.message.is_empty());
        s.open_brand_chat();
        assert_eq!(s.brand.chat.composer.text, "Suggest coffee captions");
    }
    success
}

pub(crate) fn editor_emotion(s: &mut Studio) -> serde_json::Value {
    let store = s.brand_store();
    let mut kit = s.brand.kit.clone().unwrap();
    kit.items.push(Item {
        id: uid(),
        name: "Captions".into(),
        color: "#123456".into(),
        ..Default::default()
    });
    store.publish(&mut kit).unwrap();
    let before = store.read_chat::<serde_json::Value>(&kit.id).unwrap();
    s.brand.kit = Some(kit.clone());
    s.brand.editor = true;
    s.open_brand_chat();
    s.brand.chat.composer = TextEdit::new("Check the current selection");
    s.review_brand_message();
    let request = s.brand.chat.approval.as_ref().unwrap();
    let body: serde_json::Value = serde_json::from_str(&request.prompt).unwrap();
    assert_eq!(body["mode"], "editor");
    assert_eq!(body["target"]["selectionCount"], s.timeline.selected.len());
    assert_eq!(body["target"]["playhead"], s.timeline.playhead());
    let messages = json!([{"role":"system","content":changes::RULES},{"role":"user","content":request.prompt}]);
    s.send_brand_message();
    let start = std::time::Instant::now();
    while s.brand.chat.busy() || !s.chat.emotion.pending.is_empty() {
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        s.poll_brand_chat();
        s.poll_emotion();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(s.brand.chat.history.len(), 1);
    assert_eq!(
        s.brand.chat.history[0].charge.as_ref().unwrap().amount,
        Some(1240)
    );
    assert_eq!(
        store.read_chat::<serde_json::Value>(&kit.id).unwrap(),
        before
    );
    s.brand.editor = false;
    s.brand.chat = Chat::default();
    messages
}

#[cfg(unix)]
pub(crate) fn joined_charge(s: &Studio) -> Option<u64> {
    let chat = &s.brand.chat;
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
