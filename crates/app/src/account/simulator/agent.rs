use super::*;
pub(super) fn answer(
    mode: &str,
    method: &str,
    route: &str,
    data: Value,
    log: &mut Log,
) -> Option<Response> {
    let reply =
        |status, body: Value| Some((status, "application/json", body.to_string().into_bytes()));
    let mut turn = json!({"id":CHECKOUT,"status":"open","model":"emotion-1","feature":"chat","ceilingCredits":40000,"heldCredits":40000,"usedCredits":0,"calls":0,"estimated":false,"createdAt":"","expiresAt":""});
    if route == "/agent/models" {
        if matches!(mode, "emotion-offline" | "emotion-restart") {
            return None;
        }
        let status = match mode {
            "emotion-free" => "plan_required",
            "emotion-paused" => "paused",
            "emotion-disabled" => "trial_disabled",
            _ => "ready",
        };
        let quota = if mode == "emotion-spent" || (mode == "emotion-one" && !log.opens.is_empty()) {
            json!({"kind":"chat","used":20,"held":0,"limit":20,"resetsAt":"2027-01-01T00:00:00Z"})
        } else {
            Value::Null
        };
        return reply(
            200,
            json!({"status":status,"quota":quota,"models":[{"id":"emotion-1","name":"Emotion 1","isDefault":true,"vision":true,"contextTokens":200000,"maxOutputTokens":16000,"efforts":["low","medium","high"],"defaultEffort":"medium","ceilingCredits":40000}]}),
        );
    }
    if route == "/agent/turns" {
        log.opens.push(data["requestKey"].as_str()?.into());
        #[cfg(test)]
        log.features.push(data["feature"].as_str()?.into());
        if mode == "emotion-one" && log.opens.len() > 1 {
            return reply(
                429,
                json!({"error":{"code":"trial_quota_exhausted","message":"used","limit":20,"resetsAt":"2027-01-01"}}),
            );
        }
        if (mode == "emotion-unknown" && log.opens.len() == 1)
            || (mode == "emotion-twice" && log.opens.len() <= 2)
        {
            return None;
        }
        if let Some(code) = mode.strip_prefix("refuse-") {
            let status = match code {
                "insufficient_credit" => 402,
                "trial_disabled" | "plan_required" => 403,
                "request_key_conflict" => 409,
                "unsupported_options" => 422,
                "service_paused" => 503,
                _ => 429,
            };
            return reply(
                status,
                json!({"error":{"code":code,"message":"private content","requiredCredits":8000,"availableCredits":1200,"limit":20,"resetsAt":"2027-01-01"}}),
            );
        }
        return reply(200, turn);
    }
    if route.ends_with("/finish") {
        log.finishes += 1;
        if matches!(mode, "emotion-restart" | "emotion-cut") {
            return None;
        }
        if (mode == "emotion-closing" && log.finishes == 1)
            || (mode == "emotion-violation" && log.finishes <= 2)
        {
            turn["status"] = "closing".into()
        } else {
            turn["status"] = "settled".into();
            turn["chargedCredits"] = 1240.into();
        }
        return reply(200, turn);
    }
    if method == "GET" {
        return reply(
            200,
            json!({"turn":turn,"status":"done","billed":true,"key":route.rsplit('/').next()?}),
        );
    }
    log.calls += 1;
    #[cfg(test)]
    log.call_keys.push(route.rsplit('/').next()?.into());
    if mode == "emotion-busy" && log.calls == 1 {
        let error = json!({"error":{"code":"provider_busy","message":"Busy","retryAfterMs":1},"billed":false,"turn":turn});
        return Some((
            200,
            "text/event-stream",
            format!("event: error\ndata: {error}\n\n").into_bytes(),
        ));
    }
    if mode == "emotion-budget" && log.calls == 2 {
        return reply(
            402,
            json!({"error":{"code":"turn_budget_exhausted","message":"Budget used"}}),
        );
    }

    if mode == "emotion-lost" || (mode == "emotion-resume" && log.opens.len() == 1) {
        return None;
    }
    let messages = data["messages"].as_array()?;
    #[cfg(test)]
    if mode == "emotion-ability" && log.calls == 1 {
        println!(
            "fixed bytes {}",
            serde_json::to_vec(
                &json!({"messages":[messages[0]],"tools":data["tools"],"toolChoice":"auto"})
            )
            .unwrap()
            .len()
        );
    }
    if data["toolChoice"] == "none" && mode != "emotion-violation" {
        #[cfg(test)]
        log.writing.push(data.clone());
        let payload: Value = serde_json::from_str(messages[1]["content"].as_str()?).ok()?;
        let answer = if mode == "emotion-plain" {
            "A complete answer."
        } else if payload.get("profile").is_some() {
            "Cooking cue.\n```dna\n{\"proposals\":[{\"changes\":[{\"op\":\"put\",\"group\":\"Cooking cues\",\"instruction\":\"Show the thickness.\"}]}]}\n```"
        } else {
            "Caption suggestion.\n```brand\n{\"changes\":[{\"name\":\"Sky\",\"color\":\"#abcdef\"}]}\n```"
        };
        let done = json!({"turn":turn,"message":{"role":"assistant","content":answer},"finish":if mode=="emotion-length"{"length"}else{"stop"},"usage":{"inputTokens":120,"outputTokens":10,"cachedTokens":0,"estimated":false}});
        return Some((
            200,
            "text/event-stream",
            format!("event: done\ndata: {done}\n\n").into_bytes(),
        ));
    }
    let first = messages
        .iter()
        .enumerate()
        .rev()
        .find(|(i, m)| {
            m["role"] == "tool"
                || (m["role"] == "user"
                    && (m["content"].is_string() || *i == 0 || messages[i - 1]["role"] != "tool"))
        })
        .is_some_and(|(_, m)| m["role"] == "user");
    let (name, args) = if mode == "emotion-broken" {
        (
            "edit_scene",
            json!({"op":"create","name":"sample","source":"broken"}),
        )
    } else if mode == "emotion-choices" {
        (
            "ask_user",
            json!({"questions":[
                {"question":"Which colors should appear in the opening?","several":true,
                 "options":["Red","Yellow","Green","Blue","Purple","Orange","Violet","Indigo","White","Black"]},
                {"question":"Which background?","options":["Light","Dark"]}
            ]}),
        )
    } else if matches!(
        mode,
        "emotion-question" | "emotion-cut" | "emotion-missing" | "emotion-truncated"
    ) && log.opens.len() == 1
    {
        (
            "ask_user",
            json!({"questions":[{"question":"Which color?","options":["Blue","Green"]}]}),
        )
    } else {
        (
            "edit_project",
            json!({"edits":[{"op":"project","fields":{"title":"Summer lights"}}]}),
        )
    };
    let tool = |id: &str, name: &str, input: Value| json!({"id":id,"type":"function","function":{"name":name,"arguments":input.to_string()}});
    let images = chat_images(mode);
    let message = if first && images {
        let mut body = json!({"capability":"image.generate.v1","prompt":"A sunrise","count":2});
        if messages
            .iter()
            .any(|m| m["content"].to_string().contains("Dùng hình này"))
        {
            body["capability"] = "image.edit.v1".into();
            body["references"] = json!([{"reference":1,"role":"reference"}]);
        }
        json!({"role":"assistant","content":"","tool_calls":[tool("one","generate",json!({"action":"image","id":"1","body":body}))]})
    } else if first && mode == "emotion-speech" {
        let speech = json!({"capability":"speech.generate.v1","input":{"text":"Chào buổi sáng"},"at_ms":2000});
        json!({"role":"assistant","content":"","tool_calls":[tool("speak","generate",json!({"action":"generate","body":[speech]}))]})
    } else if mode == "emotion-speech" && log.calls == 2 {
        let result: Value = serde_json::from_str(messages.last()?["content"].as_str()?).ok()?;
        let plan = result["plan"].as_u64()?.to_string();
        json!({"role":"assistant","content":"","tool_calls":[tool("listen","generate",json!({"action":"wait","id":plan}))]})
    } else if mode == "emotion-speech" {
        let result: Value = serde_json::from_str(messages.last()?["content"].as_str()?).ok()?;
        let answer = if result[0]["state"] == "Ready" {
            "Narration ready."
        } else {
            "Narration failed."
        };
        json!({"role":"assistant","content":answer})
    } else if first && matches!(mode, "emotion-media" | "emotion-place") {
        json!({"role":"assistant","content":"","tool_calls":[tool("one","generate",json!({"action":"image","id":"1","body":{"capability":"image.generate.v1","prompt":"A sunrise"}}))]})
    } else if mode == "emotion-background" {
        json!({"role":"assistant","content":"Studio will save the images to Media."})
    } else if (images || matches!(mode, "emotion-media" | "emotion-place")) && log.calls == 2 {
        let result: Value =
            serde_json::from_str(data["messages"].as_array()?.last()?["content"].as_str()?).ok()?;
        json!({"role":"assistant","content":"","tool_calls":[tool("two","generate",json!({"action":"wait","id":result["operation"]}))]})
    } else if mode == "emotion-montage" && log.calls == 3 {
        let result: Value = serde_json::from_str(messages.last()?["content"].as_str()?).ok()?;
        let ids = &result["outputs"];
        let edits = json!({"edits":[
            {"op":"add","kind":"track","fields":{"id":"intro","name":"Opening"}},
            {"op":"add","kind":"clip","fields":{"track":"intro","asset":ids[0]["media"],"start":0,"duration":45}},
            {"op":"add","kind":"clip","fields":{"track":"intro","asset":ids[1]["media"],"start":45,"duration":60}}
        ]});
        json!({"role":"assistant","content":"","tool_calls":[tool("cut","edit_project",edits)]})
    } else if images && mode != "emotion-montage" {
        let result: Value = serde_json::from_str(messages.last()?["content"].as_str()?).ok()?;
        let answer = if result["state"] == "ServiceCheck"
            && result["approvalRequired"] == false
            && !result.to_string().contains("credits")
        {
            "Studio will update this request automatically."
        } else if result["state"] == "Imported" && result["outputs"].as_array()?.len() == 2 {
            "Both images are in Media."
        } else if result["state"] == "Partial"
            && result["outputs"].as_array()?.len() == 1
            && result["requested"] == 2
            && result["next"].as_str()?.contains("Saved 1 of 2")
        {
            "Saved 1 of 2 images to Media."
        } else {
            "Incomplete."
        };
        json!({"role":"assistant","content":answer})
    } else if mode == "emotion-place" && log.calls == 3 {
        let result: Value =
            serde_json::from_str(data["messages"].as_array()?.last()?["content"].as_str()?).ok()?;
        json!({"role":"assistant","content":"","tool_calls":[tool("three","run_tool",json!({"place":{"action":"insert","operation":result["operation"],"media":result["outputs"][0]["media"],"frame":360}})),tool("four",name,args)]})
    } else if first && matches!(mode, "emotion-ability" | "emotion-crash") {
        json!({"role":"assistant","content":"","tool_calls":[tool("one",name,args),tool("two","run_tool",json!({"steps":[{"id":"storyboard","value":60}],"text":"Morning\nAfternoon"})),tool("three","run_tool",json!({"steps":[{"id":"title"}],"text":"Sunlight"}))]})
    } else if first && mode == "emotion-review" {
        json!({"role":"assistant","content":"","tool_calls":[tool("one","run_tool",json!({"steps":[{"id":"export"}]}))]})
    } else if mode == "emotion-review" {
        json!({"role":"assistant","content":"Choose where to export."})
    } else if first && !(mode == "emotion-broken" && log.calls > 1) {
        json!({"role":"assistant","content":"","tool_calls":[{"id":"one","type":"function","function":{"name":name,"arguments":args.to_string()}}]})
    } else {
        json!({"role":"assistant","content":"Done."})
    };
    let done = json!({"turn":turn,"message":message,"finish":if message["tool_calls"].is_array(){"tool_calls"}else{"stop"},"usage":{"inputTokens":120,"outputTokens":10,"cachedTokens":0,"estimated":false}});
    let partial = if mode == "emotion-crash" {
        "event: text\ndata: {\"text\":\"Started\"}\n\n"
    } else {
        ""
    };
    Some((
        200,
        "text/event-stream",
        format!("{partial}: ready\n\nevent: done\ndata: {done}\n\n").into_bytes(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emotion::{Client, Renderer};
    use emotion_agent::{Event, Failure, Run};
    use emotion_harness::{Model, Request, wire::Trouble};
    use std::{sync::mpsc, time::Instant};

    pub(super) fn client(mock: &Mock) -> Client {
        let api = mock.session();
        let entry = api.agent_models().unwrap().models.remove(0);
        Client::new(api, entry, None)
    }
    #[test]
    fn emotion_refusals_are_safe() {
        for mode in [
            "refuse-insufficient_credit",
            "refuse-plan_required",
            "refuse-trial_disabled",
            "refuse-request_key_conflict",
            "refuse-unsupported_options",
            "refuse-trial_quota_exhausted",
            "refuse-rate_limited",
            "refuse-service_paused",
        ] {
            let server = Mock::start(mode);
            let mut c = client(&server);
            let Err(Trouble::Refused(r)) = c.open() else {
                panic!("expected refusal")
            };
            assert!(!format!("{r:?}").contains("private content"));
            assert_eq!(
                serde_json::to_value(r.code).unwrap(),
                mode.trim_start_matches("refuse-")
            );
            if mode == "refuse-insufficient_credit" {
                assert!(crate::emotion::refusal(&r).unwrap().contains("8,000"))
            }
            if mode == "refuse-trial_quota_exhausted" {
                assert!(crate::emotion::refusal(&r).unwrap().contains("1 January"))
            }
            assert_eq!(server.log.lock().unwrap().opens.len(), 1);
        }
    }
    fn play(mode: &'static str) -> (Vec<Event>, Mock) {
        let mock = Mock::start(mode);
        let mut c = client(&mock);
        let dir = tempfile::tempdir().unwrap();
        let lib = emotion_library::Library::open(dir.path()).unwrap();
        let id = lib
            .create(&emotion_project::Project::new("Before"))
            .unwrap();
        let req = Request::new(lib.folder(&id), lib.load(&id).unwrap(), "Rename".into());
        let (tx, rx) = mpsc::channel();
        let run = Run::native(
            || {},
            move |link| {
                let result = emotion_harness::run(link, &mut c, &mut Renderer::new(&req), req);
                tx.send(c.bill).unwrap();
                result
            },
        );
        let start = Instant::now();
        if matches!(mode, "emotion-comments" | "emotion-no-headers") {
            while mock.log.lock().unwrap().calls == 0 {
                assert!(start.elapsed().as_secs() < 5);
                std::thread::sleep(Duration::from_millis(5))
            }
            std::thread::sleep(Duration::from_millis(250));
            let stopped = Instant::now();
            run.stop();
            while mode == "emotion-comments" && !mock.log.lock().unwrap().closed {
                assert!(stopped.elapsed().as_secs() < 6);
                std::thread::sleep(Duration::from_millis(10))
            }
        }
        let bill = rx
            .recv_timeout(Duration::from_secs(38))
            .unwrap()
            .unwrap()
            .recv_timeout(Duration::from_secs(6))
            .unwrap();
        assert_eq!(bill.charged_credits, Some(1240));
        let events = run.events().collect::<Vec<_>>();
        if matches!(mode, "emotion-closing" | "emotion-unknown") {
            assert_eq!(lib.load(&id).unwrap().title, "Summer lights");
            assert_eq!(events.last(), Some(&Event::Ended(Ok(()))));
        }
        (events, mock)
    }
    #[test]
    fn emotion_unknown_open_reuses_one_key_and_split_stream_edits() {
        let (_, mock) = play("emotion-unknown");
        let log = mock.log.lock().unwrap();
        assert_eq!(log.opens.len(), 2);
        assert_eq!(log.opens[0], log.opens[1]);
        assert_eq!(log.calls, 2);
    }
    #[test]
    fn emotion_closing_settles() {
        assert_eq!(play("emotion-closing").1.log.lock().unwrap().finishes, 2)
    }
    #[test]
    fn emotion_stop_before_headers() {
        let start = Instant::now();
        let (events, mock) = play("emotion-no-headers");
        assert!(start.elapsed() < Duration::from_secs(1));
        assert_eq!(events.last(), Some(&Event::Ended(Err(Failure::Stopped))));
        assert_eq!(mock.log.lock().unwrap().calls, 1);
    }
    #[test]
    fn emotion_stop_closes_comment_stream() {
        assert_eq!(
            play("emotion-comments").0.last(),
            Some(&Event::Ended(Err(Failure::Stopped)))
        );
    }
    #[test]
    fn emotion_dropped_connection_never_replays() {
        assert_eq!(play("emotion-lost").1.log.lock().unwrap().calls, 1)
    }
    #[test]
    fn emotion_silence_checks_fate() {
        let start = Instant::now();
        assert_eq!(play("emotion-silent").1.log.lock().unwrap().calls, 1);
        assert!(start.elapsed() >= Duration::from_secs(30));
    }
}

#[cfg(test)]
mod studio_tests {
    use super::*;
    use crate::{chat::Found, studio::Studio};
    use emotion_agent::Agent;

    #[test]
    fn emotion_source_video_before_placement() {
        use emotion_harness::Editor;
        let root = tempfile::tempdir().unwrap();
        let lib = emotion_library::Library::open(root.path().join("library")).unwrap();
        let mut doc = emotion_project::Project::new("Preview");
        let id = lib.create(&doc).unwrap();
        let video = root.path().join("blue.mp4");
        make_video(&video, "blue", 1);
        let asset = crate::importer::import(&lib, &id, doc.fps, &video, None).unwrap();
        doc.assets.push(asset.clone());
        let (_, handle) = crate::ai::bridge::Bridge::native(lib.folder(&id), None, false);
        let picture = handle.asset(&doc, &asset.id, 0.5).unwrap();
        let image = image::load_from_memory(&picture.bytes).unwrap().to_rgb8();
        let pixel = image.get_pixel(image.width() / 2, image.height() / 2);
        assert!(pixel[2] > 180 && pixel[0] < 80);
        assert!(handle.asset(&doc, &asset.id, 2.).is_err());
        assert!(doc.clips.is_empty());
    }
    fn until(s: &mut Studio, done: impl Fn(&Studio) -> bool) {
        let start = std::time::Instant::now();
        while !done(s) {
            assert!(start.elapsed() < Duration::from_secs(10));
            s.poll_scenes();
            s.poll_bridge();
            s.poll_chat();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Opens another project, where the person is until the agent here has nothing left to do.
    fn finish_elsewhere(s: &mut Studio) {
        let id = s.projects.open.clone();
        let new = emotion_project::Project::new("Elsewhere");
        let other = s.projects.library().create(&new).unwrap();
        s.visit(&other);
        assert_eq!(s.projects.open, other);
        assert!(!s.chat.is_working() && s.chat.queue.is_empty());
        let shown = s.history.project().clone();
        let mut looks = 0;
        while s.activity(&id) != Some(crate::desk::Activity::Done) || s.is_any_desk_busy() {
            assert!(looks < 4000, "{:?}", s.activity(&id));
            s.poll_media();
            s.poll_chat();
            s.poll_desks(f64::from(looks));
            looks += 1;
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(s.history.project(), &shown);
        assert!(s.chat.chats.now().items.is_empty());
        s.visit(&id);
        assert_eq!(s.projects.open, id);
    }

    /// A message that waits is sent after the turn, also while another project is open.
    fn check_queue_elsewhere(s: &mut Studio, server: &Mock) {
        s.choose_agent(Agent::Emotion);
        s.new_chat();
        s.set_project_trusted(true);
        let opens = server.log.lock().unwrap().opens.len();
        s.send_message("Rename".into());
        assert!(s.chat.is_working());
        s.send_message("Once more".into());
        assert_eq!(s.chat.queue.len(), 1);
        finish_elsewhere(s);
        assert_eq!(server.log.lock().unwrap().opens.len(), opens + 2);
        let chat = s.chat.chats.now();
        assert_eq!(chat.outcomes.len(), 2);
        assert!(chat.outcomes.iter().all(|o| o.charge.is_some()));
        assert!(chat.waiting.is_empty() && s.chat.queue.is_empty());
        s.undo();
    }

    fn writing_chats(s: &mut Studio) {
        use crate::{brand_chat::tests as brand, dna_chat::tests as dna};
        for mode in [
            "emotion-ready",
            "emotion-plain",
            "emotion-length",
            "emotion-violation",
            "emotion-lost",
            "emotion-comments",
            "emotion-one",
        ] {
            let server = Mock::start(mode);
            s.account = fixture_account(&server);
            s.choose_agent(Agent::Emotion);
            s.refresh_emotion();
            s.poll_chat();
            until(s, |s| s.emotion_entry().is_some());
            assert!(s.first_emotion());
            let a = dna::begin_emotion(s);
            assert!(!s.first_emotion());
            let b = brand::begin_emotion(s);
            if mode == "emotion-comments" {
                until(s, |_| server.log.lock().unwrap().calls == 2);
                s.close_dna_chat();
                brand::stop_emotion(s);
            }
            let start = std::time::Instant::now();
            let mut confirming = false;
            loop {
                s.poll_dna_chat();
                s.poll_brand_chat();
                s.poll_emotion();
                confirming |= dna::confirming(s) && brand::confirming(s);
                if s.dna_chat.job.is_none()
                    && !s.brand.chat.busy()
                    && s.chat.emotion.pending.is_empty()
                    && server.log.lock().unwrap().finishes
                        >= if mode == "emotion-one" { 1 } else { 2 }
                {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(10), "{mode}");
                std::thread::sleep(Duration::from_millis(5));
            }
            if mode == "emotion-one" {
                until(
                    s,
                    |s| matches!(s.chat.found(Agent::Emotion),Some(Found::Missing(emotion_agent::Missing::Broken(text))) if text.contains("all 20")),
                );
            }
            if mode == "emotion-violation" {
                assert!(confirming);
            }
            let success = usize::from(dna::verify_emotion(s, mode))
                + usize::from(brand::verify_emotion(s, mode));
            assert_eq!(
                success,
                match mode {
                    "emotion-ready" | "emotion-plain" => 2,
                    "emotion-one" => 1,
                    _ => 0,
                },
                "{mode}"
            );
            let editor = (mode == "emotion-plain").then(|| brand::editor_emotion(s));
            let log = server.log.lock().unwrap();
            assert!(
                log.features.contains(&"dna".to_string())
                    && log.features.contains(&"brand".to_string())
            );
            assert_eq!(
                log.calls,
                match mode {
                    "emotion-one" => 1,
                    "emotion-plain" => 3,
                    _ => 2,
                }
            );
            if let Some(expected) = editor {
                assert_eq!(log.writing.last().unwrap()["messages"], expected);
            }
            if mode == "emotion-ready" {
                drop(log);
                let api = server.session();
                let bill = api
                    .finish_turn(CHECKOUT, emotion_harness::wire::Outcome::Stopped)
                    .unwrap();
                for feature in [
                    emotion_harness::wire::Feature::Dna,
                    emotion_harness::wire::Feature::Brand,
                ] {
                    let dna = feature == emotion_harness::wire::Feature::Dna;
                    let (id, field) = if dna {
                        (&s.dna_chat.id, "exchanges")
                    } else {
                        (&s.brand.chat.id, "history")
                    };
                    let read = || {
                        if dna {
                            s.dna_store().read_chat::<Value>(id).unwrap()
                        } else {
                            s.brand_store().read_chat::<Value>(id).unwrap()
                        }
                    };
                    let mut file = read();
                    file[field][0]["charge"]["amount"] = Value::Null;
                    file["future"] = true.into();
                    if dna {
                        s.dna_store().write_chat(id, &file).unwrap()
                    } else {
                        s.brand_store().write_chat(id, &file).unwrap()
                    }
                    assert!(s.save_recovered_cost(feature, id, &bill));
                    file[field][0]["charge"]["amount"] = 1240.into();
                    assert_eq!(read(), file);
                }
                let log = server.log.lock().unwrap();
                for expected in [a, b] {
                    assert!(
                        log.writing
                            .iter()
                            .any(|data| data["messages"] == expected && data["tools"] == json!([]))
                    );
                }
            }
        }
    }
    #[test]
    fn emotion_crash_boundaries() {
        if let Ok(origin) = std::env::var("EMOTION_CRASH_CHILD") {
            assert!(origin.starts_with("http://127.0.0.1:"));
            let server = Mock {
                origin,
                log: Default::default(),
            };
            let mut s = Studio::new();
            s.account = fixture_account(&server);
            s.choose_agent(Agent::Emotion);
            let phase = std::env::var("EMOTION_TEST_CUT").unwrap();
            if matches!(phase.as_str(), "recover" | "full") {
                let path = s
                    .projects
                    .library()
                    .folder(&s.projects.open)
                    .join("chat.json");
                if phase == "full" {
                    std::fs::rename(&path, path.with_extension("original")).unwrap();
                    std::fs::create_dir(&path).unwrap();
                }
                until(&mut s, |s| {
                    s.chat
                        .chats
                        .now()
                        .outcomes
                        .first()
                        .and_then(|o| o.charge.as_ref())
                        .is_some_and(|c| c.amount == Some(1240))
                });
                if phase == "full" {
                    for _ in 0..60 {
                        s.poll_chat();
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    s.projects.saver.flush();
                    std::fs::remove_dir(&path).unwrap();
                    std::fs::rename(path.with_extension("original"), &path).unwrap();
                }
                assert!(s.can_continue(0));
                assert!(!s.chat.is_working());
                s.projects.saver.flush();
                return;
            }
            until(&mut s, |s| s.emotion_entry().is_some());
            s.chat.composer = rune::TextEdit::new("Rename".to_owned());
            s.send();
            s.allow_agent_turn();
            until(&mut s, |s| !s.chat.is_working());
            panic!("Crash boundary not reached");
        }
        for point in [
            "before-journal",
            "journal",
            "open-answer",
            "opened",
            "before-call",
            "stream",
            "done",
            "between",
            "save",
            "published",
            "finish",
            "chat",
        ] {
            let server = Mock::start("emotion-crash");
            let home = tempfile::tempdir().unwrap();
            let root = home.path();
            let child = |phase: &str| {
                std::process::Command::new(std::env::current_exe().unwrap())
                    .env("HOME", root)
                    .env("LOCALAPPDATA", root)
                    .env("XDG_DATA_HOME", root)
                    .env("RUNE_PREFS_DIR", root.join("prefs"))
                    .env("EMOTION_STUDIO_LIBRARY", root.join("projects"))
                    .env("EMOTION_CRASH_CHILD", &server.origin)
                    .env("EMOTION_TEST_CUT", phase)
                    .args([
                        "--exact",
                        "account::simulator::agent::studio_tests::emotion_crash_boundaries",
                        "--nocapture",
                    ])
                    .status()
                    .unwrap()
            };
            assert_eq!(child(point).code(), Some(73), "{point}");
            let library = emotion_library::Library::open(root.join("projects")).unwrap();
            let doc = library.load(&library.list().unwrap()[0].id).unwrap();
            doc.check().unwrap();
            assert_eq!(
                doc.title,
                if matches!(point, "published" | "finish" | "chat") {
                    "Summer lights"
                } else {
                    "Demo"
                },
                "{point}"
            );
            if point == "before-journal" {
                assert!(server.log.lock().unwrap().opens.is_empty());
                continue;
            }
            let calls = server.log.lock().unwrap().calls;
            if point == "opened" {
                assert!(child("full").success());
                assert_eq!(server.log.lock().unwrap().finishes, 2);
            }
            assert!(child("recover").success(), "{point}");
            let log = server.log.lock().unwrap();
            assert!(log.finishes > 0);
            assert_eq!(calls, log.calls);
            assert!(log.opens.iter().all(|k| k == &log.opens[0]));
            assert_eq!(
                log.call_keys
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len(),
                calls
            );
        }
    }

    fn check_delayed_sends(s: &mut Studio) {
        // A direct send can wait for an import. Losing the verified
        // folder before it can start must put the message back.
        s.media.importer.hold(&s.projects.open);
        s.send_message("Check the opening".into());
        assert_eq!(s.chat.queue.len(), 1);
        let key = s.projects.trust_key.take();
        s.media.importer.arrived(&s.projects.open);
        s.poll_chat();
        assert!(!s.chat.is_working());
        assert_eq!(s.chat.chats.now().waiting[0].words, "Check the opening");
        s.send_waiting();
        assert!(s.chat.local.outgoing.is_none());
        assert_eq!(s.chat.chats.now().waiting[0].words, "Check the opening");
        s.remove_waiting(0);
        s.projects.trust_key = key;

        // Copying a chat file must not open a provider session from another project.
        let id = "local-conversation";
        s.chat.chats.now_mut().session_mut(Agent::Claude).id = id.into();
        s.save_chats();
        s.projects.saver.flush();
        assert!(s.read_chats().now().session(Agent::Claude).is_none());
        s.remember_cli_session(Agent::Claude, id);
        assert_eq!(s.read_chats().now().session(Agent::Claude).unwrap().id, id);
        let key = s.projects.trust_key.replace("another-folder".into());
        assert!(s.read_chats().now().session(Agent::Claude).is_none());
        s.projects.trust_key = key;
        s.chat.chats.now_mut().forget_session(Agent::Claude);

        // Restored instructions, including lines beyond the preview,
        // need review before they can travel with a new message.
        s.add_waiting(s.request("Check the opening\nMake a new image".into()));
        s.projects.saver.flush();
        s.chat.show(s.read_chats());
        s.chat.composer = rune::TextEdit::new("Change the title");
        s.send();
        let group = s
            .chat
            .local
            .outgoing
            .as_ref()
            .expect("review restored requests");
        assert!(group.told().contains("Make a new image"));
        assert_eq!(group.0.len(), 2);
        assert!(!s.chat.is_working());
        s.cancel_outgoing();
        s.remove_waiting(0);

        s.media.importer.hold(&s.projects.open);
        s.send();
        assert_eq!(s.chat.queue.len(), 1);
        s.chat.set_found(
            Agent::Claude,
            Found::Ready(emotion_agent::Ready { models: vec![] }),
        );
        s.choose_agent(Agent::Claude);
        s.media.importer.arrived(&s.projects.open);
        assert!(s.chat.queue.is_empty());
        assert_eq!(s.chat.chats.now().waiting[0].words, "Change the title");

        // One project choice applies even after changing agents. Block the
        // queue so no provider starts while we exercise each send path.
        s.media.importer.hold(&s.projects.open);
        for agent in Agent::ALL {
            if agent != Agent::Emotion {
                s.chat
                    .set_found(agent, Found::Ready(emotion_agent::Ready { models: vec![] }));
            }
            s.choose_agent(agent);
            assert!(s.project_trusted());
            s.send_waiting();
            assert_eq!(s.chat.queue.len(), 1, "{agent:?}");
            s.toggle_always_allow();
            assert!(s.chat.queue.is_empty());
            s.send_waiting();
            assert!(s.chat.local.outgoing.is_some(), "{agent:?}");
            s.allow_agent_turn();
            assert_eq!(s.chat.queue.len(), 1);
            assert!(!s.project_trusted());
            s.give_back_queue();
            s.toggle_always_allow();
        }

        // A one-time approval belongs to the original folder too. Simulate
        // replacing it with another project while a send waits on an import.
        s.choose_agent(Agent::Claude);
        s.toggle_always_allow();
        s.send_waiting();
        s.allow_agent_turn();
        assert_eq!(s.chat.queue.len(), 1);
        s.projects.saver.flush();
        let folder = s.projects.library().folder(&s.projects.open);
        let original = folder.with_file_name("original");
        let key = s.projects.trust_key.clone();
        std::fs::rename(&folder, &original).unwrap();
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("chat.json"), b"other").unwrap();
        s.save_chats();
        s.prepare_skills(Agent::Claude);
        s.media.importer.arrived(&s.projects.open);
        s.poll_chat();
        assert!(!s.chat.is_working());
        assert!(s.chat.queue.is_empty());
        assert_eq!(s.chat.chats.now().waiting[0].words, "Change the title");
        s.projects.saver.flush();
        assert_eq!(std::fs::read(folder.join("chat.json")).unwrap(), b"other");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_file(folder.join("chat.json")).unwrap();
        std::fs::remove_dir(&folder).unwrap();
        std::fs::rename(&original, &folder).unwrap();
        s.projects.trust_key = key;
        s.toggle_always_allow();
    }

    fn speech_outage(s: &mut Studio) {
        let server = Mock::start("speech-busy");
        s.account = fixture_account(&server);
        s.sync_media_account();
        s.ai.config(|c| {
            c.speech_source = emotion_ai_core::SpeechSource::Emotion;
            Ok(())
        });
        let lines: Vec<_> = (0..31)
            .map(|i| {
                json!({
                    "capability":"speech.generate.v1","input":{"text":format!("Outage {i}")}
                })
            })
            .collect();
        let total = s.history.project().clips.len();
        let plan = s
            .ai_command(&["generate"], &json!(lines).to_string())
            .unwrap()["plan"]
            .as_u64()
            .unwrap();
        for tick in 0..1500 {
            s.drive_ai();
            s.drive_generation(f64::from(tick), |_| {});
            assert!(s.ai.managed.selected().is_none());
            if !s.ai.placing(plan) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!s.ai.placing(plan));
        let data = s.ai.data().unwrap();
        let jobs = data.jobs.iter().filter(|j| j.plan == plan);
        assert_eq!(jobs.clone().count(), 31);
        assert_eq!(jobs.clone().filter(|j| j.operation.is_some()).count(), 1);
        assert!(jobs.skip(1).all(|j| !j.submitted && !j.active()));
        assert_eq!(s.history.project().clips.len(), total);
        let attempts = server.log.lock().unwrap().attempts;
        assert_eq!(attempts, 5);
        let saved =
            s.ai.managed
                .rows
                .iter()
                .find(|r| r.agent_speech())
                .unwrap()
                .clone();
        assert_eq!(saved.charged, Some(0));
        assert!(!data.job(plan).unwrap().submitted);
        assert!(!saved.message().contains("send the original"));
        s.ai.managed.focus = Some(saved.key.clone());
        assert!(s.ai.managed.selected().is_none());
        // Reattaching the account must not bring the recovery card back.
        s.account = Default::default();
        s.sync_media_account();
        s.account = fixture_account(&server);
        s.sync_media_account();
        for tick in 0..120 {
            s.drive_generation(f64::from(tick), |_| {});
            assert!(s.ai.managed.selected().is_none());
            if !s.ai.managed.goes_on() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let log = server.log.lock().unwrap();
        assert_eq!(log.attempts, attempts);
        assert!(log.submissions.is_empty());
        assert!(log.lookups.iter().all(|k| k == &saved.key));
    }

    fn agent_speech(s: &mut Studio) {
        let server = Mock::start("speech-lost");
        s.account = fixture_account(&server);
        s.sync_media_account();
        let offers = s
            .ai_command(&["list", "--capability", "speech.generate.v1"], "")
            .unwrap();
        assert_eq!(offers["available"][0]["connection"], "emotion", "{offers}");
        assert!(s.ai_command(&["voices", "emotion"], "").unwrap()["voices"]["alloy"].is_string());
        assert!(!crate::agent_tools::operations().contains("speak ("));
        use emotion_ai_core::SpeechSource;
        let batch = json!([
            {"capability":"speech.generate.v1","input":{"text":"Xin chào"},"at_ms":1000},
            {"capability":"speech.generate.v1","input":{"text":"Tiếp theo","voice":"nova"},"after":0}
        ]).to_string();
        for source in [SpeechSource::Off, SpeechSource::Personal] {
            s.ai.config(|c| {
                c.speech_source = source;
                Ok(())
            });
            assert!(s.ai_command(&["voices", "emotion"], "").is_err());
            assert!(s.ai_command(&["generate"], &batch).is_err());
        }
        assert!(server.log.lock().unwrap().submissions.is_empty());
        s.ai.config(|c| {
            c.speech_source = SpeechSource::Emotion;
            Ok(())
        });
        let before = s.history.project().clips.len();
        let result = s.ai_command(&["propose"], &batch).unwrap();
        assert_eq!(result["status"], "accepted");
        let plan = result["plan"].as_u64().unwrap().to_string();
        assert!(s.ai_command(&["generate"], &batch).is_err());
        for tick in 0..1000 {
            s.drive_ai();
            s.drive_generation(f64::from(tick), |_| {});
            s.poll_media();
            assert!(
                s.ai.managed.selected().is_none(),
                "Agent speech exposed a recovery card"
            );
            if s.history.project().clips.len() == before + 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let report = s.ai_command(&["results", &plan], "").unwrap();
        assert_eq!(report[0]["state"], "Ready", "{report} {}", s.ai.message);
        assert_eq!(report[1]["state"], "Ready", "{report}");
        let log = server.log.lock().unwrap();
        assert_eq!(log.submissions.len(), 2);
        // The first POST was refused before admission. The following two
        // reached the service but their responses were lost.
        assert_eq!(log.attempts, 3);
        assert!(log.lookups.len() >= 4);
        assert!(
            log.lookups[..3]
                .iter()
                .all(|k| k == &log.submissions[0]["requestKey"])
        );
        assert_eq!(
            log.submissions[0]["request"]["input"],
            json!({"text":"Xin chào", "voice":"alloy"})
        );
        assert_eq!(log.submissions[1]["request"]["input"]["voice"], "nova");
        assert!(log.uploads.is_empty());
        assert_eq!(
            s.history.project().clips.len(),
            before + 2,
            "{:?}",
            s.chat.local.notice
        );
        s.undo();
        assert_eq!(s.history.project().clips.len(), before);
        s.account.wallet.access.as_mut().unwrap().enabled = false;
        assert!(s.ai_command(&["voices", "emotion"], "").is_err());
        s.account.wallet.access.as_mut().unwrap().enabled = true;
        assert!(s.ai_command(&["voices", "emotion"], "").is_ok());
        let catalog = std::mem::take(&mut s.account.wallet.catalog);
        assert!(s.ai_command(&["voices", "emotion"], "").is_err());
        s.account.wallet.catalog = catalog;
        assert!(s.ai_command(&["voices", "emotion"], "").is_ok());
        drop(log);
        crate::ai::managed::check_speech_disconnect(s);

        // Switch the same live Studio to a personal connection. Inspect the real
        // provider's validated request before dispatch, without opening the vault.
        use emotion_ai_core::{Account, Catalog, Offer, Task};
        s.ai.config(|c| {
            c.accounts.push(Account {
                id: "personal".into(),
                provider: "gemini".into(),
                label: "Personal".into(),
                revision: "fixture".into(),
                enabled: true,
                disabled: Default::default(),
                request_limit: 1,
                catalog: Catalog {
                    voices: [("Kore".into(), "Kore".into())].into(),
                    offers: vec![Offer::new(Task::Speech, "gemini-flash-tts", false, 1)],
                },
            });
            c.speech_source = SpeechSource::Personal;
            Ok(())
        });
        assert!(s.ai_command(&["voices", "emotion"], "").is_err());
        assert!(s.ai_command(&["voices", "personal"], "").is_ok());
        let body = json!([{"capability":"speech.generate.v1","input":{"text":"Chào bạn"}}]);
        let result = s.ai_command(&["generate"], &body.to_string()).unwrap();
        let id = result["plan"].as_u64().unwrap();
        let job = s.ai.data().unwrap().job(id).unwrap();
        assert_eq!(job.connection(), "personal");
        assert_eq!(job.request.input.voice, "Kore");
        assert_eq!(job.state, emotion_ai_runtime::State::Queued);
        let project = s.ai_project().unwrap();
        s.ai.change(|d| d.cancel(&project, id)).unwrap();
        assert_eq!(server.log.lock().unwrap().submissions.len(), 2);
    }

    #[test]
    fn emotion_studio_turns() {
        // Isolate the desktop constructor and its preferences in a child process.
        let Some(home) = std::env::var_os("EMOTION_TEST_CHAT_HOME") else {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .env("HOME", home)
                .env("LOCALAPPDATA", home)
                .env("XDG_DATA_HOME", home)
                .env("EMOTION_TEST_CHAT_HOME", home)
                .env("EMOTION_STUDIO_AGENTS", home.join("missing-agents"))
                .env("EMOTION_STUDIO_ENGINE", home.join("missing-engine"))
                .env("RUNE_PREFS_DIR", home.join("prefs"))
                .env("EMOTION_STUDIO_LIBRARY", home.join("projects"))
                .args([
                    "--exact",
                    "account::simulator::agent::studio_tests::emotion_studio_turns",
                    "--nocapture",
                ])
                .status()
                .unwrap();
            assert!(status.success());
            return;
        };
        let home = std::path::PathBuf::from(home);
        assert_eq!(std::env::home_dir().unwrap(), home);
        assert!(
            crate::services::vault::app_dir()
                .unwrap()
                .starts_with(&home)
        );
        assert_eq!(
            std::env::var_os("EMOTION_STUDIO_LIBRARY").unwrap(),
            home.join("projects")
        );
        assert_eq!(
            std::env::var_os("RUNE_PREFS_DIR").unwrap(),
            home.join("prefs")
        );
        let mut s = Studio::new();
        assert!(emotion_scenes::Engine::find().is_none());
        {
            use emotion_harness::{Model, wire::Feature};
            let server = Mock::start("emotion-ready");
            let mut bad = super::tests::client(&server);
            bad.track(&home, Feature::Chat, 0, 0);
            assert!(bad.prepare(&emotion_harness::key()).is_err());
            assert!(server.log.lock().unwrap().opens.is_empty());
            let mut records = vec![];
            for (name, feature) in [
                (".creative-dna", Feature::Dna),
                (".brand-kits", Feature::Brand),
            ] {
                let dir = s.projects.library().root().join(name);
                std::fs::create_dir_all(&dir).unwrap();
                let mut client = super::tests::client(&server);
                client.track(&dir, feature, 0, 0);
                client.prepare(&emotion_harness::key()).unwrap();
                client.open().unwrap();
                records.push(dir.join(".cache/emotion"));
            }
            s.account = fixture_account(&server);
            until(&mut s, |_| {
                records.iter().all(|d| {
                    std::fs::read_dir(d)
                        .unwrap()
                        .flatten()
                        .all(|e| e.path().extension().is_none_or(|s| s != "turn"))
                })
            });
            let log = server.log.lock().unwrap();
            assert_eq!((log.opens.len(), log.calls, log.finishes), (2, 0, 2));
        }
        for (slot, mode) in [
            (999, "emotion-ready"),
            (0, "emotion-ready"),
            (0, "refuse-plan_required"),
        ] {
            use emotion_harness::{Model, wire::Feature};
            let server = Mock::start(mode);
            let root = s.projects.library().folder(&s.projects.open);
            let mut client = super::tests::client(&server);
            client.track(&root, Feature::Dna, slot, 0);
            client.prepare(&emotion_harness::key()).unwrap();
            let path = std::fs::read_dir(root.join(".cache/emotion"))
                .unwrap()
                .flatten()
                .find(|e| e.path().extension().is_some_and(|e| e == "turn"))
                .unwrap()
                .path();
            drop(client);
            let mut data: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            data["open"]["feature"] = "chat".into();
            std::fs::write(&path, data.to_string()).unwrap();
            s.chat
                .chats
                .now_mut()
                .keys
                .insert("0".into(), "replacement".into());
            s.account = fixture_account(&server);
            until(&mut s, |_| !path.exists());
            let log = server.log.lock().unwrap();
            assert_eq!(log.opens.len(), 1);
            assert_eq!(log.finishes, usize::from(mode == "emotion-ready"));
        }
        writing_chats(&mut s);
        for source in [None, Some("fn draw() {}"), Some("broken")] {
            let server = Mock::start("emotion-ready");
            let mut client = super::tests::client(&server);
            let mut project = emotion_project::Project::new("Before");
            if let Some(source) = source {
                project.scenes.insert("demo".into(), source.into());
            }
            let library = s.projects.library();
            let id = library.create(&project).unwrap();
            let req = emotion_harness::Request::new(
                library.folder(&id),
                library.load(&id).unwrap(),
                "Rename".into(),
            );
            let run = emotion_agent::Run::native(
                || {},
                move |l| {
                    emotion_harness::run(
                        l,
                        &mut client,
                        &mut crate::emotion::Renderer::new(&req),
                        req,
                    )
                },
            );
            until(&mut s, |_| {
                run.events()
                    .any(|e| matches!(e, emotion_agent::Event::Ended(Ok(()))))
            });
            assert_eq!(
                s.projects.library().load(&id).unwrap().title,
                "Summer lights"
            );
        }
        for mode in [
            "emotion-ready",
            "emotion-ability",
            "emotion-review",
            "emotion-busy",
            "emotion-budget",
            "emotion-twice",
            "emotion-resume",
            "emotion-question",
            "emotion-missing",
            "emotion-truncated",
            "emotion-broken",
            "refuse-insufficient_credit",
            "emotion-comments",
            "emotion-speech",
            "emotion-media",
            "emotion-place",
            "emotion-images",
            "emotion-servicecheck",
            "emotion-pricechange",
            "emotion-background",
            "emotion-montage",
            "emotion-canceled",
        ] {
            let server = Mock::start(mode);
            s.account = Default::default();
            s.poll_emotion();
            s.account = fixture_account(&server);
            let images = chat_images(mode);
            if images {
                let mut doc = emotion_project::Project::demo();
                let lib = s.projects.library();
                let id = lib.create(&doc).unwrap();
                let path = lib.root().join("reference.png");
                image::RgbImage::new(8, 8).save(&path).unwrap();
                let asset = crate::importer::import(lib, &id, doc.fps, &path, None).unwrap();
                doc.assets.push(asset.clone());
                emotion_library::save_project(&lib.folder(&id), &doc).unwrap();
                s.open_project(&id);
            }
            if matches!(mode, "emotion-place" | "emotion-speech") {
                let id = s
                    .projects
                    .library()
                    .create(&emotion_project::Project::demo())
                    .unwrap();
                s.open_project(&id);
            }
            if images || matches!(mode, "emotion-place" | "emotion-media" | "emotion-speech") {
                s.sync_media_account();
            }
            // The previous scenario may have deliberately revoked automatic sends.
            s.set_project_trusted(true);
            s.choose_agent(Agent::Emotion);
            s.new_chat();
            s.refresh_emotion();
            s.poll_chat();
            until(&mut s, |s| {
                matches!(s.chat.found(Agent::Emotion), Some(Found::Ready(_)))
            });
            let before = s.history.project().clone();
            if mode == "emotion-resume" {
                let timeline = s.timeline_reference();
                s.chat
                    .attachments
                    .push(crate::request::Attachment::Timeline(Box::new(timeline)));
            }
            if images {
                let asset = &before.assets[0];
                s.chat.attachments.push(crate::request::Attachment::Asset {
                    id: asset.id.clone(),
                    name: asset.name.clone(),
                });
            }
            s.chat.composer = rune::TextEdit::new(
                if mode == "emotion-montage" {
                    "Dùng hình này để tạo ra 2 hình người mặc đồ rồi dựng đoạn mở đầu video"
                } else if images {
                    "Dùng hình này để tạo ra 2 hình người mặc đồ"
                } else if mode == "emotion-speech" {
                    "Đọc Chào buổi sáng ở giây thứ hai"
                } else if mode == "emotion-place" {
                    "Generate and insert at 12 seconds"
                } else {
                    "Rename"
                }
                .to_owned(),
            );
            s.send();
            assert!(s.chat.local.outgoing.is_none());
            assert!(s.chat.is_working());
            if mode == "emotion-ready" {
                s.refresh_emotion();
                s.poll_emotion();
                assert!(s.emotion_entry().is_some());
            }
            assert!(!s.needs_consent());
            if matches!(mode, "emotion-question" | "emotion-review") {
                s.panels.set_open(crate::layout::Panel::Chat, false);
                s.panels.set_open(crate::layout::Panel::Media, true);
            }

            if matches!(mode, "emotion-ready" | "emotion-images") {
                finish_elsewhere(&mut s);
            }

            if images {
                // Simulate an answer (or Stop) before the first job finishes.
                if mode == "emotion-background" {
                    until(&mut s, |s| !s.chat.is_working());
                    assert_eq!(s.history.project().assets, before.assets);
                } else if mode == "emotion-canceled" {
                    until(&mut s, |s| s.ai.managed.busy());
                    s.stop_agent();
                }
                let saved = match mode {
                    "emotion-images" | "emotion-background" | "emotion-montage" => 2,
                    "emotion-pricechange" | "emotion-canceled" => 1,
                    _ => 0,
                };
                let mut imported = 0;
                for i in 0..1600 {
                    s.poll_bridge();
                    s.poll_chat();
                    s.drive_generation(i as f64, |_| {});
                    let current = s.history.project().assets.len() - before.assets.len();
                    if current != imported {
                        s.projects.saver.flush();
                        let disk = s.projects.library().load(&s.projects.open).unwrap();
                        assert_eq!(disk.assets, s.history.project().assets);
                        assert_eq!(disk.clips, before.clips);
                        if mode == "emotion-montage" {
                            assert!(s.chat.is_working());
                            assert_eq!(current, imported + 1);
                        }
                        imported = current;
                    }
                    if !s.chat.is_working()
                        && s.chat.emotion.pending.is_empty()
                        && !s.ai.managed.busy()
                        && s.history.project().assets.len() >= before.assets.len() + saved
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(!s.chat.is_working());
                let expected = saved.max(1);
                {
                    let log = server.log.lock().unwrap();
                    assert_eq!(log.attempts, expected, "{mode}");
                    assert_eq!(log.upload_count, expected);
                    for call in &log.submissions {
                        assert_eq!(call["request"]["capability"], "image.edit.v1");
                        assert_eq!(call["request"]["input"]["assets"][0]["role"], "reference");
                        assert_eq!(call["request"]["input"]["count"].as_u64().unwrap_or(1), 1);
                    }
                    if saved == 2 {
                        assert_eq!(
                            log.lookups,
                            vec![log.submissions[1]["requestKey"].as_str().unwrap()]
                        );
                        assert_ne!(
                            log.submissions[0]["requestKey"],
                            log.submissions[1]["requestKey"]
                        );
                    }
                }
                assert!(s.chat.chats.now().pending.is_empty());
                assert_eq!(
                    s.history.project().assets.len(),
                    before.assets.len() + saved
                );
                if mode == "emotion-montage" {
                    let added = &s.history.project().assets[before.assets.len()..];
                    for (asset, (at, len)) in added.iter().zip([(0, 45), (45, 60)]) {
                        assert!(
                            s.history
                                .project()
                                .uses(&asset.id)
                                .any(|c| c.track == "intro" && c.start == at && c.duration == len)
                        );
                    }
                    s.undo();
                    assert_eq!(
                        s.history.project().assets.len(),
                        before.assets.len() + saved
                    );
                    s.save();
                    s.projects.saver.flush();
                    let reopened = s.projects.library().load(&s.projects.open).unwrap();
                    assert_eq!(reopened.clips, before.clips);
                    assert_eq!(reopened.assets, s.history.project().assets);
                }
                assert_eq!(s.history.project().clips, before.clips);
                let response = s.chat.chats.now().transcript();
                if mode == "emotion-servicecheck" {
                    assert!(
                        response.contains("update this request automatically"),
                        "{response}"
                    );
                    s.chat.composer = rune::TextEdit::new("tôi duyệt");
                    s.send();
                    assert!(s.chat.local.outgoing.is_none());
                    let history = &mut s.chat.chats.now_mut().items;
                    history.push(crate::chat::Item::You(crate::request::Message::from(
                        "tôi duyệt",
                    )));
                    assert!(s.acknowledge_generation("Duyệt!"));
                    s.chat.chats.now_mut().items.push(crate::chat::Item::You(
                        crate::request::Message::from("Change the title"),
                    ));
                    assert!(!s.acknowledge_generation("Duyệt"));
                    assert_eq!(server.log.lock().unwrap().opens.len(), 1);
                    assert_eq!(server.log.lock().unwrap().attempts, 1);
                } else if mode == "emotion-images" {
                    assert!(response.contains("Both images"), "{response}");
                } else if mode == "emotion-pricechange" {
                    assert!(response.contains("Saved 1 of 2"), "{response}");
                }
                continue;
            }
            if mode == "emotion-speech" {
                for i in 0..1600 {
                    s.poll_bridge();
                    s.poll_chat();
                    s.drive_ai();
                    s.drive_generation(f64::from(i), |_| {});
                    s.poll_media();
                    assert!(s.chat.asking.is_none() && s.chat.chats.now().pending.is_empty());
                    if !s.chat.is_working() && s.history.project().clips.len() > before.clips.len()
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                let log = server.log.lock().unwrap();
                assert_eq!(log.submissions.len(), 1, "{}", s.ai.message);
                assert_eq!(log.calls, 3);
                assert!(!s.chat.is_working());
                let chat = s.chat.chats.now();
                assert!(!chat.went_wrong(chat.outcomes[0].items.clone()));
                let doc = s.history.project();
                assert_eq!(doc.clips.len(), before.clips.len() + 1);
                let added = doc
                    .clips
                    .iter()
                    .find(|c| before.clip(&c.id).is_none())
                    .unwrap();
                assert_eq!(added.start, 2 * doc.fps);
                s.undo();
                assert_eq!(s.history.project().clips, before.clips);
                continue;
            }
            if mode == "emotion-place" {
                for i in 0..1200 {
                    s.poll_bridge();
                    s.poll_chat();
                    s.drive_generation(i as f64, |_| {});
                    if !s.chat.is_working() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert_eq!(server.log.lock().unwrap().submissions.len(), 1);
                assert_eq!(s.history.project().title, "Summer lights");
                let ctx = s.cloud_context().unwrap();
                let row = ctx.records().unwrap().pop().unwrap();
                assert!(row.pending_placement.is_none());
                assert_eq!(row.placed.len(), 1);
                assert!(
                    s.history
                        .project()
                        .uses(&row.placed[0])
                        .any(|clip| clip.start == 360)
                );
                s.undo();
                assert_eq!(s.history.project().title, before.title);
                assert_eq!(s.history.project().clips, before.clips);
                assert!(s.history.project().asset(&row.placed[0]).is_some());
            }
            if mode == "emotion-media" {
                until(&mut s, |_| {
                    let log = server.log.lock().unwrap();
                    log.calls == 2 && log.submissions.len() == 1
                });
                assert!(s.chat.is_working());
                let start = std::time::Instant::now();
                s.stop_agent();
                until(&mut s, |s| !s.chat.is_working());
                assert!(start.elapsed() < Duration::from_secs(1));
                for i in 0..500 {
                    s.drive_generation(i as f64, |_| {});
                    if s.history.project().assets.len() > before.assets.len() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert_eq!(s.history.project().assets.len(), before.assets.len() + 1);
                assert_eq!(server.log.lock().unwrap().submissions.len(), 1);
            }
            if matches!(mode, "emotion-missing" | "emotion-truncated") {
                until(&mut s, Studio::questions_left);
                let id = s
                    .chat
                    .chats
                    .now()
                    .session(Agent::Emotion)
                    .unwrap()
                    .id
                    .clone();
                s.stop_agent();
                until(&mut s, |s| !s.chat.is_working());
                let path = s
                    .projects
                    .library()
                    .folder(&s.projects.open)
                    .join(".cache/emotion")
                    .join(format!("{id}.json"));
                if mode == "emotion-missing" {
                    std::fs::remove_file(path).unwrap()
                } else {
                    let mut bytes = std::fs::read(&path).unwrap();
                    bytes.truncate(bytes.len() / 2);
                    std::fs::write(path, bytes).unwrap();
                }
                assert!(s.can_continue(0));
                s.retry_turn(0, false);
                assert_eq!(server.log.lock().unwrap().opens.len(), 1);
                s.retry_turn(0, true);
                until(&mut s, |s| !s.chat.is_working());
                assert_eq!(server.log.lock().unwrap().opens.len(), 2);
                assert_eq!(s.history.project().title, "Summer lights");
                assert_ne!(s.chat.chats.now().session(Agent::Emotion).unwrap().id, id);
                s.undo();
                continue;
            }
            if mode == "emotion-twice" {
                until(&mut s, |s| {
                    s.chat
                        .chats
                        .now()
                        .outcomes
                        .first()
                        .and_then(|o| o.charge.as_ref())
                        .is_some_and(|c| c.amount == Some(1240))
                });
                let log = server.log.lock().unwrap();
                assert_eq!(log.opens.len(), 3);
                assert!(log.opens.iter().all(|k| k == &log.opens[0]));
                assert_eq!(log.calls, 0);
                assert!(s.can_continue(0));
                continue;
            }
            if mode == "emotion-question" {
                until(&mut s, Studio::questions_left);
                assert!(s.panels.chat_open && s.panels.prefers_chat, "choice hidden");
                crate::ai::bridge::check_parity(&mut s);
                s.answer("Blue".into());
            }
            if mode == "emotion-comments" {
                until(&mut s, |_| server.log.lock().unwrap().calls > 0);
                let id = s.projects.open.clone();
                let other = s
                    .projects
                    .library()
                    .create(&emotion_project::Project::new("Other"))
                    .unwrap();
                s.open_project(&other);
                assert_eq!(s.projects.open, other);
                assert!(!s.chat.is_working());
                s.open_project(&id);
                assert!(s.chat.is_working(), "it went on meanwhile");
                s.send_message("Next".into());
                assert!(s.chat.local.outgoing.is_none(), "Always allow starts on");
                assert_eq!(s.chat.queue.len(), 1);
                s.set_project_trusted(false);
                assert!(s.chat.is_working());
                assert!(s.chat.queue.is_empty());
                assert_eq!(s.chat.chats.now().waiting[0].words, "Next");
                s.send_waiting();
                assert!(s.chat.local.outgoing.is_some());
                s.trust_and_send();
                assert!(s.project_trusted());
                assert_eq!(s.chat.queue.len(), 1);
                s.set_project_trusted(false);
                assert!(s.chat.queue.is_empty());
                assert_eq!(s.chat.chats.now().waiting[0].words, "Next");
                s.send_waiting();
                assert!(s.chat.local.outgoing.is_some());
                s.allow_agent_turn();
                assert!(
                    !s.project_trusted(),
                    "Allow once must not turn on Always allow"
                );
                assert_eq!(s.chat.queue.len(), 1);
                s.close_chat();
                assert!(!s.chat.is_working());
                assert_eq!(s.chat.chats.now().waiting[0].words, "Next");
            }
            until(&mut s, |s| {
                !s.chat.is_working() && s.chat.emotion.pending.is_empty()
            });
            assert_eq!(server.log.lock().unwrap().opens.len(), 1);
            if mode == "emotion-review" {
                assert!(s.chat.local.agent_export);
                assert!(s.chat.chats.now().pending.is_empty());
                assert_eq!(s.history.project(), &before);
            }
            if matches!(mode, "emotion-budget" | "emotion-resume") {
                assert!(s.can_continue(0));
                assert!(
                    s.chat.chats.now().waiting.is_empty(),
                    "Don't bundle a possibly billed request into the next message"
                );
                let id = s
                    .chat
                    .chats
                    .now()
                    .session(Agent::Emotion)
                    .unwrap()
                    .id
                    .clone();
                s.retry_turn(0, false);
                assert_eq!(server.log.lock().unwrap().opens.len(), 1);
                s.retry_turn(0, true);
                until(&mut s, |s| !s.chat.is_working());
                assert_eq!(server.log.lock().unwrap().opens.len(), 2);
                assert_eq!(s.chat.chats.now().session(Agent::Emotion).unwrap().id, id);
                assert_eq!(s.history.project().title, "Summer lights");
                if mode == "emotion-resume" {
                    s.undo();
                    continue;
                }
            }
            if mode == "emotion-ability" {
                assert_eq!(s.history.project().clips.len(), before.clips.len() + 3);
            }
            if matches!(
                mode,
                "emotion-ability" | "emotion-ready" | "emotion-busy" | "emotion-budget"
            ) {
                let chat = s.chat.chats.now();
                assert!(chat.waiting.is_empty());
                assert!(!chat.went_wrong(chat.outcomes[0].items.clone()));
                assert_eq!(s.history.project().title, "Summer lights");
                s.undo();
                assert_eq!(s.history.project(), &before);
                if mode == "emotion-ready" {
                    check_delayed_sends(&mut s);
                    assert_eq!(server.log.lock().unwrap().opens.len(), 1);
                    check_queue_elsewhere(&mut s, &server);
                }
            } else if mode.starts_with("refuse") {
                assert_eq!(s.chat.chats.now().waiting[0].words, "Rename");
            } else if mode == "emotion-broken" {
                assert_eq!(s.history.project(), &before);
            }
        }
        speech_outage(&mut s);
        agent_speech(&mut s);
    }
}
