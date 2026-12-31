use super::*;

#[test]
fn clear_request_and_cached_prefix() {
    let c = Case::new(Project::new("Before"));
    let t = title("Spring");
    let r = c.play(Script::new(vec![vec![t.clone()]]), c.request());
    assert_eq!(r.disk.title, "Spring");
    assert_eq!(r.log.calls.len(), 2);
    assert_eq!(r.log.builds, 1);
    assert_eq!(r.log.saves, 1);
    assert!(r.results(1)[0].contains("Saved"));
    assert!(matches!(
        r.events.as_slice(),
        [
            Event::Session(_),
            Event::Started(_),
            Event::Finished { .. },
            Event::Context { .. },
            Event::Started(_),
            Event::Finished { .. },
            Event::Text(_),
            Event::Context { .. },
            Event::Ended(Ok(()))
        ]
    ));
    let saved = history::load(&c.request().folder, &r.session()).unwrap();
    let mut next = c.request();
    next.session = Some(r.session());
    let second = c.play(Script::default(), next);
    let a = &r.log.calls[0];
    let b = &r.log.calls[1];
    let d = &second.log.calls[0];
    assert!(b.messages.starts_with(&a.messages));
    assert_eq!(b.messages[2], answer(vec![t]).message);
    assert_eq!(saved.last[1], b.messages[2]);
    assert_eq!(a.messages[0], d.messages[0]);
    assert_eq!(d.messages[1]["content"], c.request().prompt);
    assert!(
        d.messages[2]["content"]
            .as_str()
            .unwrap()
            .contains("Spring")
    );
    assert!(d.messages[2].get("tool_calls").is_none());
    assert_eq!(
        serde_json::to_vec(&a.tools).unwrap(),
        serde_json::to_vec(&d.tools).unwrap()
    );
    assert!(
        a.messages[1]["content"]
            .as_str()
            .unwrap()
            .contains("Before")
    );
}

