use super::*;

#[test]
fn history_missing_broken_or_linked() {
    let c = Case::new(Project::new("Before"));
    let mut req = c.request();
    req.session = Some("missing".into());
    let dir = req.folder.join(".cache/emotion");
    let path = dir.join("missing.json");
    let check = || {
        let mut req = c.request();
        req.session = Some("missing".into());
        let r = c.play(Script::default(), req);
        assert_eq!(r.log.opened, 0);
        assert_eq!(r.events, [Event::Ended(Err(Failure::SessionGone))])
    };
    check();
    fs::write(
        &path,
        r#"[{"role":"user","content":"ok"},{"role":"tool","content":"orphan"}]"#,
    )
    .unwrap();
    check();
    fs::write(&path, "broken").unwrap();
    check();
    #[cfg(unix)]
    {
        fs::remove_file(&path).unwrap();
        fs::write(dir.join("real"), r#"[{"role":"user","content":"hello"}]"#).unwrap();
        std::os::unix::fs::symlink(dir.join("real"), path).unwrap();
        check();
    }
}

#[test]
fn no_tools_and_picture_history() {
    let c = Case::new(sample(1));
    let mut req = c.request();
    req.tools = false;
    let r = c.play(Script::default(), req);
    assert!(r.log.calls[0].tools.is_empty());
    let r = c.play(
        Script::new(vec![vec![tool("look", json!({"frames":[0]}))]]),
        c.request(),
    );
    let history = history::load(&c.request().folder, &r.session())
        .unwrap()
        .last;
    assert!(
        history
            .iter()
            .all(|message| crate::pictures::count(message) == 0)
    );
}

#[test]
fn earlier_turns_are_stable_words_answers_and_one_record() {
    let case = Case::new(sample(1));
    let mut session = None;
    for n in 0..10 {
        let mut request = case.request();
        request.session = session;
        request.prompt = format!("<context>\nAt frame {n}.\n</context>\n\nRename to Card {n}.");
        let mut model = Script::new(vec![vec![
            tool("read_project", json!({})),
            title(&format!("Card {n}")),
        ]]);
        model.replies[0].as_mut().unwrap().message["reasoning"] = json!("private scratch");
        let report = case.play(model, request);
        session = Some(report.session());
    }
    let mut request = case.request();
    request.session = session;
    let eleven = case.play(Script::new(vec![vec![title("Eleven")]]), request);
    let prefix = &eleven.log.calls[0].messages[..21];
    let bytes = serde_json::to_vec(prefix).unwrap();
    let text = json!(&prefix[1..]).to_string();
    for unwanted in [
        "tool_calls",
        "extension",
        "reasoning",
        "Current project data",
        "At frame",
        "private scratch",
        "Saved. Length",
    ] {
        assert!(!text.contains(unwanted), "{unwanted}");
    }
    for n in 0..10 {
        assert_eq!(prefix[n * 2 + 1]["content"], format!("Rename to Card {n}."));
        let content = prefix[n * 2 + 2]["content"].as_str().unwrap();
        assert!(content.starts_with("Done\nSaved changes:\n"));
        assert!(content.ends_with(&format!("\"Card {n}\"")));
    }
    let mut request = case.request();
    request.session = Some(eleven.session());
    let twelve = case.play(Script::default(), request);
    for call in [&eleven.log.calls[1], &twelve.log.calls[0]] {
        assert_eq!(serde_json::to_vec(&call.messages[..21]).unwrap(), bytes);
    }
}

#[test]
fn history_budget_drops_whole_pairs_and_counts_discarded_turns() {
    for (context, cap, size) in [(2_000, 900, 450), (200_000, 60 * 1024, 32_000)] {
        let case = Case::new(sample(1));
        let mut session = None;
        for n in 0..4 {
            let mut request = case.request();
            request.prompt = format!("Question {n} {}", "a".repeat(size));
            request.session = session;
            let report = case.play(
                Script {
                    context: Some(context),
                    ..Script::default()
                },
                request,
            );
            session = Some(report.session());
            let messages = &report.log.calls[0].messages;
            let compact = &messages[1..messages.len() - 1];
            assert!(serde_json::to_vec(compact).unwrap().len() <= cap);
            if n >= 2 {
                assert_eq!(compact.len(), 3);
                assert_eq!(
                    compact[0]["content"],
                    format!("[{} earlier messages omitted]", n - 1)
                );
                assert!(
                    compact[1]["content"]
                        .as_str()
                        .unwrap()
                        .starts_with(&format!("Question {}", n - 1))
                );
                assert_eq!(compact[2]["content"], "Done");
            }
        }
    }
}

#[test]
fn editor_changes_appear_only_on_the_next_request_and_name_scenes() {
    let case = Case::new(sample(1));
    let first = case.play(Script::new(vec![vec![title("Spring")]]), case.request());
    let id = first.session();
    let mut changed = first.disk;
    changed.title = "Edited outside".into();
    changed.scenes.insert("bars".into(), "fn bars() {}".into());
    changed.clips[0].start += 12;
    changed.settle();
    emotion_library::save_project(&case.request().folder, &changed).unwrap();
    let mut request = case.request();
    request.session = Some(id);
    let second = case.play(Script::default(), request);
    let text = second.log.calls[0].messages.last().unwrap()["content"]
        .as_str()
        .unwrap();
    let delta = text
        .split_once("Changed in the editor")
        .unwrap()
        .1
        .split_once("Current project data")
        .unwrap()
        .0;
    for expected in ["Added scene bars", "start +12", "Spring", "Edited outside"] {
        assert!(delta.contains(expected), "{delta}");
    }
    assert!(!delta.contains("fn bars"));
    let mut request = case.request();
    request.session = Some(second.session());
    let third = case.play(Script::default(), request);
    assert!(
        !json!(third.log.calls[0].messages)
            .to_string()
            .contains("Changed in the editor")
    );
}

#[test]
fn valid_legacy_file_and_broken_current_transcript_fail_before_open() {
    let case = Case::new(sample(1));
    let first = case.play(Script::new(vec![vec![title("Spring")]]), case.request());
    let path = case
        .request()
        .folder
        .join(".cache/emotion")
        .join(format!("{}.json", first.session()));
    let mut broken: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let legacy = broken["last"].clone();
    broken["last"][2]["tool_call_id"] = json!("other");
    for bad in [legacy, broken] {
        fs::write(&path, bad.to_string()).unwrap();
        let mut request = case.request();
        request.session = Some(first.session());
        let report = case.play(Script::default(), request);
        assert_eq!(report.log.opened, 0);
        assert_eq!(report.events, [Event::Ended(Err(Failure::SessionGone))]);
    }
}

#[test]
fn high_usage_trims_a_batch_once_preserving_latest_six_and_full_disk_turn() {
    let case = Case::new(sample(30));
    let reads = (0..10)
        .map(|i| tool("read_project", json!({"offset":i})))
        .collect::<Vec<_>>();
    let mut model = Script::new(vec![reads.clone(), vec![tool("read_project", json!({}))]]);
    model.context = Some(10_000);
    for response in &mut model.replies {
        response.as_mut().unwrap().usage.input_tokens = 7_500;
    }
    let report = case.play(model, case.request());
    let first = report.results(1);
    let next = report.results(2);
    let shortened = first
        .iter()
        .take_while(|result| **result == session::OMITTED)
        .count();
    assert!((1..=4).contains(&shortened));
    assert!(first[shortened..].iter().all(|s| s.contains("Card 29")));
    assert!(first == next[..10]);
    assert_eq!(report.log.calls[2].messages[2], answer(reads).message);
    let saved = history::load(&case.request().folder, &report.session()).unwrap();
    assert_eq!(
        saved.last.iter().filter(|m| m["role"] == "tool").count(),
        11
    );
    assert!(!json!(saved.last).to_string().contains(session::OMITTED));
}

#[test]
fn captured_context_is_excluded_from_batched_words_and_recovery_prompts() {
    let case = Case::new(sample(1));
    let mut request = case.request();
    request.prompt = "<earlier_conversation>\nRecovered text\n</earlier_conversation>\n\nThe person sends 2 requests together. Do all of them.\n\n<request number=\"1\">\n<context>\nOld clip\n</context>\n\nMake it blue.\n</request>\n\n<request number=\"2\">\n<context>\nOld playhead\n</context>\n\nAdd a pause.\n</request>".into();
    let first = case.play(Script::default(), request);
    let mut next = case.request();
    next.session = Some(first.session());
    let second = case.play(Script::default(), next);
    assert_eq!(
        second.log.calls[0].messages[1]["content"],
        "Make it blue.\n\nAdd a pause."
    );
}

#[test]
fn pressure_waits_until_usage_passes_seventy_percent_and_never_omits_the_newest_six() {
    let case = Case::new(sample(1));
    let reads = (0..8)
        .map(|i| tool("read_project", json!({"ids":["c0"],"from":i})))
        .collect::<Vec<_>>();
    let mut script = Script::new(vec![reads, vec![tool("read_project", json!({}))]]);
    script.context = Some(10_000);
    for (index, response) in script.replies.iter_mut().enumerate() {
        let usage = &mut response.as_mut().unwrap().usage;
        usage.input_tokens = 7_000 - usage.output_tokens + index as u64;
    }
    let report = case.play(script, case.request());
    assert!(!report.results(1).contains(&session::OMITTED));
    assert_eq!(&report.results(2)[..3], [session::OMITTED; 3]);
    assert!(report.results(2)[3..].iter().all(|r| r.contains("Card 0")));
}

#[test]
fn only_saved_edits_and_the_visible_conclusion_are_carried_for_a_failed_repair() {
    let case = Case::new(sample(1));
    let rejected = edit(json!({"op":"project","fields":{"background":"bad"}}));
    let first = case.play(
        Script::new(vec![vec![title("Saved title")], vec![rejected]]),
        case.request(),
    );
    let mut request = case.request();
    request.session = Some(first.session());
    let second = case.play(Script::default(), request);
    let summary = second.log.calls[0].messages[2]["content"].as_str().unwrap();
    assert!(summary.contains("Saved title") && summary.contains("unfinished edits"));
    assert!(!summary.contains("bad") && !summary.contains("Done"));
}

#[test]
fn continue_repairs_tool_pairs_without_replaying_them() {
    let c = Case::new(Project::new("Before"));
    let first = c.play(
        Script::new(vec![vec![title("Saved"), title("Final")]]),
        c.request(),
    );
    let mut req = c.request();
    let id = first.session();
    let mut old = history::load(&req.folder, &id).unwrap();
    old.last.truncate(3);
    history::save(&req.folder, &id, &old).unwrap();
    assert!(history::load(&req.folder, &id).is_err());
    req.session = Some(id.clone());
    req.resume = true;
    req.base.title = "Personal change".into();
    c.lib.save(&c.id, &req.base).unwrap();
    let result = c.play(Script::default(), req);
    assert_eq!(result.session(), id);
    assert_eq!(result.log.calls.len(), 1);
    assert_eq!(result.log.saves, 0);
    let msgs = &result.log.calls[0].messages;
    assert_eq!(msgs.iter().filter(|m| m["role"] == "tool").count(), 2);
    assert!(msgs.iter().any(|m| {
        m["content"]
            .as_str()
            .is_some_and(|s| s.contains("Result unknown"))
    }));
    let prompt = msgs.last().unwrap()["content"].as_str().unwrap();
    assert!(prompt.contains("Personal change") && prompt.contains("Changed in the editor"));
    assert_eq!(result.disk.title, "Personal change");
}

#[test]
fn continued_changes_reach_the_following_request() {
    let c = Case::new(Project::new("Before"));
    let mut a = answer(vec![title("First half")]);
    a.turn.used_credits = 100;
    let first = c.play(
        Script {
            replies: vec![Ok(a)].into(),
            ..Default::default()
        },
        c.request(),
    );
    assert!(first.log.interrupted);
    let mut r = c.request();
    r.session = Some(first.session());
    r.resume = true;
    let second = c.play(Script::new(vec![vec![title("Second half")]]), r);
    let mut r = c.request();
    r.session = Some(second.session());
    let last = c.play(Script::default(), r);
    let context = last.log.calls[0].messages[2]["content"].as_str().unwrap();
    assert!(
        context.contains("First half") && context.contains("Second half"),
        "{context}"
    );
}
