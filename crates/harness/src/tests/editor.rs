use super::*;

struct EditorHost {
    folder: PathBuf,
    budget: Duration,
    waiting: Option<mpsc::Sender<()>>,
    builds: usize,
    published: usize,
}
impl Host for EditorHost {
    fn editor(&mut self) -> Option<&mut dyn Editor> {
        Some(self)
    }
    fn build(&mut self, _: &Project, _: &Stop<'_>) -> Result<(), String> {
        self.builds += 1;
        Ok(())
    }
    fn still(&mut self, _: &Project, _: &Shot, _: &Stop<'_>) -> Result<Picture, String> {
        unreachable!()
    }
}
impl Editor for EditorHost {
    fn wait_budget(&mut self) -> &mut Duration {
        &mut self.budget
    }
    fn operations(&mut self, held: u64) -> (String, bool) {
        assert_eq!(held, 100);
        ("title".into(), self.waiting.is_some())
    }
    fn invoke(
        &mut self,
        args: &[&str],
        body: &str,
        draft: &mut Project,
        _: &Stop<'_>,
    ) -> Result<String, String> {
        if let ["fonts", "release", ids @ ..] = args {
            draft.release_fonts(ids);
            return Ok("released".into());
        }
        if args == ["status", "7"] {
            self.waiting.as_ref().unwrap().send(()).unwrap();
            return Ok(json!([{"state":"Running"}]).to_string());
        }
        if args == ["template", "fill"] {
            draft.tracks = vec![emotion_project::Track {
                id: "kept".into(),
                name: "Kept".into(),
                locked: true,
                ..Default::default()
            }];
            draft.clips = vec![emotion_project::Clip {
                id: "order".into(),
                track: "kept".into(),
                label: "Order".into(),
                start: 0,
                duration: 60,
                content: emotion_project::Content::Text {
                    style: Default::default(),
                    x: 960.0,
                    y: 500.0,
                    size: 90.0,
                    fill: "#ffffff".into(),
                    text: "Order now".into(),
                    font: Some("a".repeat(64)),
                },
                motion: [[0.0; 2]; 2],
                fade: [0, 0],
            }];
            draft.settle();
            return Ok("filled".into());
        }
        assert_eq!(args, ["tools", "run"]);
        let value: Value = serde_json::from_str(body).unwrap();
        if let Some(id) = value["text"].as_str() {
            let mut disk: Project =
                serde_json::from_slice(&fs::read(self.folder.join("project.json")).unwrap())
                    .unwrap();
            disk.assets.push(emotion_project::Asset {
                id: id.into(),
                file: format!("{id}.png"),
                name: id.into(),
                media: emotion_project::Media::Image {
                    width: 1,
                    height: 1,
                },
            });
            emotion_library::save_project(&self.folder, &disk).unwrap();
        } else {
            assert_eq!(draft.title, "Spring");
            assert!(draft.asset("early").is_some());
            draft.title.push('!');
        }
        Ok("ok".into())
    }
    fn published(&mut self, saved: &Project, _: &Stop<'_>) {
        if saved.clip("order").is_some() {
            self.published += 1;
            return;
        }
        assert_eq!(saved.title, "Spring!");
        assert!(saved.asset("late").is_some());
        self.published += 1;
    }
    fn asset(&self, _: &Project, _: &str, _: f64) -> Result<Picture, String> {
        unreachable!()
    }
}

#[test]
fn edits_merge_media_before_and_after_and_publish_once() {
    let c = Case::new(Project::new("Before"));
    let req = c.request();
    let mut script = Script::new(vec![vec![
        tool("run_tool", json!({"text":"early"})),
        title("Spring"),
        tool("run_tool", json!({})),
        tool("run_tool", json!({"text":"late"})),
    ]]);
    let mut host = EditorHost {
        folder: req.folder.clone(),
        budget: Duration::ZERO,
        waiting: None,
        builds: 0,
        published: 0,
    };
    let (tx, rx) = mpsc::channel();
    let _run = Run::native(
        || {},
        move |link| {
            let result = run(link, &mut script, &mut host, req);
            tx.send((host, script.log)).unwrap();
            result
        },
    );
    let (host, log) = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let log = log.lock().unwrap();
    assert_eq!((host.builds, host.published, log.saves), (1, 1, 1));
    assert!(
        !log.calls[0]
            .tools
            .iter()
            .any(|t| t["function"]["name"] == "generate")
    );
    assert_eq!(log.calls[0].tools, log.calls[1].tools);
    let doc = c.lib.load(&c.id).unwrap();
    assert_eq!(doc.title, "Spring!");
    assert!(doc.asset("early").is_some() && doc.asset("late").is_some());
}

