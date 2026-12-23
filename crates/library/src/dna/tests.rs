use super::*;

fn rule(text: &str) -> Rule {
    Rule {
        id: uid(),
        instruction: text.into(),
        ..Default::default()
    }
}

fn kitchen() -> Profile {
    let mut sauce = rule("Show thickness before turning off the heat.");
    sauce.when.push(Condition {
        key: "dish".into(),
        op: "eq".into(),
        value: "sauce".into(),
    });
    let mut hands = rule("Show both hands.");
    hands.when.push(Condition {
        key: "aspect".into(),
        op: "in".into(),
        value: "9:16, 3:4".into(),
    });
    Profile {
        id: uid(),
        name: "Món ngon".into(),
        language: "vi-VN".into(),
        groups: vec![Group {
            id: uid(),
            name: "Dấu hiệu món đã chín".into(),
            rules: vec![rule("Keep kitchen sounds."), sauce, hands],
        }],
        ..Default::default()
    }
}

#[test]
fn two_briefs_use_the_same_published_rules_without_implying_missing_context() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::new(root.path());
    let mut p = kitchen();
    store.save(&mut p).unwrap();
    assert_eq!(store.load(&p.id).unwrap(), p);
    assert_eq!(store.search("dau hieu").unwrap().len(), 1);
    let empty = resolve(&p, &Context::new());
    assert_eq!(empty.matched.len(), 1);
    assert_eq!(empty.missing.len(), 2);
    store.publish(&mut p).unwrap();
    let p = store
        .version(&Pin {
            id: p.id,
            revision: 1,
        })
        .unwrap();
    let a = Context::from([
        ("dish".into(), "Sauce".into()),
        ("aspect".into(), "9:16".into()),
    ]);
    let b = Context::from([
        ("dish".into(), "Bread".into()),
        ("aspect".into(), "16:9".into()),
    ]);
    assert_eq!(resolve(&p, &a).matched.len(), 3);
    assert_eq!(resolve(&p, &b).matched.len(), 1);
    assert_eq!(resolve(&p, &b).skipped.len(), 2);
}

fn pin(p: &Profile) -> Pin {
    Pin {
        id: p.id.clone(),
        revision: p.revision,
    }
}

fn published() -> (tempfile::TempDir, Store, Profile) {
    let root = tempfile::tempdir().unwrap();
    let store = Store::new(root.path());
    let mut p = kitchen();
    store.publish(&mut p).unwrap();
    (root, store, p)
}

#[test]
fn bounds_missing_keys_disabling_and_structured_conflicts() {
    let mut p = kitchen();
    let mut first = rule("Two caption lines");
    first.key = "Lines".into();
    first.value = "2".into();
    first.priority = "must".into();
    first.when.push(Condition {
        key: "duration".into(),
        op: "range".into(),
        value: "10..20".into(),
    });
    let mut other = first.clone();
    other.id = uid();
    other.instruction = "Only one line".into();
    other.value = "1".into();
    p.groups[0].rules = vec![first, other];
    for duration in ["10", "15", "20"] {
        let result = resolve(&p, &Context::from([("DURATION".into(), duration.into())]));
        assert_eq!(result.matched.len(), 2);
        assert_eq!(result.conflicts.len(), 1);
    }
    for duration in ["9.999", "21", "NaN", "inf", "1s"] {
        let result = resolve(&p, &Context::from([("duration".into(), duration.into())]));
        assert_eq!(result.skipped.len(), 2);
        assert!(result.conflicts.is_empty());
    }
    p.groups[0].rules[0].enabled = false;
    let result = resolve(&p, &Context::new());
    assert_eq!(result.skipped.len(), 1);
    assert_eq!(result.missing.len(), 1);
    p.groups[0].rules[1].when[0].value = "20..10".into();
    assert!(p.validate().is_err());
}

