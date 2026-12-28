use super::*;

#[test]
fn repair_or_discard() {
    let bad = edit(json!({"op":"project","fields":{"background":"red"}}));
    let r = play(vec![
        vec![bad.clone()],
        vec![edit(
            json!({"op":"project","fields":{"background":"#ff0000"}}),
        )],
    ]);
    assert!(r.results(1)[0].contains("Draft only"));
    assert_eq!(r.disk.background, "#ff0000");
    let r = play(vec![vec![bad]]);
    assert_eq!(r.log.calls.len(), 4);
    assert_eq!(r.disk.background, "#000000");
    assert!(
        r.events
            .iter()
            .any(|e| matches!(e,Event::Text(s) if s.contains("unfinished")))
    );
}

#[test]
fn broken_scene_never_written() {
    let r = play(vec![
        vec![tool(
            "edit_scene",
            json!({"op":"create","name":"sample","source":"broken"}),
        )],
        vec![tool(
            "edit_scene",
            json!({"op":"replace","name":"sample","old":"broken","new":"fn demo() {}"}),
        )],
    ]);
    assert_eq!(r.log.builds, 2);
    assert_eq!(r.log.saves, 1);
    assert!(r.results(1)[0].contains("1: broken"));
    assert!(r.results(1)[0].contains("sample.rs:1"));
    assert_eq!(&*r.disk.scenes["sample"], "fn demo() {}");
}

#[test]
fn protected_fields_and_locked_clips() {
    let mut p = sample(1);
    p.tracks[0].locked = true;
    let c = Case::new(p);
    let mut calls: Vec<_> = ["fps", "assets", "folders", "version"]
        .iter()
        .map(|field| edit(json!({"op":"project","fields":{*field:0}})))
        .collect();
    calls.push(edit(
        json!({"op":"set","id":"c0","fields":{"font":"a".repeat(64),"x":55}}),
    ));
    let r = c.play(Script::new(vec![calls]), c.request());
    assert_eq!(r.disk, c.base);
    let output = r.results(1).join(" ");
    for word in ["fixed", "locked", "font", "Card 0", "Track 1"] {
        assert!(output.contains(word), "{output}")
    }
}

fn awkward_scene() -> Project {
    use emotion_project::{Content, Prop};
    let mut project = sample(1);
    project.scenes.insert("bars".into(), "fn bars() {}".into());
    project.clips[0].content = Content::Scene {
        scene: "bars".into(),
        x: 0.,
        y: 0.,
        width: 1920.,
        height: 1080.,
        from: 0,
        source_duration: None,
        props: [
            ("sum".into(), Prop::Number(0.1 + 0.2)),
            ("small".into(), Prop::Number(1e-7)),
            (
                "large".into(),
                Prop::Number("123456.789012345678".parse().unwrap()),
            ),
            // Default serde_json reads this value back one representable step lower.
            ("ratio".into(), Prop::Number(632.0 / 7.0)),
        ]
        .into(),
    };
    project
}

#[test]
fn awkward_numbers_survive_the_initial_read_and_two_saves() {
    let case = Case::new(awkward_scene());
    let mut request = case.request();
    let original_clips = request.base.clips;
    request.base = case.base.clone();
    let model = Script::new(vec![vec![title("First")], vec![title("Second")]]);
    let report = case.play(model, request);
    assert_eq!(report.log.saves, 2, "{:?}", report.events);
    assert_eq!(report.disk.title, "Second");
    assert_eq!(report.disk.clips, original_clips);
}

#[test]
fn a_stale_base_is_detected_before_the_first_call() {
    let case = Case::new(awkward_scene());
    let mut request = case.request();
    request.base.title = "Stale".into();
    let report = case.play(Script::new(vec![vec![title("Overwrite")]]), request);
    assert_eq!(report.disk.title, "Before");
    assert!(
        matches!(report.events.last(), Some(Event::Ended(Err(Failure::Other(words)))) if words.contains("changed elsewhere"))
    );
    assert!(report.log.calls.is_empty());
}
