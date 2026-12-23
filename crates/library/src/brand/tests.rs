use super::*;
fn kit() -> Kit {
    Kit {
        id: uid(),
        name: "Mây".into(),
        items: vec![Item {
            id: uid(),
            name: "Title".into(),
            color: "#00ff00".into(),
            group: "Từ dễ nhầm".into(),
            role: "Thuật ngữ".into(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn pins_are_independent_of_the_live_draft_and_other_projects() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut k = kit();
    s.save(&mut k).unwrap();
    let mut stale = k.clone();
    assert!(s.set_pin("one", Some(&k.pin())).is_err());
    s.publish(&mut k).unwrap();
    let first = k.clone();
    s.set_pin("one", Some(&first.pin())).unwrap();
    k.items[0].color = "#ab0000".into();
    s.save(&mut k).unwrap();
    assert!(s.publish(&mut stale).is_err());
    assert_eq!(s.version(&first.pin()).unwrap(), first);
    assert_eq!(s.list().unwrap(), vec![k.clone()]);
    s.publish(&mut k).unwrap();
    let reopened = Store::new(tmp.path());
    assert_eq!(reopened.draft(&k.id).unwrap(), k);
    assert_eq!(reopened.pin("two").unwrap(), None);
    assert_eq!(
        reopened
            .version(&reopened.pin("one").unwrap().unwrap())
            .unwrap(),
        first
    );
    reopened.set_pin("one", None).unwrap();
    assert_eq!(reopened.pin("one").unwrap(), None);
}

#[test]
fn custom_conditions_never_guess_missing_values() {
    let mut k = kit();
    let i = &mut k.items[0];
    i.when = "dish = sauce\naspect=9:16".into();
    let mut facts = BTreeMap::from([("aspect".into(), "16:9".into())]);
    assert_eq!(i.matches(&facts), Ok(false));
    facts.insert("aspect".into(), "9:16".into());
    assert!(i.matches(&facts).is_err());
    facts.insert("dish".into(), "Sauce".into());
    assert_eq!(i.matches(&facts), Ok(true));
    i.when = "dish".into();
    assert!(k.validate().is_err());
}
#[test]
fn logos_outlive_sources_and_cannot_cross_clients() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut k = kit();
    let src = tmp.path().join("logo.png");
    fs::write(&src, b"corrupt").unwrap();
    assert!(s.import_logo(&k.id, &src).is_err());
    let mut bytes = vec![];
    png::Encoder::new(&mut bytes, 1, 1)
        .write_header()
        .unwrap()
        .write_image_data(&[7])
        .unwrap();
    fs::write(&src, &bytes).unwrap();
    let hash = s.import_logo(&k.id, &src).unwrap();
    assert_eq!(s.import_logo(&k.id, &src).unwrap(), hash);
    fs::remove_file(src).unwrap();
    k.items[0].logo = hash.clone();
    s.publish(&mut k).unwrap();
    assert!(s.logo("../", &hash).is_err());
    assert!(s.logo(&k.id, "../pins").is_err());
    let mut second = kit();
    second.items[0].logo = hash.clone();
    assert!(s.publish(&mut second).is_err());
    let saved = s.logo(&k.id, &hash).unwrap();
    assert_eq!(fs::read(&saved).unwrap(), bytes);
    fs::write(saved, b"tampered").unwrap();
    assert!(s.logo(&k.id, &hash).is_err());
}
#[test]
fn a_failed_write_never_advances_the_draft() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut k = kit();
    s.publish(&mut k).unwrap();
    let saved = k.clone();
    fs::create_dir(s.root.join(&k.id).join("v2.json")).unwrap();
    k.name = "New".into();
    assert!(s.publish(&mut k).is_err());
    assert_eq!(s.draft(&k.id).unwrap(), saved);
    assert_eq!(k.draft, saved.draft);
    assert_eq!(s.version(&saved.pin()).unwrap(), saved);
}
#[cfg(unix)]
#[test]
fn symlinks_cannot_redirect_library_writes() {
    let tmp = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    std::os::unix::fs::symlink(other.path(), &s.root).unwrap();
    assert!(s.save(&mut kit()).is_err());
    assert!(fs::read_dir(other.path()).unwrap().next().is_none());
}

#[test]
fn chat_is_isolated_even_before_publishing_and_a_busy_writer_cannot_replace_it() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let a = kit();
    let b = kit();
    s.write_chat(&a.id, &vec!["sample"]).unwrap();
    assert_eq!(s.read_chat::<Vec<String>>(&a.id).unwrap(), ["sample"]);
    assert!(s.read_chat::<Vec<String>>(&b.id).unwrap().is_empty());
    assert!(s.list().unwrap().is_empty());
    let _writer = files::lock(&s.root).unwrap();
    assert!(s.write_chat(&a.id, &vec!["changed"]).is_err());
    assert_eq!(s.read_chat::<Vec<String>>(&a.id).unwrap(), ["sample"]);
    assert!(s.read_chat::<String>("../").is_err());
}

#[test]
fn future_formats_and_unknown_fields_are_retained() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut k = kit();
    s.publish(&mut k).unwrap();
    let head = s.root.join(&k.id).join(HEAD);
    for record in [
        serde_json::json!({"format": 2, "kit": k}),
        serde_json::json!({"format": 1, "kit": k, "added": true}),
    ] {
        files::write(&head, &record).unwrap();
        assert!(s.save(&mut k).is_err());
        assert_eq!(files::read::<serde_json::Value>(&head).unwrap(), record);
    }
    let mut other = kit();
    s.save(&mut other).unwrap();
    assert_eq!(s.list().unwrap(), vec![other]);
}