#[test]
fn draft_changes_cannot_overwrite_a_newer_edit_or_a_published_snapshot() {
    let (_root, store, mut p) = published();
    let mut stale = p.clone();
    let original = p.clone();
    p.groups[0].rules[0].locked = true;
    p.name = "Still private".into();
    store.save(&mut p).unwrap();
    assert!(store.publish(&mut stale).is_err());
    assert_eq!(stale, original);
    let mut bypass = p.clone();
    bypass.groups[0].rules[0].locked = false;
    bypass.groups[0].rules[0].instruction = "Change while unlocking".into();
    assert!(store.save(&mut bypass).is_err());
    bypass.groups.clear();
    assert!(store.save(&mut bypass).is_err());
    assert_eq!(store.load(&p.id).unwrap(), p);
    assert_eq!(store.version(&pin(&p)).unwrap(), original);
    p.groups[0].rules[0].locked = false;
    store.save(&mut p).unwrap();
    p.groups[0].rules[0].instruction = "After explicit unlock".into();
    store.publish(&mut p).unwrap();
    assert_eq!((p.revision, p.draft), (2, 4));
    assert_eq!(store.version(&pin(&original)).unwrap(), original);
    let second = p.clone();
    store.restore(&mut p, 1).unwrap();
    assert_eq!((p.revision, p.draft), (3, 5));
    assert_eq!(p.groups, original.groups);
    assert_eq!(store.version(&pin(&second)).unwrap(), second);
}

#[test]
fn archived_style_survives_for_pinned_projects_and_deletion_removes_all_bindings() {
    let (root, store, mut p) = published();
    let lib = crate::Library::open(root.path()).unwrap();
    let project = lib.create(&emotion_project::Project::demo()).unwrap();
    let old = pin(&p);
    store.set_pin(&project, Some(&old)).unwrap();
    let copy = lib.duplicate(&project, "Copy").unwrap();
    assert!(store.pin(&copy).unwrap().is_none());
    assert_eq!(lib.list().unwrap().len(), 2);
    p.name = "v2".into();
    store.publish(&mut p).unwrap();
    p.archived = true;
    store.save(&mut p).unwrap();
    assert_eq!(store.pin(&project).unwrap().as_ref(), Some(&old));
    assert_ne!(store.version(&old).unwrap().name, p.name);
    assert_eq!(
        store.projects(&p.id).unwrap(),
        std::slice::from_ref(&project)
    );
    store.set_pin(&copy, Some(&pin(&p))).unwrap();
    store.delete(&p.id).unwrap();
    assert!(store.pin(&project).unwrap().is_none());
    assert!(store.pin(&copy).unwrap().is_none());
    assert!(store.version(&old).is_err());
    assert!(store.save(&mut p).is_err());
    assert!(store.list().unwrap().is_empty());
}

#[test]
fn auxiliary_data_is_private_to_each_profile_and_never_inherited() {
    let (_root, store, mut p) = published();
    p.learning = true;
    store.publish(&mut p).unwrap();
    store.write_chat(&p.id, &["Original"]).unwrap();
    store.write_sources(&p.id, &["Measured"]).unwrap();
    assert_eq!(store.read_chat::<Vec<String>>(&p.id).unwrap(), ["Original"]);
    assert_eq!(
        store.read_sources::<Vec<String>>(&p.id).unwrap(),
        ["Measured"]
    );
    for variant in [true, false] {
        let child = store.copy(&p, variant).unwrap();
        assert!(!child.learning);
        assert_eq!(child.base.is_some(), variant);
        assert!(
            store
                .read_chat::<Vec<String>>(&child.id)
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .read_sources::<Vec<String>>(&child.id)
                .unwrap()
                .is_empty()
        );
    }
    p.learning = false;
    store.save(&mut p).unwrap();
    store.restore(&mut p, 2).unwrap();
    assert!(!p.learning);
    let chat = store.dir(&p.id).unwrap().join("chat.json");
    std::fs::write(&chat, "{").unwrap();
    assert!(store.read_chat::<Vec<String>>(&p.id).is_err());
    assert_eq!(std::fs::read_to_string(&chat).unwrap(), "{");
    assert_eq!(store.load(&p.id).unwrap(), p);
}

