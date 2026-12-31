use super::*;

#[test]
fn looking_at_a_cover_with_no_frames_does_not_panic() {
    let run = Run::native(
        || {},
        |link| {
            let mut project = Project::new("Empty");
            project.duration = 0;
            project.cover = Some(emotion_project::Cover::default());
            let mut draft = project.clone();
            let mut host = Studio {
                mode: Mode::Normal,
                log: Log::default(),
                folder: PathBuf::new(),
            };
            let stop = Stop {
                link,
                now: Instant::now,
                deadline: Instant::now() + Duration::from_secs(2),
            };
            let mut parts = vec![];
            let mut context = tools::Context {
                draft: &mut draft,
                good: &project,
                host: &mut host,
                stop: &stop,
                pictures: &mut parts,
                waited: Duration::ZERO,
                limit: 12,
                vision: true,
            };
            let look = tools::catalog(true)
                .into_iter()
                .find(|tool| tool.name == "look")
                .unwrap();
            match (look.run)(&mut context, &json!({"cover":true})) {
                Ok(_) => assert!(parts[0]["text"].as_str().unwrap().contains("0f")),
                Err(message) => assert!(message.contains("frame")),
            }
            Ok(())
        },
    );
    super::stream::wait_ok(run);
}

fn attachment(label: &str, mime: &str, bytes: Vec<u8>) -> (String, Picture) {
    (
        label.into(),
        Picture {
            mime: mime.into(),
            bytes,
        },
    )
}

#[test]
fn attachments_follow_the_snapshot_and_only_text_survives_resume() {
    let case = Case::new(sample(1));
    let mut request = case.request();
    request.pictures = vec![
        attachment("Marked frame", "image/jpeg", vec![1, 2, 3]),
        attachment("Reference", "image/webp", vec![4, 5, 6]),
    ];
    let first = case.play(
        Script::new(vec![vec![tool("look", json!({"frames":[5]}))]]),
        request,
    );
    let message = &first.log.calls[0].messages[1];
    let parts = message["content"].as_array().unwrap();
    assert_eq!(parts.len(), 5);
    let words = parts[0]["text"].as_str().unwrap();
    assert!(words.starts_with("Rename this project"));
    assert!(words.contains("Card 0"));
    assert_eq!(parts[1], json!({"type":"text","text":"Marked frame"}));
    assert_eq!(parts[2]["image_url"]["url"], "data:image/jpeg;base64,AQID");
    assert_eq!(parts[3]["text"], "Reference");
    assert_eq!(parts[4]["image_url"]["url"], "data:image/webp;base64,BAUG");
    assert_eq!(first.log.calls[1].messages[1], *message);

    let history = history::load(&case.request().folder, &first.session())
        .unwrap()
        .last;
    assert_eq!(history[0], json!({"role":"user","content":words}));
    assert_eq!(history.iter().filter(|m| m["role"] == "user").count(), 1);
    assert!(!json!(history).to_string().contains("base64"));
    let mut next = case.request();
    next.session = Some(first.session());
    let second = case.play(Script::default(), next);
    assert_eq!(
        second.log.calls[0].messages[1]["content"],
        case.request().prompt
    );
    assert!(!json!(second.log.calls[0]).to_string().contains("image_url"));
}

#[test]
fn no_vision_names_unseen_pictures_on_one_line() {
    let case = Case::new(sample(1));
    let mut request = case.request();
    request.pictures = vec![
        attachment("First\nframe", "image/png", vec![0]),
        attachment("Last frame", "image/jpeg", vec![1]),
    ];
    let report = case.play(
        Script {
            no_vision: true,
            ..Default::default()
        },
        request,
    );
    let call = &report.log.calls[0];
    let words = call.messages[1]["content"].as_str().unwrap();
    assert!(words.contains("Card 0"));
    assert_eq!(
        words.lines().last(),
        Some("The model cannot see these pictures: First frame, Last frame")
    );
    assert!(!call.tools.iter().any(|t| t["function"]["name"] == "look"));
    assert!(!words.contains("base64"));
}

#[test]
fn shortening_keeps_the_actual_question_without_the_pictures() {
    let case = Case::new(sample(1));
    let mut request = case.request();
    request
        .pictures
        .push(attachment("Mark", "image/png", vec![1]));
    let model = Script {
        replies: [Err(busy(Code::ContextTooLong, false))].into(),
        ..Default::default()
    };
    let report = case.play(model, request);
    let original = &report.log.calls[0].messages[1]["content"][0]["text"];
    assert_eq!(report.log.calls[1].messages[1]["content"], *original);
    assert!(original.as_str().unwrap().contains("Card 0"));
}

#[test]
fn oversized_or_unsupported_pictures_never_reach_a_call() {
    let case = Case::new(sample(1));
    for pictures in [
        vec![attachment(
            "Large",
            "image/png",
            vec![0; 2 * 1024 * 1024 + 1],
        )],
        vec![attachment("Bad", "image/gif", vec![0])],
        vec![
            attachment("First", "image/png", vec![1]),
            attachment("Second", "image/png", vec![2]),
        ],
    ] {
        let mut request = case.request();
        request.limits.pictures = 1;
        request.pictures = pictures;
        let report = case.play(Script::default(), request);
        assert!(report.log.calls.is_empty());
        assert_eq!(report.log.finishes, [Outcome::Failed]);
        assert!(matches!(
            report.events.last(),
            Some(Event::Ended(Err(Failure::Other(_))))
        ));
    }
}

#[test]
fn cover_of_an_empty_timeline_can_still_be_shown() {
    let mut project = Project::new("Empty");
    project.cover = Some(emotion_project::Cover {
        frame: 0,
        ..Default::default()
    });
    let case = Case::new(project);
    let report = case.play(
        Script::new(vec![vec![tool("look", json!({"cover":true}))]]),
        case.request(),
    );
    assert!(report.results(1)[0].contains("Pictures follow"));
    let parts = &report.log.calls[1].messages.last().unwrap()["content"];
    assert!(parts[0]["text"].as_str().unwrap().contains("Cover 0f"));
    assert_eq!(parts[1]["type"], "image_url");
}