#[test]
fn a_filled_template_brings_its_font_and_its_locked_track() {
    let c = Case::new(Project::new("Before"));
    let req = c.request();
    let change = |field: Value| {
        let edit = json!({"op":"set","id":"order","fields":field});
        tool("edit_project", json!({"edits":[edit]}))
    };
    let mut script = Script::new(vec![
        vec![tool("template", json!({"action":"fill","body":{}}))],
        vec![change(json!({"start": 30}))],
    ]);
    let mut host = EditorHost {
        folder: req.folder.clone(),
        budget: Duration::ZERO,
        waiting: None,
        builds: 0,
        published: 0,
    };
    let (tx, rx) = mpsc::channel();
    let _run = Run::native(
        || {},
        move |link| {
            let result = run(link, &mut script, &mut host, req);
            tx.send(host).unwrap();
            result
        },
    );
    let host = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(host.published, 1);
    let doc = c.lib.load(&c.id).unwrap();
    assert!(doc.tracks[0].locked);
    let clip = doc.clip("order").unwrap();
    assert_eq!(clip.start, 0, "a locked track of the template is safe");
}

#[test]
fn text_leaves_its_brand_font_once_it_is_released() {
    let mut base = Project::demo();
    let brand = "a".repeat(64);
    let mut copy = base.clip("title").unwrap().clone();
    copy.id = "order".into();
    copy.start = base.duration;
    base.clips.push(copy);
    for clip in &mut base.clips {
        clip.content.set_font(Some(&brand));
    }
    base.settle();
    let c = Case::new(base);
    let req = c.request();
    let plain = |id: &str| edit(json!({"op":"set","id":id,"fields":{"font":null}}));
    let mut script = Script::new(vec![
        vec![plain("title")],
        vec![tool("fonts", json!({"action":"release","ids":["title"]}))],
        vec![plain("order")],
    ]);
    let mut host = EditorHost {
        folder: req.folder.clone(),
        budget: Duration::ZERO,
        waiting: None,
        builds: 0,
        published: 0,
    };
    let (tx, rx) = mpsc::channel();
    let _run = Run::native(
        || {},
        move |link| {
            let result = run(link, &mut script, &mut host, req);
            tx.send(host).unwrap();
            result
        },
    );
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(3)).unwrap().published,
        1
    );
    let doc = c.lib.load(&c.id).unwrap();
    let font = |id: &str| doc.clip(id).unwrap().content.font();
    assert_eq!((font("title"), font("order")), (None, Some(brand.as_str())));
}

#[test]
fn stop_interrupts_media_wait_without_a_second_submission() {
    let c = Case::new(Project::new("Before"));
    let req = c.request();
    let mut script = Script::new(vec![vec![tool(
        "generate",
        json!({"action":"wait","id":"7"}),
    )]]);
    let (tx, rx) = mpsc::channel();
    let mut host = EditorHost {
        folder: req.folder.clone(),
        budget: Duration::from_secs(300),
        waiting: Some(tx),
        builds: 0,
        published: 0,
    };
    let (done, ended) = mpsc::channel();
    let run = Run::native(
        || {},
        move |link| {
            let result = run(link, &mut script, &mut host, req);
            done.send(matches!(result, Err(Failure::Stopped))).unwrap();
            result
        },
    );
    rx.recv_timeout(Duration::from_secs(3)).unwrap();
    run.stop();
    assert!(ended.recv_timeout(Duration::from_secs(1)).unwrap());
    assert!(rx.try_recv().is_err());
}
