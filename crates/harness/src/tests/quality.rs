use super::*;

/// Seven tool answers and a final reply. Same prompts and fixtures on both sides
/// of the history change. UUIDs vary but their byte length is constant.
#[test]
fn request_sizes() {
    for n in [2, 600] {
        let case = Case::new(sample(n));
        let mut first = case.request();
        first.prompt = "Move every card one second later.".into();
        let shift = edit(json!({"op":"shift","from":0,"by":30}));
        let mut actions = vec![vec![shift]];
        for args in [
            json!({"ids":["c0"]}),
            json!({"ids":["c1"]}),
            json!({"part":"assets"}),
            json!({"part":"cover"}),
            json!({"part":"groups"}),
            json!({}),
        ] {
            actions.push(vec![tool("read_project", args)]);
        }
        let report = case.play(Script::new(actions), first);
        assert_eq!(report.log.calls.len(), 8);
        assert_eq!(report.disk.clips[0].start, 30);
        let mut next = case.request();
        next.prompt = "How long is it now?".into();
        next.session = Some(report.session());
        let second = case.play(Script::default(), next);
        let call = &second.log.calls[0];
        let fixed = Call {
            messages: call.messages[..1].to_vec(),
            tools: call.tools.clone(),
            tool_choice: Choice::Auto,
        };
        let fixed_bytes = serde_json::to_vec(&fixed).unwrap().len();
        let request_bytes = serde_json::to_vec(call).unwrap().len();
        let result = report.results(1)[0];
        println!(
            "{n} clips, fixed {fixed_bytes}, second request {request_bytes}, shift {} bytes: {:.160}",
            result.len(),
            result
        );
        assert!(fixed_bytes <= 13_000);
        assert!(request_bytes < if n == 2 { 16_541 } else { 115_462 });
        assert!(result.len() < 128);
        assert_eq!(result.matches("Length").count(), 1);
        if let Some(dir) = std::env::var_os("HARNESS_EXAMPLES") {
            let path = PathBuf::from(dir);
            for (name, request) in [
                ("first", &report.log.calls[0]),
                ("results", &report.log.calls[7]),
                ("second", call),
            ] {
                fs::write(
                    path.join(format!("{n}-{name}.json")),
                    serde_json::to_vec(request).unwrap(),
                )
                .unwrap();
            }
            fs::write(path.join(format!("{n}-shift.txt")), result).unwrap();
        }
        assert!(result.contains(&format!("start +30 on {n} clips, c0 to c{}", n - 1)));
    }
}

#[test]
fn repeated_content_changes_name_only_the_affected_field_and_every_new_id() {
    let case = Case::new(sample(3));
    let report = case.play(Script::new(vec![vec![tool("edit_project", json!({"edits":[
        {"op":"set","ids":["c0","c1","c2"],"fields":{"size":80}},
        {"op":"add","kind":"track","fields":{"name":"Words"}},
        {"op":"copy","id":"c1","fields":{"start":90}},
        {"op":"copy","id":"c2","fields":{"start":120}},
        {"op":"add","kind":"layer","fields":{"content":{"Glow":{"x":0,"y":0,"color":"#ffffff","radius":1}}}}
    ]}))]]),case.request());
    assert_eq!(report.log.saves, 1, "{:?}", report.results(1));
    let result = report.results(1)[0];
    assert_eq!(result.matches("content.Text.size").count(), 1);
    assert!(result.contains("on 3 clips, c0 to c2"));
    assert!(!result.contains("fill") && !result.contains("Line 1"));
    for id in report.disk.clips[3..].iter().map(|c| &c.id).chain([
        &report.disk.tracks[1].id,
        &report.disk.cover.as_ref().unwrap().layers[0].id,
    ]) {
        assert!(result.contains(id), "{result}");
    }
}

#[test]
fn editor_summary_is_bounded_and_prioritizes_scene_names() {
    let mut before = sample(60);
    before.scenes.insert("gone".into(), "fn old() {}".into());
    before.scenes.insert("hero".into(), "fn hero() {}".into());
    let mut after = before.clone();
    after.scenes.remove("gone");
    after.scenes.insert("hero".into(), "fn hero() { }".into());
    for (i, clip) in after.clips.iter_mut().enumerate() {
        clip.label = format!("Shot {i} {}", "✨".repeat(50));
    }
    let record = changes::summary(&before, &after);
    assert!(record.len() <= 2048 && record.contains("omitted"));
    assert!(record.contains("Removed scene gone") && record.contains("Changed scene hero"));
    assert!(!record.contains("fn hero"));
}

#[test]
fn script_is_offered_only_on_supported_systems_and_only_with_tools() {
    for vision in [true, false] {
        assert_eq!(
            tools::catalog(vision).iter().any(|t| t.name == "script"),
            cfg!(not(windows))
        );
    }
    assert_eq!(rules().contains("Use script"), cfg!(not(windows)));
    let case = Case::new(sample(1));
    let mut request = case.request();
    request.tools = false;
    let report = case.play(Script::default(), request);
    assert!(report.log.calls[0].tools.is_empty());
    assert!(
        !report.log.calls[0].messages[0]["content"]
            .as_str()
            .unwrap()
            .contains("Use script")
    );
}

#[test]
fn analysis_is_small_and_works_without_vision() {
    let catalog = crate::tools::catalog(false);
    let analysis = catalog.iter().find(|t| t.name == "analyze_media").unwrap();
    let bytes = serde_json::to_vec(&analysis.definition).unwrap().len() + 1;
    assert!(bytes <= 600, "{bytes} bytes");
    let case = Case::new(sample(2));
    let request = tool("analyze_media", json!({"id":"example","what":["cuts"]}));
    let report = case.play(Script::new(vec![vec![request]]), case.request());
    assert!(report.results(1)[0].contains("Media analysis unavailable."));
    assert_eq!(report.log.saves, 0);
}
