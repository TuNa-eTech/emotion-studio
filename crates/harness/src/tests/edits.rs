use super::*;
use proptest::prelude::*;

#[test]
fn atomic_edits_and_defaults() {
    let mut p = sample(1);
    let before = p.clone();
    let typo = json!({"edits":[
        {"op":"set","id":"c0","fields":{"x":1}},
        {"op":"set","id":"c0","fields":{"texxt":"oops"}}
    ]});
    let error = edit::edit(&mut p, &typo).unwrap_err();
    assert!(error.contains("text"));
    assert_eq!(before, p);

    let edits = json!({"edits":[
        {"op":"add","kind":"track","fields":{"name":"Words"},"position":0},
        {"op":"copy","id":"c0","fields":{"start":30,"text":"two"}},
        {"op":"shift","from":30,"by":10},
        {"op":"set","ids":["c0","clip-1"],"fields":{"size":80}},
        {"op":"cover","fields":{"frame":0}},
        {"op":"add","kind":"layer","fields":{"content":{
            "Glow":{"color":"#000000","radius":10,"x":0,"y":0}
        }}},
        {"op":"post","fields":{"title":"Words"}}
    ]});
    edit::edit(&mut p, &edits).unwrap();
    assert_eq!(p.duration, 70);
    assert_eq!(p.tracks[0].name, "Words");
    assert_eq!(p.cover.as_ref().unwrap().layers.len(), 1);
    assert!(p.review(&before).is_empty());
    assert!(edit::edit(&mut p, &json!({"edits":[{"op":"remove","id":"track-1"}]})).is_err());
    edit::edit(&mut p, &json!({"edits":[{"op":"remove","id":"clip-1"}]})).unwrap();
    assert_eq!(p.duration, 30);
    p.assets.push(emotion_project::Asset {
        id: "voice".into(),
        name: "Voice".into(),
        file: "voice.wav".into(),
        media: emotion_project::Media::Audio { frames: 42 },
    });
    edit::edit(
        &mut p,
        &json!({"edits":[{"op":"add","kind":"clip","fields":{"asset":"voice","start":30}}]}),
    )
    .unwrap();
    assert_eq!(p.clips[1].duration, 42);
    let content = p.assets[0].content(p.size.pixels()).unwrap();
    assert_eq!(p.clips[1].content, content);
}

#[test]
fn a_text_style_changes_field_by_field() {
    let mut p = sample(1);
    let before = p.clone();
    let mut style = |to: Value| {
        let edits = json!({"edits":[{"op":"set","id":"c0","fields":{"style":to}}]});
        edit::edit(&mut p, &edits)?;
        Ok::<_, String>(json!(p.clips[0].content)["Text"]["style"].clone())
    };
    let outline = json!({"color":"#000000","width":0.05});
    style(json!({"width":900,"spacing":0,"outline":outline})).unwrap();
    // The rest stays, also inside the outline.
    let mixed = style(json!({"align":"Left","outline":{"color":"#ffffff"}})).unwrap();
    assert_eq!(mixed["align"], "Left");
    assert_eq!(mixed["width"], 900.0);
    assert_eq!(mixed["outline"]["color"], "#ffffff");
    assert!(mixed["outline"]["width"].is_number() && mixed.get("spacing").is_none());
    // A null takes something away, whether it is there or not.
    let less = style(json!({"outline":null,"shadow":null})).unwrap();
    assert_eq!(less, json!({"width":900.0,"align":"Left"}));
    let error = style(json!({"letterSpacing":1})).unwrap_err();
    assert!(
        error.contains("letterSpacing") && error.contains("spacing"),
        "{error}"
    );
    assert!(style(Value::Null).unwrap().is_null());
    assert_eq!(p, before);

    let wrong = json!({"edits":[{"op":"set","id":"c0","fields":{"style":{"line":40}}}]});
    edit::edit(&mut p, &wrong).unwrap();
    assert!(p.review(&before)[0].to_string().contains("style.line"));
}

