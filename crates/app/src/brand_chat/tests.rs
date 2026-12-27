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
