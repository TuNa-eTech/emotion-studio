use super::*;

fn caption(text: &str) -> Value {
    edit(json!({"op":"set","id":"c0","fields":{"text":text}}))
}

fn look() -> Value {
    tool("look", json!({"frames":[5]}))
}

#[test]
fn look_saves_preceding_edits_then_later_edits_save_once() {
    let case = Case::new(sample(1));
    let report = case.play(
        Script::new(vec![vec![
            caption("First"),
            title("New title"),
            look(),
            caption("Second"),
            title("Final title"),
        ]]),
        case.request(),
    );
    assert_eq!(report.log.builds, 2);
    assert_eq!(report.log.saves, 2);
    assert_eq!(report.log.stills.len(), 1);
    let (shown, frame, saves) = &report.log.stills[0];
    assert_eq!((*frame, *saves), (Some(5), 1));
    assert_eq!(shown.title, "New title");
    assert_eq!(json!(shown.clips[0])["content"]["Text"]["text"], "First");
    assert_eq!(report.disk.title, "Final title");
    assert_eq!(
        json!(report.disk.clips[0])["content"]["Text"]["text"],
        "Second"
    );
    let results = report.results(1);
    assert_eq!(results.len(), 5);
    assert!(results[2].contains("current draft"));
    assert_eq!(
        report.log.calls[1].messages.last().unwrap()["content"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn look_after_scene_edits_uses_only_a_compiled_version() {
    let case = Case::new(sample(1));
    let report = case.play(
        Script::new(vec![vec![
            tool(
                "edit_scene",
                json!({"op":"create","name":"sample","source":"broken"}),
            ),
            look(),
            tool(
                "edit_scene",
                json!({"op":"replace","name":"sample","old":"broken","new":"fn demo() {}"}),
            ),
            look(),
        ]]),
        case.request(),
    );
    let results = report.results(1);
    assert!(results[0].contains("Draft only"));
    assert!(results[1].contains("last good version"));
    assert!(results[2].contains("Saved"));
    assert!(results[3].contains("current draft"));
    assert_eq!(report.log.stills.len(), 2);
    assert!(report.log.stills[0].0.scenes.is_empty());
    assert_eq!(report.log.stills[1].0, report.disk);
    assert_eq!(report.log.saves, 1);
}

#[test]
fn changed_moments_follow_results_at_most_twice_and_never_repeat_a_frame() {
    let case = Case::new(sample(3));
    let report = case.play(
        Script::new(vec![
            vec![edit(json!({"op":"shift","from":0,"by":30}))],
            vec![caption("Next")],
            vec![caption("Final")],
        ]),
        case.request(),
    );
    let frames = report
        .log
        .stills
        .iter()
        .map(|s| s.1.unwrap())
        .collect::<Vec<_>>();
    assert_eq!(frames, [45, 30, 75, 45]);
    assert_eq!(report.log.stills[0].2, 1);
    assert_eq!(report.log.stills[3].2, 2);
    assert_eq!(report.log.saves, 3);
    let messages = &report.log.calls[1].messages;
    assert_eq!(messages[3]["role"], "tool");
    assert_eq!(messages[4]["role"], "user");
    assert_eq!(
        messages[4]["content"][0]["text"],
        "45f 0:01.5, saved changes"
    );
    assert_eq!(crate::pictures::count(&messages[4]), 3);
    let steps = report
        .events
        .iter()
        .filter(|e| matches!(e,Event::Started(s) if s.what=="View the changes"))
        .count();
    assert_eq!(steps, 2);
    let saved = history::load(&case.request().folder, &report.session()).unwrap();
    assert!(!json!(saved.last).to_string().contains("image_url"));

    let case = Case::new(sample(1));
    let report = case.play(
        Script::new(vec![vec![edit(
            json!({"op":"set","id":"c0","fields":{"duration":1,"start":15}}),
        )]]),
        case.request(),
    );
    assert_eq!(report.log.stills.len(), 1);
    assert_eq!(report.log.stills[0].1, Some(15));
}

#[test]
fn only_visible_edits_trigger_pictures() {
    let mut video = sample(1);
    video.assets.push(emotion_project::Asset {
        id: "movie".into(),
        name: "Movie".into(),
        file: "movie.mp4".into(),
        media: emotion_project::Media::Video {
            width: 1920,
            height: 1080,
            frames: 60,
            sound: true,
            turn: 0,
        },
    });
    video.clips[0].content = video.assets[0].content(video.size.pixels()).unwrap();
    let mut hidden = sample(1);
    hidden.tracks[0].hidden = true;
    for (project, change) in [
        (
            video,
            edit(json!({"op":"set","id":"c0","fields":{"volume":0.5}})),
        ),
        (hidden, caption("Hidden")),
        (sample(1), title("Project name")),
        (
            sample(1),
            edit(json!({"op":"set","id":"c0","fields":{"label":"Other"}})),
        ),
        (
            sample(1),
            edit(json!({"op":"post","fields":{"description":"Social copy"}})),
        ),
    ] {
        let case = Case::new(project);
        let report = case.play(Script::new(vec![vec![change]]), case.request());
        assert_eq!(report.log.saves, 1, "{:?}", report.results(1));
        assert!(report.log.stills.is_empty());
    }
}

#[test]
fn previews_are_optional_for_slow_or_failed_drawing_and_disabled_without_vision() {
    for (mode, no_vision) in [
        (Mode::Normal, true),
        (Mode::SlowPicture, false),
        (Mode::PictureError, false),
    ] {
        let case = Case::new(sample(1));
        let mut request = case.request();
        request.limits.now = billing::now;
        let mut model = Script::new(vec![vec![caption("Edited")]]);
        model.no_vision = no_vision;
        model.mode = mode;
        let report = case.play(model, request);
        assert_eq!(report.log.stills.len(), usize::from(!no_vision));
        assert_eq!(report.log.saves, 1);
        assert!(report.results(1)[0].contains("Saved"));
        assert!(!json!(report.log.calls[1]).to_string().contains("image_url"));
        assert_eq!(report.events.last(), Some(&Event::Ended(Ok(()))));
    }
}

#[test]
fn changing_a_used_scene_or_cover_gets_a_preview() {
    let mut project = sample(1);
    project.scenes.insert("bars".into(), "fn bars() {}".into());
    project.clips[0].content = serde_json::from_value(
        json!({"Scene":{"scene":"bars","x":0,"y":0,"width":1920,"height":1080}}),
    )
    .unwrap();
    let case = Case::new(project);
    let report = case.play(
        Script::new(vec![
            vec![tool(
                "edit_scene",
                json!({"name":"bars","op":"replace","old":"fn bars() {}","new":"fn bars() { }"}),
            )],
            vec![edit(json!({"op":"cover","fields":{"frame":5}}))],
        ]),
        case.request(),
    );
    assert_eq!(
        report.log.stills.iter().map(|s| s.1).collect::<Vec<_>>(),
        [Some(15), None]
    );
}

#[test]
fn drawing_time_is_shared_between_batches() {
    let case = Case::new(sample(3));
    let mut model = Script::new(vec![
        vec![caption("Changed")],
        vec![edit(json!({"op":"shift","from":0,"by":15}))],
    ]);
    model.mode = Mode::TimedPictures;
    let mut request = case.request();
    request.limits.now = billing::now;
    let report = case.play(model, request);
    assert_eq!(report.log.saves, 2);
    assert_eq!(report.log.stills.len(), 2);
    for call in &report.log.calls[1..] {
        assert_eq!(
            call.messages
                .iter()
                .map(crate::pictures::count)
                .sum::<usize>(),
            1
        );
    }
}