#[test]
fn scene_ranges_whitespace_and_duplicate_matches() {
    let mut p = sample(1);
    scene::edit(
        &mut p,
        &json!({"op":"create","name":"demo","source":"fn demo() {\n a(); a();\n}"}),
    )
    .unwrap();
    assert_eq!(
        scene::read(&p, &json!({"name":"demo","from":2,"to":2})).unwrap(),
        "2:  a(); a();"
    );
    let mut patch = json!({"op":"replace","name":"demo","old":"a( );","new":"b();"});
    assert!(scene::edit(&mut p, &patch).is_err());
    patch["all"] = json!(true);
    scene::edit(&mut p, &patch).unwrap();
    assert!(p.scenes["demo"].contains("b(); b();"));
    scene::edit(&mut p, &json!({"op":"delete","name":"demo"})).unwrap();
    assert!(p.scenes.is_empty())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn edits_on_disk_remain_reviewable(
        start in -80i32..120,
        duration in -5i32..100,
        field in prop_oneof![Just("start"), Just("duration"), Just("x"), Just("wrong")],
    ) {
        let case = Case::new(sample(2));
        let change = edit(json!({"op":"set","id":"c0","fields":{field:start,"duration":duration}}));
        let report = case.play(Script::new(vec![vec![change]]), case.request());
        prop_assert!(report.disk.check().is_ok() && report.disk.review(&case.base).is_empty());
        prop_assert!(matches!(report.events.last(), Some(Event::Ended(Ok(())))));
    }
}

#[test]
fn shared_layer_and_clip_id_needs_a_kind() {
    let mut p = sample(1);
    let content = p.clips[0].content.clone();
    p.cover = Some(emotion_project::Cover {
        layers: vec![emotion_project::Layer {
            id: "c0".into(),
            content: content.clone(),
        }],
        ..Default::default()
    });
    let mut args = json!({"edits":[{"op":"set","id":"c0","fields":{"text":"cover"}}]});
    assert!(edit::edit(&mut p, &args).unwrap_err().contains("Ambiguous"));
    args["edits"][0]["kind"] = json!("layer");
    edit::edit(&mut p, &args).unwrap();
    assert_eq!(p.clips[0].content, content);
    assert_ne!(p.cover.unwrap().layers[0].content, content);
}

#[test]
fn removing_clips_or_tracks_keeps_live_groups_and_dissolves_singletons() {
    let mut project = sample(5);
    project.groups = vec![
        vec!["c0".into(), "c1".into(), "c2".into()],
        vec!["c3".into(), "c4".into()],
    ];
    project.tracks.push(emotion_project::Track {
        id: "cutaways".into(),
        ..Default::default()
    });
    project.clips[3].track = "cutaways".into();
    let case = Case::new(project);
    let model = Script::new(vec![vec![tool(
        "edit_project",
        json!({"edits":[
            {"op":"remove","id":"c1"},
            {"op":"remove","id":"cutaways","with_clips":true}
        ]}),
    )]]);
    let report = case.play(model, case.request());
    assert_eq!(report.disk.groups, [vec!["c0", "c2"]]);
    assert_eq!(report.log.saves, 1);
    assert_eq!(report.log.calls.len(), 2);
}

#[test]
fn list_error_identifies_the_failed_entry_and_rolls_back_every_edit() {
    for fields in [json!({"texxt":"wrong"}), json!({"duration":"wrong"})] {
        let mut project = sample(2);
        project.clips[1].id = "title-1".into();
        let original = project.clone();
        let error = edit::edit(
            &mut project,
            &json!({"edits":[
                {"op":"set","id":"c0","fields":{"x":25}},
                {"op":"project","fields":{"title":"Edited"}},
                {"op":"set","id":"title-1","fields":fields}
            ]}),
        )
        .unwrap_err();
        assert_eq!(project, original);
        assert!(error.starts_with("Edit 3 (set title-1):"), "{error}");
        assert!(
            error.contains("Nothing in this list was applied"),
            "{error}"
        );
    }
}

#[test]
fn each_invocation_reports_whether_it_edited_the_draft() {
    use tools::Output;
    let mut project = sample(1);
    let change = json!({"edits":[{"op":"project","fields":{"title":"Spring"}}]});
    assert!(matches!(
        edit::edit(&mut project, &change),
        Ok(Output::Edited(_))
    ));
    assert!(matches!(
        edit::edit(&mut project, &change),
        Ok(Output::Reply(_))
    ));
    let create = json!({"op":"create","name":"card","source":"fn card() {}"});
    assert!(matches!(
        scene::edit(&mut project, &create),
        Ok(Output::Edited(_))
    ));
    let same = json!({"op":"replace","name":"card","old":"card","new":"card"});
    assert!(matches!(
        scene::edit(&mut project, &same),
        Ok(Output::Reply(_))
    ));
}
