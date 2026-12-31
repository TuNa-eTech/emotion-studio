//! The whole way through the app: a video, a template of it, an agent and the form.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use emotion_agent::{Agent, Run};
use emotion_project::{Asset, Content, Media, Track};

use super::*;
use crate::chat::Working;
use crate::templates::View;
use crate::templates::form::Stage;

/// Runs a test in a process of its own, as the app reads its folders from the environment.
fn alone(name: &str, run: impl FnOnce(PathBuf)) {
    const HOME: &str = "EMOTION_TEST_TEMPLATE_HOME";
    if let Some(home) = std::env::var_os(HOME) {
        return run(home.into());
    }
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .env("HOME", home)
        .env("LOCALAPPDATA", home)
        .env("XDG_DATA_HOME", home)
        .env(HOME, home)
        .env("EMOTION_STUDIO_ENGINE", home.join("missing-engine"))
        .env("RUNE_PREFS_DIR", home.join("prefs"))
        .env("EMOTION_STUDIO_LIBRARY", home.join("projects"))
        .args([
            "--exact",
            &format!("templates::agent::tests::{name}"),
            "--nocapture",
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

fn until(s: &mut Studio, what: &str, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(s) {
        assert!(start.elapsed() < Duration::from_secs(60), "no {what}");
        s.poll_templates();
        s.poll_media();
        s.poll_chat();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn picture(folder: &Path, name: &str, shade: u8) -> PathBuf {
    let path = folder.join(name);
    let pixel = image::Rgb([shade, 80, 200 - shade]);
    image::RgbImage::from_pixel(270, 480, pixel)
        .save(&path)
        .unwrap();
    path
}

fn shown(asset: &Asset) -> Content {
    Content::Image {
        asset: asset.id.clone(),
        x: 0.0,
        y: 0.0,
        width: 1080.0,
        height: 1920.0,
    }
}

fn clip(id: &str, track: &str, content: Content) -> emotion_project::Clip {
    emotion_project::Clip {
        id: id.into(),
        track: track.into(),
        label: id.into(),
        start: 0,
        duration: 90,
        content,
        motion: [[0.0; 2]; 2],
        fade: [0, 0],
    }
}

/// A finished video: footage, a title and a line on a locked track.
fn video(s: &mut Studio, home: &Path) {
    let id = s.projects.create("Áo khoác").unwrap();
    let library = s.projects.library().clone();
    let old = picture(home, "old.png", 10);
    let asset = crate::importer::import(&library, &id, 30, &old, None).unwrap();
    let mut doc = library.load(&id).unwrap();
    doc.size = Size::Portrait;
    doc.tracks = ["footage", "title", "brand"]
        .map(|id| Track {
            id: id.into(),
            name: id.into(),
            locked: id == "brand",
            ..Track::default()
        })
        .into();
    let words = |text: &str, y: f32| Content::Text {
        x: 540.0,
        y,
        size: 80.0,
        fill: "#ffffff".into(),
        text: text.into(),
        font: None,
    };
    doc.clips = vec![
        clip("shot", "footage", shown(&asset)),
        clip("name", "title", words("Áo khoác Mây", 300.0)),
        clip("call", "brand", words("Đặt hàng hôm nay", 1700.0)),
    ];
    doc.assets.push(asset);
    doc.duration = 90;
    doc.check().unwrap();
    library.save(&id, &doc).unwrap();
    s.visit(&id);
    assert_eq!(s.projects.open, id);
}

use emotion_project::Size;

fn plan(s: &Studio) -> String {
    let found = emotion_project::template::items(
        s.history.project(),
        &emotion_project::template::Seen::default(),
    );
    let part = |clip: &str| {
        let item = found.iter().find(|i| i.clips.contains(&clip.to_owned()));
        item.unwrap().id.clone()
    };
    json!({
        "name": "Quảng cáo", "about": "Một sản phẩm", "length": "fixed",
        "items": {
            part("shot"): {"role": "replace", "slot": "product", "name": "Cảnh sản phẩm"},
            part("name"): {"role": "replace", "slot": "headline", "name": "Tên sản phẩm"},
            part("call"): {"role": "keep", "follow": "end"},
        }
    })
    .to_string()
}

/// A template of a new video, saved by the person.
fn saved(s: &mut Studio, home: &Path) -> String {
    video(s, home);
    let words = plan(s);
    begin(s);
    let told = s.template_command(&["save"], &words, None).unwrap();
    assert_eq!(told["status"], "awaiting_review", "{told}");
    end(s);
    s.show_review();
    until(s, "check", |s| {
        s.templates.review.as_ref().is_some_and(|r| r.can_save())
    });
    s.save_template();
    until(s, "saved template", |s| s.templates.review.is_none());
    assert_eq!(s.templates.error, None);
    s.templates.catalog.templates[0].id.clone()
}

/// An agent's turn, without an agent.
fn begin(s: &mut Studio) {
    let folder = s.projects.library().folder(&s.projects.open);
    let folder = folder.canonicalize().unwrap();
    s.save();
    s.projects.saver.flush();
    let before = s.history.project().clone();
    let known = s.known(&before);
    emotion_library::keep_before(&folder, &known).unwrap();
    s.chat.working = Some(Working {
        snapshot: Instant::now(),
        agent: Agent::Claude,
        run: Run::native(
            || {},
            |link| {
                while !link.stopped() {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Ok(())
            },
        ),
        watcher: Watcher::spawn(folder, known, None),
        before,
        prompt: String::new(),
        asked: 0,
        fixes: 0,
        since: Instant::now(),
        seconds: 0,
    });
}

fn end(s: &mut Studio) {
    s.chat.working.as_ref().unwrap().run.stop();
    until(s, "end of the turn", |s| !s.chat.is_working());
    s.projects.saver.flush();
}

/// The CLI receives a report. Studio has already written and confirmed a real fill.
fn fill(s: &mut Studio, template: &str, asset: &str, words: &str, dry: bool) -> Value {
    let body = json!({"template": template, "dry": dry, "slots": {
        "product": {"asset": asset}, "headline": {"text": words}
    }});
    let reply = s
        .template_command(&["fill"], &body.to_string(), None)
        .unwrap();
    assert!(reply.get("filled").is_none() && reply.get("scenes").is_none());
    reply
}

fn texts(s: &Studio) -> Vec<String> {
    let mut clips: Vec<_> = s.history.project().clips.iter().collect();
    // From the bottom track up reads better than by id.
    clips.sort_by_key(|c| s.history.project().track_index(&c.track));
    let clips = clips.into_iter();
    clips
        .filter_map(|c| c.content.text().map(String::from))
        .collect()
}

#[test]
fn an_agent_cannot_save_a_template_by_itself() {
    alone("an_agent_cannot_save_a_template_by_itself", |home| {
        let mut s = Studio::new();
        video(&mut s, &home);
        assert!(s.project_trusted(), "Always allow is on");
        let words = plan(&s);
        begin(&mut s);
        let facts = s.template_command(&["facts"], "", None).unwrap();
        assert!(text(&facts).contains("Đặt hàng hôm nay"));
        let told = s.template_command(&["save"], &words, None).unwrap();
        assert_eq!(told["status"], "awaiting_review", "{told}");
        end(&mut s);
        let kept = |s: &Studio| {
            s.projects
                .library()
                .templates()
                .list()
                .unwrap()
                .templates
                .len()
        };
        assert_eq!(kept(&s), 0);
        assert!(s.templates.waits().is_some());
        // Nobody pressed Save, and a press before the check does nothing either.
        s.save_template();
        assert_eq!(kept(&s), 0);

        s.show_review();
        until(&mut s, "check", |s| {
            s.templates.review.as_ref().is_some_and(|r| r.can_save())
        });
        // Another proposal cannot replace what the person looks at.
        begin(&mut s);
        let error = s.template_command(&["save"], &words, None).unwrap_err();
        assert!(error.contains("already checking"), "{error}");
        end(&mut s);
        s.save_template();
        until(&mut s, "saved template", |s| s.templates.review.is_none());
        assert_eq!(kept(&s), 1);
        assert_eq!(s.templates.view, View::List);
    });
}

#[test]
fn a_changed_project_needs_a_new_check() {
    alone("a_changed_project_needs_a_new_check", |home| {
        let mut s = Studio::new();
        video(&mut s, &home);
        s.template_from_project();
        let ready = |s: &Studio| {
            let review = s.templates.review.as_ref();
            review.is_some_and(|r| r.is_checked() && !r.reading)
        };
        until(&mut s, "check", ready);
        let review = s.templates.review.as_mut().unwrap();
        let shot = review.rows.iter().position(|r| r.item.clips == ["shot"]);
        review.rows[shot.unwrap()].name = rune::TextEdit::new("Cảnh sản phẩm");
        until(&mut s, "second check", ready);

        s.edit(
            "Delete",
            [emotion_project::Edit::Remove {
                clip: "name".into(),
            }],
        );
        assert!(!s.review_is_current());
        s.save_template();
        assert_eq!(
            s.templates.error.as_deref(),
            Some(super::super::review::CHANGED)
        );
        assert!(
            s.projects
                .library()
                .templates()
                .list()
                .unwrap()
                .templates
                .is_empty()
        );
        s.check_again();
        until(&mut s, "new check", ready);
        let review = s.templates.review.as_ref().unwrap();
        assert_eq!(review.rows.len(), 2);
        let shot = review.rows.iter().find(|r| r.item.clips == ["shot"]);
        assert_eq!(shot.unwrap().name.text, "Cảnh sản phẩm", "choices stay");
    });
}

#[test]
fn filling_a_template_is_one_step() {
    alone("filling_a_template_is_one_step", |home| {
        let mut s = Studio::new();
        let template = saved(&mut s, &home);
        let id = s.projects.create("Túi").unwrap();
        s.visit(&id);
        let new = picture(&home, "new.png", 120);
        s.import(vec![new], crate::importer::Then::Nothing);
        until(&mut s, "import", |s| s.history.project().assets.len() == 1);
        let asset = s.history.project().assets[0].id.clone();
        begin(&mut s);

        let catalog = s.template_command(&["list"], "", None).unwrap();
        assert!(text(&catalog).contains(&template));
        let shown = s.template_command(&["show", &template], "", None).unwrap();
        assert!(text(&shown).contains("slot headline"));
        assert!(!text(&shown).contains(".templates"));
        assert!(s.template_command(&["filled"], "", None).is_err());

        let long = "Một cái tên dài hơn hẳn bề ngang của khung hình dọc này";
        let told = fill(&mut s, &template, &asset, long, false);
        assert_eq!(told["status"], "checked", "{told}");
        assert!(
            told["report"].as_str().unwrap().contains("px wide"),
            "{told}"
        );
        assert!(s.history.project().clips.is_empty());
        let told = fill(&mut s, &template, &asset, "Túi Mây", true);
        assert_eq!(told["status"], "checked", "{told}");
        assert!(s.history.project().clips.is_empty());

        fill(&mut s, &template, &asset, "Túi Mây", false);
        assert_eq!(texts(&s), ["Túi Mây", "Đặt hàng hôm nay"]);
        // Again in the same turn: other words, not a second timeline.
        fill(&mut s, &template, &asset, "Túi Gió", false);
        assert_eq!(texts(&s), ["Túi Gió", "Đặt hàng hôm nay"]);
        assert!(s.history.project().is_locked("brand"));

        // The locked line is as safe as any other from here on.
        let library = s.projects.library().clone();
        let mut doc = library.load(&id).unwrap();
        doc.clips.retain(|c| c.id != "call");
        library.save(&id, &doc).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        s.poll_chat();
        assert_eq!(texts(&s), ["Túi Gió", "Đặt hàng hôm nay"]);
        end(&mut s);

        s.undo();
        let doc = s.history.project();
        assert!(doc.clips.is_empty(), "one step takes it all back");
        assert!(doc.asset(&asset).is_some(), "media stays");
    });
}

#[test]
fn a_form_makes_a_project_for_each_file_that_fits() {
    alone("a_form_makes_a_project_for_each_file_that_fits", |home| {
        let mut s = Studio::new();
        let template = saved(&mut s, &home);
        let before = s.projects.entries.len();
        s.use_template(&template);
        let files = [("a.png", 40), ("b.png", 90)].map(|(n, c)| picture(&home, n, c));
        s.drop_on_template(files.into());
        let form = s.templates.form.as_mut().unwrap();
        assert_eq!(form.rows.len(), 2);
        assert_eq!(form.rows[1].title.text, "b");
        // Only the first gets its words, so only the first can be made.
        let words = |row: &mut super::super::form::Row, text: &str| {
            row.fields.get_mut("headline").unwrap().words = rune::TextEdit::new(text);
        };
        words(&mut form.rows[0], "Áo Gió");
        let checked = |s: &Studio| {
            let form = s.templates.form.as_ref().unwrap();
            !form.is_busy() && form.rows.iter().all(|r| r.report().is_some())
        };
        until(&mut s, "check", checked);
        let form = s.templates.form.as_ref().unwrap();
        assert!(form.rows[0].can_make(), "{:?}", form.rows[0].report());
        assert!(!form.rows[1].can_make());
        s.make_from_template();
        let made = |s: &Studio, row: usize| {
            matches!(
                s.templates.form.as_ref().unwrap().rows[row].stage,
                Stage::Made(_)
            )
        };
        until(&mut s, "first project", |s| made(s, 0) && checked(s));
        assert_eq!(s.projects.entries.len(), before + 1);
        words(&mut s.templates.form.as_mut().unwrap().rows[1], "Áo Nắng");
        until(&mut s, "check", checked);
        s.make_from_template();
        until(&mut s, "second project", |s| made(s, 1));
        let Stage::Made(id) = &s.templates.form.as_ref().unwrap().rows[1].stage else {
            unreachable!()
        };
        let id = id.clone();
        // Deleting the template is no business of the video.
        s.trash_template(&template, true);
        s.visit(&id);
        assert_eq!(texts(&s), ["Áo Nắng", "Đặt hàng hôm nay"]);
        let asset = &s.history.project().assets[0];
        assert!(matches!(asset.media, Media::Image { .. }));
        assert!(s.projects.files().asset(asset).is_file());
    });
}

#[test]
fn emotion_and_a_cli_agent_make_the_same_video() {
    alone("emotion_and_a_cli_agent_make_the_same_video", |home| {
        let mut s = Studio::new();
        let template = saved(&mut s, &home);
        let id = s.projects.create("Túi").unwrap();
        s.visit(&id);
        let new = picture(&home, "new.png", 120);
        s.import(vec![new], crate::importer::Then::Nothing);
        until(&mut s, "import", |s| s.history.project().assets.len() == 1);
        let asset = s.history.project().assets[0].id.clone();
        begin(&mut s);
        fill(&mut s, &template, &asset, "Túi Mây", false);
        end(&mut s);
        let theirs = Project::clone(s.history.project());
        assert_eq!(theirs.clips.len(), 3);
        s.undo();
        assert!(s.history.project().clips.is_empty());

        // Emotion works on a draft in memory, which Studio reads instead of the file.
        begin(&mut s);
        let mut draft = Project::clone(s.history.project());
        let body = json!({"template": template, "slots": {
            "product": {"asset": asset}, "headline": {"text": "Túi Mây"}
        }})
        .to_string();
        let reply = s.template_command(&["fill"], &body, Some(&draft)).unwrap();
        // The draft it was made for is not the one it goes into.
        let mut other = draft.clone();
        other.background = "#ffffff".into();
        assert_eq!(apply(&mut other, &reply).unwrap_err(), CHANGED);
        assert!(other.clips.is_empty());
        let told = apply(&mut draft, &reply).unwrap();
        assert!(told.starts_with("Applied."), "{told}");
        assert!(same_video(&draft, &theirs));
        end(&mut s);
    });
}

#[test]
fn another_file_keeps_the_place_of_a_clip() {
    alone("another_file_keeps_the_place_of_a_clip", |home| {
        let mut s = Studio::new();
        video(&mut s, &home);
        let before = s.history.project().clone();
        let new = picture(&home, "new.png", 200);
        let replace = crate::importer::Then::Replace {
            clip: "shot".into(),
        };
        s.import(vec![new], replace);
        until(&mut s, "import", |s| s.history.project().assets.len() == 2);
        let doc = s.history.project().clone();
        let (old, now) = (before.clip("shot").unwrap(), doc.clip("shot").unwrap());
        assert_eq!((old.start, old.duration), (now.start, now.duration));
        assert_ne!(old.content.asset(), now.content.asset());
        assert_eq!(doc.clips.len(), before.clips.len());
        s.undo();
        let back = s.history.project().clip("shot").unwrap();
        assert_eq!(back.content, old.content, "one step");
    });
}

#[cfg(unix)]
#[test]
fn cli_measure_uses_private_runtime_and_returns_only_report() {
    use std::fs;
    use std::os::unix::{fs::PermissionsExt, net::UnixStream};

    alone(
        "cli_measure_uses_private_runtime_and_returns_only_report",
        |home| {
            let mut s = Studio::new();
            let id = s.projects.create("Measurements").unwrap();
            let library = s.projects.library().clone();
            let folder = library.folder(&id).canonicalize().unwrap();
            let mut doc = library.load(&id).unwrap();
            let asset = Asset {
                id: "sample".into(),
                name: "sample.wav".into(),
                file: "sample.wav".into(),
                media: Media::Audio { frames: 30 },
            };
            let source = library.files(&id).asset(&asset);
            fs::create_dir_all(source.parent().unwrap()).unwrap();
            fs::write(&source, b"mock audio").unwrap();
            doc.assets.push(asset);
            library.save(&id, &doc).unwrap();
            s.visit(&id);
            begin(&mut s);
            let runtime = home.join("private-media");
            fs::create_dir(&runtime).unwrap();
            let ffmpeg = runtime.join("ffmpeg");
            fs::write(
                &ffmpeg,
                "#!/bin/sh\nprintf '\\000\\000\\000\\000\\000\\000\\000\\000'\n",
            )
            .unwrap();
            fs::set_permissions(&ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();
            s.chat.choice.access.runtimes[crate::models::runtime::MEDIA] = Some(runtime);
            let dir = tempfile::tempdir().unwrap();
            let socket = dir.path().join("ai.sock");
            s.ai.bridge = Some(bridge::Bridge::open(dir, folder.clone()));
            let mut measure = || {
                let mut stream = UnixStream::connect(&socket).unwrap();
                serde_json::to_writer(
                    &mut stream,
                    &json!({"folder":folder, "args":["template","measure","sample"],"body":""}),
                )
                .unwrap();
                stream.shutdown(std::net::Shutdown::Write).unwrap();
                let start = Instant::now();
                while !s.poll_bridge() {
                    assert!(start.elapsed() < Duration::from_secs(3));
                    std::thread::sleep(Duration::from_millis(2));
                }
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                serde_json::from_reader::<_, Answer<String>>(stream).unwrap()
            };
            let reply = parse(&measure().unwrap()).unwrap();
            assert!(
                reply["report"].as_str().unwrap().contains("Loudest"),
                "{reply}"
            );
            assert_eq!(reply.as_object().unwrap().len(), 1);
            fs::remove_file(&source).unwrap();
            std::os::unix::fs::symlink(&ffmpeg, &source).unwrap();
            assert!(measure().is_err());
            end(&mut s);
        },
    );
}