#[test]
fn invalid_values_never_replace_the_saved_draft() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut k = kit();
    s.save(&mut k).unwrap();
    let saved = k.clone();
    k.items.push(k.items[0].clone());
    assert!(s.save(&mut k).is_err());
    k.items.pop();
    k.items[0].position = Some([0.5, f32::NAN]);
    assert!(s.save(&mut k).is_err());
    k.items[0].position = None;
    k.items[0].color = "#a1234z".into();
    assert!(s.save(&mut k).is_err());
    assert_eq!(s.draft(&k.id).unwrap(), saved);
}

#[test]
fn trash_blocks_stale_writes_and_restores_exact_pins() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut k = kit();
    s.publish(&mut k).unwrap();
    let pin = k.pin();
    s.set_pin("p", Some(&pin)).unwrap();
    assert_eq!(s.usages(&k.id).unwrap(), vec![("p".into(), pin.clone())]);
    s.trash(&k).unwrap();
    assert!(s.list().unwrap().is_empty());
    assert_eq!(s.trashed().unwrap(), vec![k.clone()]);
    assert!(s.save(&mut k).is_err());
    assert!(s.version(&pin).is_err());
    let mut live = s.restore(&k.id).unwrap();
    assert!(s.save(&mut k).is_err());
    live.items.clear();
    s.save(&mut live).unwrap();
    let restored = s.restore_version(&live, 1).unwrap();
    assert_eq!(restored.items, k.items);
    assert_eq!(s.version(&s.pin("p").unwrap().unwrap()).unwrap(), k);
}

#[test]
fn variant_reconciles_independent_fields_and_reviewed_conflicts() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut k = kit();
    s.publish(&mut k).unwrap();
    let mut local = s.fork(&k.pin(), "VN", true).unwrap();
    local.items[0].term = "Mây".into();
    local.items[0].color = "#ff0000".into();
    s.save(&mut local).unwrap();
    k.items[0].color = "#123456".into();
    k.items[0].note = "New".into();
    s.publish(&mut k).unwrap();
    let sync = s.sync(&local).unwrap();
    assert_eq!(sync.conflicts.len(), 1);
    assert_eq!(sync.next.items[0].color, "#ff0000");
    let mut accepted = sync.resolve(&[0]).unwrap();
    assert_eq!(accepted.items[0].term, "Mây");
    assert_eq!(accepted.items[0].note, "New");
    assert_eq!(accepted.items[0].color, "#123456");
    assert_eq!(s.draft(&local.id).unwrap(), local);
    s.save(&mut accepted).unwrap();
    assert_eq!(accepted.base, Some(k.pin()));
}