#[test]
fn mixed_batch_and_look() {
    let r = play(vec![
        vec![
            title("First"),
            tool("read_project", json!({})),
            title("Last"),
        ],
        vec![tool("look", json!({"frames":[0,1]}))],
    ]);
    assert_eq!(r.log.builds, 1);
    assert_eq!(r.log.saves, 1);
    assert_eq!(r.disk.title, "Last");
    assert_eq!(r.results(1).len(), 3);
    assert!(r.results(1)[1].contains("First"));
    assert_eq!(
        r.log.calls[2].messages.last().unwrap()["content"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
}

#[test]
fn questions_stop_panic_and_concurrent_changes() {
    assert_eq!(play(vec![vec![ask()]]).results(1), ["One"]);
    for mode in [
        Mode::Wait,
        Mode::Between,
        Mode::Compile,
        Mode::Panic,
        Mode::AddAsset,
        Mode::Conflict,
        Mode::Refuse,
    ] {
        let c = Case::new(Project::new("Before"));
        let mut s = Script::new(vec![vec![title("Spring"), ask(), title("Spring")]]);
        let expected = match mode {
            Mode::Conflict => "Outside",
            Mode::AddAsset => "Spring",
            _ => "Before",
        };
        let asset = mode == Mode::AddAsset;
        let failed = matches!(mode, Mode::Panic | Mode::Conflict | Mode::Refuse);
        s.mode = mode;
        let r = c.play(s, c.request());
        assert_eq!(r.disk.title, expected);
        assert_eq!(r.disk.assets.len(), usize::from(asset));
        if failed {
            assert!(matches!(
                r.events.last(),
                Some(Event::Ended(Err(Failure::Other(_))))
            ))
        }
    }
}

#[test]
fn a_replaced_project_receives_neither_edits_nor_session_history() {
    for mode in [Mode::ReplaceAndStop, Mode::ReplaceFolder] {
        let case = Case::new(Project::new("Before"));
        let request = case.request();
        let folder = request.folder.clone();
        let mut model = Script::new(vec![vec![title("Spring")]]);
        model.mode = mode;
        let report = case.play(model, request);
        assert_eq!(report.disk.title, "Before");
        assert_eq!(report.log.saves, 0);
        assert!(!folder.join(".cache").exists());
        assert!(matches!(report.events.last(), Some(Event::Ended(Err(_)))));
    }
}

#[test]
fn limits() {
    let r = play(vec![vec![tool("read_project", json!({}))]; 8]);
    assert_eq!(r.log.calls.len(), 4);
    assert!(r.results(3)[2].contains("Repeated"));
    let r = play(
        (0..45)
            .map(|i| vec![tool("read_project", json!({"offset":i}))])
            .collect(),
    );
    assert_eq!(r.log.calls.len(), 40);
    let c = Case::new(Project::new("Before"));
    let mut req = c.request();
    thread_local! {static START: std::cell::Cell<Option<Instant>>=const {std::cell::Cell::new(None)}}
    req.limits.now = || {
        START.with(|cell| match cell.get() {
            Some(now) => now + Duration::from_secs(900),
            None => {
                let now = Instant::now();
                cell.set(Some(now));
                now
            }
        })
    };
    let timeout = c.play(Script::default(), req);
    assert!(timeout.log.calls.is_empty());
    assert!(timeout.log.interrupted);
    let mut next = c.request();
    next.resume = true;
    next.session = Some(timeout.session());
    let resumed = c.play(Script::default(), next);
    assert_eq!(resumed.session(), timeout.session());
    assert_eq!(resumed.log.calls.len(), 1);
    let mut a = answer(vec![title("Spring")]);
    a.turn.used_credits = 100;
    let r = c.play(
        Script {
            replies: vec![Ok(a)].into(),
            ..Script::default()
        },
        c.request(),
    );
    assert_eq!(r.disk.title, "Spring");
    assert_eq!(r.log.calls.len(), 1);
}

#[test]
fn length_broken_arguments_and_guide_limit() {
    let c = Case::new(Project::new("Before"));
    let mut bad = title("No");
    bad["function"]["arguments"] = json!("{");
    let mut a = answer(vec![title("No")]);
    a.finish = Finish::Length;
    let mut s = Script::new(vec![vec![
        bad,
        tool("unknown", json!({})),
        tool("guide", json!({"topic":"api"})),
    ]]);
    s.replies.push_front(Ok(a));
    let mut req = c.request();
    req.limits.result_bytes = 256;
    let r = c.play(s, req);
    assert_eq!(r.disk.title, "Before");
    let results = r.results(2);
    assert_eq!(results.len(), 4);
    assert!(
        results[1].contains("JSON")
            && results[2].contains("Unknown tool")
            && results[3].contains("omitted")
    );
    assert!(results.iter().all(|s| s.len() <= 256));
}

#[test]
fn definitions_rules_and_examples() {
    let text = rules();
    assert!(!text.contains("studio "));
    assert!((1000..=1800).contains(&text.split_whitespace().count()));
    assert!(
        text.contains("Write for someone who edits videos")
            && text.contains("Preserve optional Text.font")
    );
    assert!(!tools::catalog(false).iter().any(|t| t.name == "look"));
    for n in [2, 600] {
        let c = Case::new(sample(n));
        let mut req = c.request();
        req.prompt = "Change the first card to Spring.".into();
        let r = c.play(
            Script::new(vec![vec![edit(
                json!({"op":"set","id":"c0","fields":{"text":"Spring"}}),
            )]]),
            req,
        );
        let call = &r.log.calls[0];
        let snapshot = call.messages[1]["content"].as_str().unwrap();
        assert!(snapshot.len() < 24700);
        assert_eq!(snapshot.contains("motion"), n == 2);
        if n > 30 {
            assert!(snapshot.contains("omitted"))
        }
        let fixed = Call {
            messages: call.messages[..1].to_vec(),
            tools: call.tools.clone(),
            tool_choice: Choice::Auto,
        };
        if let Some(dir) = std::env::var_os("HARNESS_EXAMPLES") {
            let path = PathBuf::from(dir);
            fs::write(
                path.join(format!("{n}.json")),
                serde_json::to_vec_pretty(&r.log.calls[1]).unwrap(),
            )
            .unwrap();
            fs::write(path.join("fixed.json"), serde_json::to_vec(&fixed).unwrap()).unwrap();
            fs::write(path.join("system.md"), &text).unwrap();
        }
    }
}

#[test]
fn unchanged_project_skips_save_and_warning_sent_once() {
    let c = Case::new(Project::new("Before"));
    let mut s = Script::new(vec![vec![title("Before")], vec![title("Before")]]);
    for a in &mut s.replies {
        a.as_mut().unwrap().turn.used_credits = 80
    }
    let r = c.play(s, c.request());
    assert_eq!(r.log.saves, 0);
    assert_eq!(r.log.builds, 0);
    assert_eq!(
        r.log.calls[2]
            .messages
            .iter()
            .filter(|m| m["content"]
                .as_str()
                .is_some_and(|s| s.starts_with("The budget")))
            .count(),
        1
    );
}
