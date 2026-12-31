use super::*;
use serde_json::{Value, json};

#[test]
fn future_chat_survives_messages_and_repeated_saves() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chat.json");
    for other in [
        json!({"items":[],"sessions":{"future-agent":{"id":"new","seen":1,"tokens":5,"of":null}}}),
        json!({"items":[{"Agent":["future-agent","answer"]}],"sessions":{}}),
        json!({"items":[{"Note":{"SignedOut":"future-agent"}}],"sessions":{}}),
        json!({"items":[{"Later":true}],"sessions":{}}),
        json!({"items":[{"Note":"Later"}],"sessions":{}}),
    ] {
        let data = json!({"open":0,"all":[other,{"items":[{"You":"Known"}],"sessions":{}}]});
        std::fs::write(&path, data.to_string()).unwrap();
        for n in 1..=2 {
            let mut chats = Chats::load(dir.path());
            assert_eq!(chats.hidden(), 1);
            chats.open(0);
            assert_eq!(chats.titles(), [(1, "Known".into())]);
            assert_eq!(chats.now().items.len(), n);
            chats.now_mut().items.push(Item::You("More".into()));
            let bytes = chats.encode().unwrap();
            std::fs::write(&path, &bytes).unwrap();
            let saved: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(saved["all"][0], other);
            assert_eq!(saved["open"], 1);
        }
    }
}

#[test]
fn future_chat_truncated_file_has_a_recovery_copy() {
    let dir = tempfile::tempdir().unwrap();
    for raw in ["{\"all\":[", "not json"] {
        let path = dir.path().join("chat.json");
        std::fs::write(&path, raw).unwrap();
        let mut chats = Chats::load(dir.path());
        std::fs::write(path, chats.encode().unwrap()).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join(".cache/chat.json.bak")).unwrap(),
            raw
        );
    }
}

#[test]
fn future_chat_choice_keeps_access_and_known_models() {
    let mut prefs = rune::prefs::Prefs::memory();
    let key = crate::chat_actions::CHAT;
    let stored = json!({
        "agent":"future-agent",
        "models":{"future-agent":["new",null],"codex":["kept","high"]},
        "access":{"voice":"saved"}
    });
    prefs.set(key, &stored).unwrap();
    let choice: Choice = prefs.get(key).unwrap_or_default();
    assert_eq!(choice.agent, Agent::default());
    assert_eq!(choice.access.voice, "saved");
    assert_eq!(
        serde_json::to_value(choice).unwrap()["models"],
        json!({"codex":["kept","high"]})
    );
}

#[test]
fn only_hidden_chats_leave_room_for_new_messages() {
    let entry = json!({"items":[{"Note":"Unknown"}],"sessions":{},"future":42});
    let data = json!({"all":[entry,entry],"open":1,"other":true});
    let mut chats = Chats::read(Some(data.to_string().into_bytes()));
    assert_eq!(chats.hidden(), 2);
    assert!(chats.titles().is_empty());
    chats.start();
    chats.now_mut().items.push(Item::You("New".into()));
    chats.fork();
    let saved: Value = serde_json::from_slice(&chats.encode().unwrap()).unwrap();
    assert_eq!(saved["all"][0], entry);
    assert_eq!(saved["all"][1], entry);
    assert_eq!(saved["open"], 3);
    assert_eq!(saved["other"], true);
}

#[test]
fn failed_chat_backup_blocks_replacement_until_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join(".cache");
    let path = dir.path().join("chat.json");
    std::fs::write(&path, "{").unwrap();
    std::fs::write(&cache, "blocked").unwrap();
    let mut chats = Chats::load(dir.path());
    assert!(chats.encode().is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
    std::fs::remove_file(&cache).unwrap();
    std::fs::write(&path, chats.encode().unwrap()).unwrap();
    chats.encode().unwrap();
    assert_eq!(
        std::fs::read_to_string(cache.join("chat.json.bak")).unwrap(),
        "{"
    );
}

#[test]
fn emotion_choice_and_charges_survive_saves() {
    let mut choice = Choice {
        agent: Agent::Emotion,
        ..Default::default()
    };
    choice.set_model(Some("emotion-1".into()));
    let round: Choice = serde_json::from_value(serde_json::to_value(choice).unwrap()).unwrap();
    assert_eq!(round.agent, Agent::Emotion);
    assert_eq!(round.saved_model(), Some("emotion-1"));
    let mut chats = Chats::default();
    let chat = chats.now_mut();
    chat.items.push(Item::You("Edit".into()));
    chat.say(Agent::Emotion, "Done.");
    for (amount, estimated, label) in [
        (None, false, "Finishing the charge…"),
        (Some(0), false, "No credits used"),
        (Some(1240), true, "about 1,240 credits"),
        (Some(1240), false, "1,240 credits"),
    ] {
        chats.now_mut().outcomes = vec![Outcome {
            items: 0..2,
            seconds: 1,
            place: None,
            charge: Some(crate::emotion::Charge {
                confirming: true,
                id: "turn".into(),
                ceiling: 40000,
                amount,
                estimated,
            }),
        }];
        assert_eq!(
            chats.now().outcomes[0].charge.as_ref().unwrap().label(),
            label
        );
        let mut loaded = Chats::read(Some(chats.encode().unwrap()));
        assert_eq!(
            loaded.now().outcomes[0].charge.as_ref().unwrap().label(),
            if amount.is_none() {
                "Charge not confirmed yet. See Plans & credits."
            } else {
                label
            }
        );
        assert!(loaded.now().may_bill(0..2));
        assert!(!loaded.now().went_wrong(0..2));
        loaded.now_mut().items[1] = Item::Note(Note::Stopped);
        assert!(loaded.now().went_wrong(0..2) && loaded.now().may_bill(0..2));
    }
}

#[cfg(unix)]
#[test]
fn linked_chat_cannot_load_a_neighboring_conversation() {
    let temp = tempfile::tempdir().unwrap();
    let other = temp.path().join("other.json");
    let mut original = Chats::default();
    original.now_mut().items.push(Item::You("Private".into()));
    std::fs::write(&other, original.encode().unwrap()).unwrap();
    std::os::unix::fs::symlink(&other, temp.path().join(Chats::FILE)).unwrap();
    let mut loaded = Chats::load(temp.path());
    assert!(loaded.now().items.is_empty());
    assert!(loaded.encode().is_err());
    assert!(!temp.path().join(".cache/chat.json.bak").exists());
}