#[test]
fn three_way_update_preserves_local_edits_and_only_merges_on_save() {
    let (_root, store, mut base) = published();
    let old = pin(&base);
    let mut jp = store.copy(&base, true).unwrap();
    jp.language = "ja".into();
    jp.groups[0].rules[0].instruction = "Make space for Japanese narration".into();
    jp.groups[0].rules[1].locked = true;
    jp.groups[0].rules.remove(2);
    let local = rule("Japanese-only cue");
    jp.groups[0].rules.push(local.clone());
    store.publish(&mut jp).unwrap();
    base.description = "New description".into();
    base.groups[0].name = "Cooking".into();
    for r in &mut base.groups[0].rules {
        r.instruction = "Upstream edit".into();
    }
    base.groups[0].rules.push(rule("Imported"));
    store.publish(&mut base).unwrap();
    let mut update = store.rebase(&jp).unwrap();
    assert_eq!(store.load(&jp.id).unwrap(), jp);
    assert_eq!(jp.base, Some(old));
    assert_eq!(update.base, Some(pin(&base)));
    assert_eq!(update.language, "ja");
    assert_eq!(update.description, base.description);
    assert_eq!(update.groups[0].name, "Cooking");
    assert_eq!(update.groups[0].rules[0], jp.groups[0].rules[0]);
    assert_eq!(update.groups[0].rules[1], jp.groups[0].rules[1]);
    assert_eq!(update.groups[0].rules[2], local);
    assert_eq!(update.groups[0].rules[3], base.groups[0].rules[3]);
    assert_eq!(update.groups[0].rules.len(), 4);
    store.save(&mut update).unwrap();
    assert_eq!(store.load(&jp.id).unwrap(), update);
    assert_eq!(store.rebase(&update).unwrap(), update);
    base.base = Some(pin(&jp));
    assert!(store.publish(&mut base).is_err());
    assert!(store.delete(&base.id).is_err());
    update.base = None;
    store.save(&mut update).unwrap();
    store.delete(&base.id).unwrap();
    assert_eq!(store.load(&jp.id).unwrap(), update);
}

#[test]
fn validation_refuses_invalid_changes_without_replacing_the_draft() {
    let (_root, store, p) = published();
    let mut next = p.clone();
    next.groups[0].rules[0].id = next.groups[0].id.clone();
    assert!(store.save(&mut next).is_err());
    next.groups[0].rules[0].id = uid();
    next.groups[0].rules[0].key = "Speed".into();
    assert!(store.save(&mut next).is_err());
    next.groups[0].rules[0].value = "0.5".into();
    next.groups[0].rules[1].when[0].op = "run".into();
    assert!(store.save(&mut next).is_err());
    assert_eq!(store.load(&p.id).unwrap(), p);
    for bad in ["", ".", "..", "other/dna", "/tmp", "../name", "名字"] {
        assert!(store.delete(bad).is_err());
        assert!(store.write_chat(bad, &"no").is_err());
    }
}

#[test]
fn failed_publish_and_future_head_preserve_the_last_readable_version() {
    let (_root, store, mut p) = published();
    let dir = store.dir(&p.id).unwrap();
    let original = p.clone();
    p.name = "New name".into();
    std::fs::create_dir(dir.join("v2.json")).unwrap();
    assert!(store.publish(&mut p).is_err());
    assert_eq!(store.load(&p.id).unwrap(), original);
    assert_eq!(store.version(&pin(&p)).unwrap(), original);
    assert_eq!(p.revision, 1);
    std::fs::remove_dir(dir.join("v2.json")).unwrap();
    let head = dir.join("head.json");
    let mut data: serde_json::Value = files::read(&head).unwrap();
    data["format"] = 99.into();
    files::write(&head, &data).unwrap();
    assert!(store.publish(&mut p).is_err());
    assert!(store.write_sources(&p.id, &["New file"]).is_err());
    assert!(store.delete(&p.id).is_err());
    assert_eq!(files::read::<serde_json::Value>(&head).unwrap(), data);
}

#[cfg(unix)]
#[test]
fn refuses_links_instead_of_following_them_to_external_data() {
    use std::os::unix::fs::symlink;
    let (root, store, p) = published();
    let outside = root.path().join("private");
    std::fs::write(&outside, "[]").unwrap();
    let dir = store.dir(&p.id).unwrap();
    symlink(&outside, dir.join("sources.json")).unwrap();
    assert!(store.read_sources::<Vec<String>>(&p.id).is_err());
    assert!(store.write_sources(&p.id, &["Change"]).is_err());
    symlink(&dir, dir.parent().unwrap().join("alias")).unwrap();
    assert!(store.delete("alias").is_err());
    assert!(store.read_chat::<Vec<String>>("alias").is_err());
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "[]");
    assert_eq!(store.load(&p.id).unwrap(), p);
}