#[test]
fn packages_only_share_the_published_content_and_verify_assets_before_import() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut k = kit();
    let source = tmp.path().join("picture.png");
    let mut bytes = vec![];
    png::Encoder::new(&mut bytes, 1, 1)
        .write_header()
        .unwrap()
        .write_image_data(&[11])
        .unwrap();
    fs::write(&source, &bytes).unwrap();
    assert!(s.import_font(&k.id, &source).is_err());
    let hash = s.import_logo(&k.id, &source).unwrap();
    k.items[0].logo = hash.clone();
    k.items[0].source = "internal source".into();
    k.items.push(Item {
        id: uid(),
        name: "Brand spelling".into(),
        term: "MÂY".into(),
        ..Item::default()
    });
    s.publish(&mut k).unwrap();
    s.write_chat(&k.id, &["private chat"]).unwrap();
    s.set_pin("private project", Some(&k.pin())).unwrap();
    k.items[0].note = "unpublished text".into();
    s.save(&mut k).unwrap();
    let path = tmp.path().join("shared.json");
    s.export(&k.pin(), &path).unwrap();
    assert!(s.export(&k.pin(), &path).is_err());
    let text = fs::read_to_string(&path).unwrap();
    for private in [
        "internal source",
        "private chat",
        "private project",
        "unpublished text",
        &k.id,
    ] {
        assert!(!text.contains(private));
    }
    let imported = s.import(&path).unwrap();
    assert_ne!(imported.id, k.id);
    assert_eq!(imported.revision, 0);
    assert_eq!(imported.items[1].term, "MÂY");
    assert_eq!(
        fs::read(s.logo(&imported.id, &hash).unwrap()).unwrap(),
        bytes
    );
    let mut package: serde_json::Value = serde_json::from_str(&text).unwrap();
    package["assets"][format!("{hash}.png")] = "AAAA".into();
    files::write(&path, &package).unwrap();
    assert!(s.import(&path).is_err());
    package["items"][0]["logo"] = "../outside".into();
    files::write(&path, &package).unwrap();
    assert!(s.import(&path).is_err());
    assert_eq!(s.list().unwrap().len(), 2);
}

#[test]
fn merging_deletions_requires_review_when_the_other_side_edited() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut k = kit();
    k.items.push(kit().items.remove(0));
    s.publish(&mut k).unwrap();
    let mut local = s.fork(&k.pin(), "Variant", true).unwrap();
    local.items.remove(1);
    local.items[0].note = "Local".into();
    s.save(&mut local).unwrap();
    k.items.remove(0);
    k.items[0].note = "Parent".into();
    s.publish(&mut k).unwrap();
    let sync = s.sync(&local).unwrap();
    assert_eq!(sync.conflicts.len(), 2);
    assert_eq!(sync.next.items, local.items);
    assert_eq!(sync.resolve(&[0, 1]).unwrap().items, k.items);
}

#[cfg(target_os = "macos")]
#[test]
fn font_copies_are_independent_and_verified_after_reopening() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut k = kit();
    let hash = s
        .import_font(
            &k.id,
            Path::new("/System/Library/Fonts/Supplemental/Arial.ttf"),
        )
        .unwrap();
    k.items[0].font = hash.clone();
    s.publish(&mut k).unwrap();
    let mut independent = s.fork(&k.pin(), "Copy", false).unwrap();
    assert!(independent.base.is_none());
    fs::write(s.font(&k.id, &hash).unwrap(), b"invalid").unwrap();
    assert!(s.publish(&mut k).is_err());
    Store::new(tmp.path()).publish(&mut independent).unwrap();
}

#[test]
fn a_parent_cannot_be_reassigned_to_its_child() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut k = kit();
    s.publish(&mut k).unwrap();
    let mut child = s.fork(&k.pin(), "Variant", true).unwrap();
    s.publish(&mut child).unwrap();
    k.base = Some(child.pin());
    assert!(s.save(&mut k).is_err());
    assert_eq!(s.draft(&k.id).unwrap().base, None);
}

#[test]
fn old_brand_heads_open_without_a_parent_font_or_term() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut k = kit();
    s.save(&mut k).unwrap();
    let path = s.root.join(&k.id).join(HEAD);
    let mut record: serde_json::Value = files::read(&path).unwrap();
    let item = record["kit"]["items"][0].as_object_mut().unwrap();
    item.remove("term");
    item.remove("font");
    files::write(&path, &record).unwrap();
    assert_eq!(s.draft(&k.id).unwrap(), k);
}

#[test]
fn packages_cannot_smuggle_text_attributes_into_logo_only_reviews() {
    let mut k = kit();
    k.items[0].logo = "a".repeat(64);
    k.items[0].font = "b".repeat(64);
    assert!(k.validate().is_err());
    k.items[0].font.clear();
    k.items[0].term = "Demo".into();
    assert!(k.validate().is_err());
}