#[test]
fn detaching_a_parent_does_not_break_an_existing_grandchild() {
    let (_root, store, base) = published();
    let mut parent = store.copy(&base, true).unwrap();
    store.publish(&mut parent).unwrap();
    let mut child = store.copy(&parent, true).unwrap();
    parent.base = None;
    store.save(&mut parent).unwrap();
    store.delete(&base.id).unwrap();
    child.description = "Independent third generation".into();
    store.publish(&mut child).unwrap();
    assert_eq!(store.version(&pin(&child)).unwrap(), child);
}

#[test]
fn upstream_moves_and_deletions_do_not_erase_local_exceptions() {
    let (_root, store, mut base) = published();
    let mut child = store.copy(&base, true).unwrap();
    child.groups[0].rules[0].instruction = "My override".into();
    store.save(&mut child).unwrap();
    let moved = base.groups[0].rules.remove(1);
    base.groups.clear();
    base.groups.push(Group {
        id: uid(),
        name: "New".into(),
        rules: vec![moved.clone()],
    });
    store.publish(&mut base).unwrap();
    let next = store.rebase(&child).unwrap();
    assert_eq!(next.groups[0].rules.len(), 1);
    assert_eq!(next.groups[0].rules[0].instruction, "My override");
    assert_eq!(next.groups[1].rules, [moved]);
}

#[test]
fn a_competing_writer_does_not_corrupt_profiles_or_session_files() {
    let (root, store, mut p) = published();
    store.write_chat(&p.id, &["Existing chat"]).unwrap();
    let lock = files::lock(&root.path().join(".creative-dna")).unwrap();
    let before = p.clone();
    assert!(store.publish(&mut p).is_err());
    assert!(store.write_chat(&p.id, &["Lost chat"]).is_err());
    assert_eq!(p, before);
    assert_eq!(
        store.read_chat::<Vec<String>>(&p.id).unwrap(),
        ["Existing chat"]
    );
    drop(lock);
    store.publish(&mut p).unwrap();
    assert_eq!(p.revision, 2);
}

#[test]
fn draft_names_languages_and_bad_sources_never_replace_published_data() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::new(root.path());
    let mut p = kitchen();
    store.publish(&mut p).unwrap();
    let original = Summary::from(&p);
    p.name = "日本語".into();
    p.language = "ja".into();
    store.save(&mut p).unwrap();
    store.save(&mut p).unwrap();
    assert_eq!(
        store.catalog().unwrap(),
        (vec![Summary::from(&p)], vec![original])
    );
    let file = store.dir(&p.id).unwrap().join("sources.json");
    store.replace_sources(&p.id, &[], &[rule("Music")]).unwrap();
    assert!(store.replace_sources(&p.id, &[], &[rule("Late")]).is_err());
    std::fs::write(&file, b"unreadable").unwrap();
    assert!(
        store
            .replace_sources(&p.id, &[], &[rule("Capture")])
            .is_err()
    );
    assert_eq!(std::fs::read(file).unwrap(), b"unreadable");
}
#[test]
fn reviewed_defaults_stay_with_the_pin_and_detachment_survives_restore() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::new(root.path());
    let mut p = kitchen();
    store.publish(&mut p).unwrap();
    let reviewed = Selection {
        pin: pin(&p),
        labels: "language=ja".into(),
        excluded: [p.groups[0].rules[0].id.clone()].into(),
    };
    store.set_selection("one", Some(reviewed.clone())).unwrap();
    assert_eq!(
        Store::new(root.path()).selection("one").unwrap(),
        Some(reviewed)
    );
    let mut second = store.copy(&p, true).unwrap();
    store.publish(&mut second).unwrap();
    second.base = None;
    store.save(&mut second).unwrap();
    store.delete(&p.id).unwrap();
    store.restore(&mut second, 1).unwrap();
    assert_eq!(second.base, None);
}
