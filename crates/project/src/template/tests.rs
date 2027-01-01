use proptest::prelude::*;

use super::*;
use crate::{Media, Prop, Props};

const FPS: u32 = 30;

fn video(id: &str, name: &str, size: [u32; 2], seconds: u32) -> Asset {
    let media = Media::Video {
        width: size[0],
        height: size[1],
        turn: 0,
        frames: seconds * FPS,
        sound: true,
    };
    asset(id, name, media)
}

fn asset(id: &str, name: &str, media: Media) -> Asset {
    Asset {
        id: id.into(),
        name: name.into(),
        file: format!("{id}.bin"),
        media,
    }
}

fn sound(id: &str, name: &str, seconds: u32) -> Asset {
    let frames = seconds * FPS;
    asset(id, name, Media::Audio { frames })
}

fn text(words: &str) -> Content {
    Content::Text {
        style: Default::default(),
        x: 540.0,
        y: 300.0,
        size: 96.0,
        fill: "#ffffff".into(),
        text: words.into(),
        font: None,
    }
}

fn clip(id: &str, track: &str, start: u32, duration: u32, content: Content) -> Clip {
    Clip {
        id: id.into(),
        track: track.into(),
        label: id.into(),
        start,
        duration,
        content,
        motion: [[0.0; 2]; 2],
        fade: [0, 0],
    }
}

fn from(mut content: Content, at: u32) -> Content {
    if let Content::Video { from, .. } | Content::Audio { from, .. } = &mut content {
        *from = at;
    }
    content
}

/// A 15 second ad: footage in four cuts between an opening and a call to action, under a logo
/// and a headline, over music, with captions.
fn ad() -> Project {
    let mut p = Project::new("Coat");
    p.size = Size::Portrait;
    p.background = "#102030".into();
    p.tracks = ["Music", "Footage", "Titles", "Captions", "Logo"]
        .map(|name| Track {
            id: name.to_lowercase(),
            name: name.into(),
            ..Track::default()
        })
        .into();
    p.assets = vec![
        video("coat", "IMG_2231.mov", [1080, 1920], 60),
        video("intro", "intro.mp4", [1080, 1920], 2),
        sound("beat", "beat.mp3", 92),
        asset(
            "logo",
            "logo.png",
            Media::Image {
                width: 200,
                height: 200,
            },
        ),
        video("next", "bag.mov", [1920, 1080], 120),
        sound("song", "song.mp3", 5),
    ];
    let frame = p.size.pixels();
    let shown = |id: &str| p.asset(id).unwrap().content(frame).unwrap();
    let mut clips = vec![
        clip("music", "music", 0, 450, shown("beat")),
        clip("opening", "footage", 0, 45, shown("intro")),
    ];
    for (n, (start, length, at)) in [(45, 80, 30), (125, 70, 300), (195, 90, 600), (285, 90, 900)]
        .into_iter()
        .enumerate()
    {
        let id = format!("cut-{n}");
        clips.push(clip(&id, "footage", start, length, from(shown("coat"), at)));
    }
    clips.push(clip("name", "titles", 45, 90, text("Áo khoác Mây")));
    clips.push(clip("order", "titles", 375, 75, text("Đặt hàng hôm nay")));
    for n in 0..6 {
        let id = format!("line-{n}");
        clips.push(clip(&id, "captions", 60 + n * 50, 45, text(&id)));
    }
    let mut logo = clip(
        "logo",
        "logo",
        0,
        450,
        Content::Image {
            asset: "logo".into(),
            x: 800.0,
            y: 80.0,
            width: 200.0,
            height: 200.0,
        },
    );
    logo.fade = [10, 10];
    clips.push(logo);
    p.clips = clips;
    p.duration = 450;
    p.groups = vec![vec!["name".into(), "cut-0".into(), "order".into()]];
    p.check().unwrap();
    p
}

fn seen() -> Seen {
    Seen {
        assets: [("beat", 6), ("logo", 6), ("intro", 5)]
            .map(|(id, n)| (id.into(), n))
            .into(),
        words: [("Đặt hàng hôm nay".into(), 5)].into(),
        brand: ["logo".into()].into(),
    }
}

/// The choices of a person who knows: talk decides how long the video is.
fn plan(p: &Project) -> Plan {
    let mut plan = Plan::suggested(p, &items(p, &seen()));
    plan.name = "Product ad".into();
    plan
}

fn follows(p: &Project) -> Plan {
    let mut plan = plan(p);
    plan.length = Length::Follows("main".into());
    plan
}

fn made(p: &Project, plan: &Plan) -> Template {
    let (template, report) = extract(p, plan);
    let template = template.unwrap_or_else(|| panic!("{}", report.text("Refused.")));
    template.check().unwrap();
    template
}

fn empty(p: &Project) -> Project {
    let mut base = Project::new("Next");
    base.assets.clone_from(&p.assets);
    base
}

fn with(asset: &str, parts: &[[f64; 2]], words: &str) -> Values {
    let main = Value {
        asset: Some(asset.into()),
        parts: parts.into(),
        ..Value::default()
    };
    let words = Value {
        text: Some(words.into()),
        ..Value::default()
    };
    [("main".into(), main), ("words".into(), words)].into()
}

fn named<'a>(p: &'a Project, label: &str) -> &'a Clip {
    let mut found = p.clips.iter().filter(|c| c.label == label);
    found.next().unwrap_or_else(|| panic!("no {label}"))
}

fn codes(report: &Report) -> Vec<Code> {
    report.problems.iter().map(|p| p.code).collect()
}

#[test]
fn a_cut_up_shot_is_one_part_and_captions_too() {
    let p = ad();
    let items = items(&p, &seen());
    insta::assert_snapshot!(facts(&p, &items), @r#"
    9:16, 30 fps, 0:15.0
    A  audio "beat.mp3"  0:00.0–0:15.0  whole video, sound, in 6 other projects  suggests keep, stretch
    B  video "intro.mp4"  0:00.0–0:01.5  full frame, sound, in 5 other projects  suggests keep, start
    C  video "IMG_2231.mov"  0:01.5–0:12.5  4 pieces, full frame, sound, only here  suggests replace, stretch
    D  text "Áo khoác Mây"  0:01.5–0:04.5  only here  suggests replace, start
    E  text "Đặt hàng hôm nay"  0:12.5–0:15.0  touches the end, in 5 other projects  suggests keep, end
    F  captions "Captions"  0:02.0–0:11.8  6 lines, only here  suggests remake
    G  image "logo.png"  0:00.0–0:15.0  whole video, brand kit, in 6 other projects  suggests keep, stretch
    "#);
}

#[test]
fn titles_far_apart_are_not_captions() {
    let mut p = ad();
    p.clips.retain(|c| c.track != "captions");
    for n in 0..5 {
        let id = format!("chapter-{n}");
        p.clips.push(clip(&id, "captions", n * 150, 30, text(&id)));
    }
    let items = items(&p, &Seen::default());
    let texts = items.iter().filter(|i| i.track == "captions");
    assert_eq!(texts.count(), 5);
}

#[test]
fn a_template_filled_with_its_own_footage_is_the_same_video() {
    let p = ad();
    for plan in [plan(&p), follows(&p)] {
        let (template, report) = extract(&p, &plan);
        assert_eq!(codes(&report), [], "{}", report.text(""));
        let template = template.unwrap();
        assert_eq!(template.slots.len(), 2);
        assert_eq!(report.left, ["captions, 6 in the original"]);
        assert_eq!(template.groups, [["cut-0", "name", "order"]]);
    }
}

#[test]
fn a_look_that_does_not_come_back_is_named() {
    let mut p = ad();
    for c in &mut p.clips {
        if c.id == "cut-1" || c.id == "cut-3" {
            c.content.stretch([540.0, 960.0], [1.4, 1.4]);
        }
    }
    let (template, report) = extract(&p, &plan(&p));
    assert!(template.is_some(), "a loss is the person's call");
    assert_eq!(codes(&report), [Code::NotTheSame]);
    assert!(report.problems[0].words.starts_with("2 of 4 pieces"));
    assert!(report.problems[0].words.ends_with("framing"));
}

#[test]
fn kept_parts_follow_the_start_the_end_or_stretch() {
    let p = ad();
    let template = made(&p, &follows(&p));
    // Twice as long: 22 seconds instead of 11.
    let values = with("next", &[[10.0, 21.0], [40.0, 51.0]], "Túi Gió");
    let (doc, report) = fill(&empty(&p), &template, &values);
    let doc = doc.unwrap_or_else(|| panic!("{}", report.text("")));
    assert_eq!(doc.duration, 450 + 330);
    assert_eq!(named(&doc, "opening").start, 0);
    assert_eq!(named(&doc, "opening").duration, 45);
    assert_eq!(named(&doc, "order").end(), doc.duration);
    for whole in ["music", "logo"] {
        let clip = named(&doc, whole);
        assert_eq!((clip.start, clip.end()), (0, doc.duration));
    }
    let shots: Vec<_> = doc.uses("next").map(|c| (c.start, c.duration)).collect();
    assert_eq!(shots, [(45, 330), (375, 330)]);
    assert_eq!(doc.title, "Next");
    assert_eq!(doc.background, p.background);
}

#[test]
fn a_fixed_video_keeps_its_length_and_cuts_the_footage() {
    let p = ad();
    let template = made(&p, &plan(&p));
    let values = with("next", &[[10.0, 18.0], [40.0, 51.0]], "Túi Gió");
    let doc = fill(&empty(&p), &template, &values).0.unwrap();
    assert_eq!(doc.duration, 450);
    let shots: Vec<_> = doc.uses("next").map(|c| (c.start, c.duration)).collect();
    assert_eq!(shots, [(45, 240), (285, 90)]);
}

#[test]
fn a_fill_that_does_not_fit_changes_nothing() {
    let p = ad();
    let base = empty(&p);
    let fixed = made(&p, &plan(&p));
    let (doc, report) = fill(&base, &fixed, &with("next", &[[0.0, 4.0]], "Túi"));
    assert!(doc.is_none());
    assert_eq!(codes(&report), [Code::FootageShort]);
    assert_eq!(
        report.problems[0].words,
        "4.0 s of footage, needs 11.0 s: 7.0 s are missing"
    );

    let mut used = base.clone();
    used.clips = p.clips.clone();
    used.tracks = p.tracks.clone();
    let good = with("next", &[], "Túi");
    let (doc, report) = fill(&used, &fixed, &good);
    assert!(doc.is_none());
    assert_eq!(codes(&report), [Code::TimelineUsed, Code::Crop]);

    for (values, code) in [
        (with("next", &[[0.0, 400.0]], "Túi"), Code::PartOutside),
        (with("next", &[[5.0, 5.0]], "Túi"), Code::PartOutside),
        (with("next", &[[f64::NAN, 9.0]], "Túi"), Code::PartOutside),
        (with("song", &[], "Túi"), Code::WrongKind),
        (with("lost", &[], "Túi"), Code::FileMissing),
        (with("next", &[], " "), Code::SlotEmpty),
        (Values::new(), Code::SlotEmpty),
    ] {
        let (doc, report) = fill(&base, &fixed, &values);
        assert!(doc.is_none(), "{values:?}");
        assert!(codes(&report).contains(&code), "{values:?} {report:?}");
    }
    let mut other = good;
    other.insert("nope".into(), Value::default());
    assert_eq!(
        codes(&fill(&base, &fixed, &other).1),
        [Code::SlotUnknown, Code::Crop]
    );
}

#[test]
fn footage_shorter_than_the_least_is_refused() {
    let mut p = ad();
    // The headline shows for 3 seconds and follows the start, the call to action the end.
    p.clips.retain(|c| c.track != "captions");
    let template = made(&p, &follows(&p));
    // Titles meet when the footage loses 240 of its 330 frames.
    assert_eq!(template.shortest, 90);
    let base = empty(&p);
    let least = fill(&base, &template, &with("next", &[[0.0, 3.0]], "Túi"));
    assert!(least.0.is_some(), "{}", least.1.text(""));
    let (doc, report) = fill(&base, &template, &with("next", &[[0.0, 2.9]], "Túi"));
    assert!(doc.is_none());
    assert_eq!(codes(&report), [Code::FootageShort]);
}

#[test]
fn a_part_that_would_be_run_over_stops_the_save() {
    let p = ad();
    let mut plan = follows(&p);
    let items = items(&p, &seen());
    let main = items.iter().find(|i| i.name == "IMG_2231.mov").unwrap();
    // Something on the footage's track after it that stays where it is.
    let mut late = ad();
    late.clips
        .push(clip("late", "footage", 380, 40, text("Hết")));
    let after = super::items(&late, &seen());
    let added = after.iter().find(|i| i.name == "Hết").unwrap();
    assert!(added.id > main.id);
    plan.items = Plan::suggested(&late, &after).items;
    let keep = |follow| Choice {
        role: Role::Keep,
        slot: None,
        name: None,
        hint: None,
        follow: Some(follow),
        optional: false,
    };
    plan.items.insert(added.id.clone(), keep(Follow::Start));
    let (template, report) = extract(&late, &plan);
    assert!(template.is_none());
    assert_eq!(codes(&report), [Code::ClipsMeet]);
    plan.items.insert(added.id.clone(), keep(Follow::End));
    assert!(extract(&late, &plan).0.is_some());
}

#[test]
fn every_part_needs_a_role() {
    let p = ad();
    let mut incomplete = plan(&p);
    let gone = incomplete.items.pop_first().unwrap().0;
    let (template, report) = extract(&p, &incomplete);
    assert!(template.is_none());
    assert_eq!(codes(&report), [Code::PlanIncomplete]);
    assert_eq!(report.problems[0].at, gone);
    assert!(report.problems[0].words.contains("beat.mp3"));
}

#[test]
fn a_slot_is_named_for_the_person_who_fills_it() {
    let p = ad();
    for name in ["IMG_2231.mov", "img_2231", " "] {
        let mut plan = plan(&p);
        let slot = plan.items.values_mut().find(|c| c.slot.is_some()).unwrap();
        slot.name = Some(name.into());
        let (template, report) = extract(&p, &plan);
        assert!(template.is_none(), "{name:?}");
        assert_eq!(codes(&report), [Code::PlanIncomplete]);
    }
}

#[test]
fn words_that_always_say_the_same_share_a_slot() {
    let mut p = ad();
    p.clips
        .push(clip("again", "logo", 450, 60, text("Áo khoác Mây")));
    p.duration = 510;
    let mut plan = plan(&p);
    let all = items(&p, &seen());
    for item in all.iter().filter(|i| i.name == "Áo khoác Mây") {
        let choice = plan.items.get_mut(&item.id).unwrap();
        choice.role = Role::Replace;
        choice.slot = Some("words".into());
        choice.name = Some("Product name".into());
    }
    let template = made(&p, &plan);
    assert_eq!(template.slots.len(), 2);
    let doc = fill(&empty(&p), &template, &with("next", &[], "Túi Gió"));
    let doc = doc.0.unwrap();
    let words = doc
        .clips
        .iter()
        .filter(|c| c.content.text() == Some("Túi Gió"));
    assert_eq!(words.count(), 2);
}

#[test]
fn footage_of_another_shape_covers_the_frame() {
    let p = ad();
    let template = made(&p, &plan(&p));
    let mut values = with("next", &[], "Túi Gió");
    let box_of = |values: &Values| {
        let (doc, report) = fill(&empty(&p), &template, values);
        let doc = doc.unwrap();
        let shot = doc.uses("next").next().unwrap().content.clone();
        let Content::Video {
            x,
            y,
            width,
            height,
            ..
        } = shot
        else {
            panic!()
        };
        (report, [x, y, width, height])
    };
    let (report, [x, y, width, height]) = box_of(&values);
    assert_eq!(codes(&report), [Code::Crop]);
    assert_eq!(
        report.problems[0].words,
        "68% of the width is outside the frame"
    );
    assert_eq!((y, height), (0.0, 1920.0));
    assert!((x * 2.0 + width - 1080.0).abs() < 1.0);
    // The far right: the picture still reaches the edge.
    values.get_mut("main").unwrap().focus = Some([1.0, 0.5]);
    let (_, [x, _, width, _]) = box_of(&values);
    assert!((x + width - 1080.0).abs() < 0.2);
    values.get_mut("main").unwrap().focus = Some([7.0, 0.5]);
    assert_eq!(
        codes(&fill(&empty(&p), &template, &values).1),
        [Code::Invalid]
    );
}

#[test]
fn music_that_runs_out_and_lost_sound_are_told() {
    let mut p = ad();
    for a in &mut p.assets {
        match (&mut a.media, a.id.as_str()) {
            (Media::Audio { frames }, "beat") => *frames = 500,
            (Media::Video { sound, .. }, "next") => *sound = false,
            _ => {}
        }
    }
    let template = made(&p, &follows(&p));
    let (doc, report) = fill(
        &empty(&p),
        &template,
        &with("next", &[[0.0, 30.0]], "Túi Gió"),
    );
    assert_eq!(
        codes(&report),
        [Code::NoSound, Code::MusicShort, Code::Crop]
    );
    assert_eq!(named(&doc.unwrap(), "music").duration, 500);
}

#[test]
fn a_template_brings_only_what_it_keeps() {
    let mut p = ad();
    let props = Props::from([("picture".into(), Prop::from("logo"))]);
    p.scenes = [
        ("bars", "use super::shapes; pub fn draw() {}"),
        ("shapes", "// shared"),
        ("secret", "pub fn draw() {}"),
    ]
    .map(|(k, v)| (k.to_owned(), v.into()))
    .into();
    p.clips.retain(|c| c.id != "logo");
    p.clips.push(clip(
        "bars",
        "logo",
        0,
        450,
        Content::Scene {
            scene: "bars".into(),
            x: 0.0,
            y: 0.0,
            width: 1080.0,
            height: 1920.0,
            from: 0,
            source_duration: None,
            props,
        },
    ));
    let template = made(&p, &follows(&p));
    let files: Vec<_> = template.assets.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(files, ["intro", "beat", "logo"]);
    assert_eq!(
        template.scenes.keys().collect::<Vec<_>>(),
        ["bars", "shapes"]
    );
    let told = serde_json::to_string(&template).unwrap();
    for private in ["IMG_2231", "coat", "Áo khoác", "line-1", "secret"] {
        assert!(!told.contains(private), "{private} is in {told}");
    }
    assert_eq!(serde_json::from_str::<Template>(&told).unwrap(), template);

    let (doc, report) = fill(&empty(&p), &template, &with("next", &[[0.0, 30.0]], "Túi"));
    assert_eq!(codes(&report), [Code::Slowed, Code::Crop]);
    assert_eq!(doc.unwrap().scenes.len(), 2);
    let mut taken = empty(&p);
    taken.scenes.insert("bars".into(), "// mine".into());
    let (doc, report) = fill(&taken, &template, &with("next", &[], "Túi"));
    assert!(doc.is_none());
    assert!(codes(&report).contains(&Code::SceneTaken));
}

#[test]
fn another_frame_rate_keeps_the_seconds() {
    let p = ad();
    let template = made(&p, &plan(&p));
    let mut base = empty(&p);
    base.fps = 25;
    for a in &mut base.assets {
        if let Media::Video { frames, .. } | Media::Audio { frames } = &mut a.media {
            *frames = *frames * 25 / 30;
        }
    }
    let (doc, report) = fill(&base, &template, &with("next", &[], "Túi Gió"));
    let doc = doc.unwrap_or_else(|| panic!("{}", report.text("")));
    assert_eq!((doc.fps, doc.duration), (25, 375));
    assert_eq!(named(&doc, "order").end(), 375);
}

#[test]
fn a_newer_template_is_not_half_understood() {
    let p = ad();
    let mut template = made(&p, &plan(&p));
    template.format = FORMAT + 1;
    assert!(template.check().unwrap_err().contains("newer"));
    template.format = FORMAT;
    template.slots[0].places.clear();
    assert!(template.check().is_err());
}

#[test]
fn a_report_reads_like_a_list() {
    let p = ad();
    let template = made(&p, &plan(&p));
    let values = with("next", &[], " ");
    let (_, report) = fill(&empty(&p), &template, &values);
    insta::assert_snapshot!(report.text("Not applied."), @"
    Not applied. 0:15.0, 5 clips
    ! words: needs Words
    ? main: 68% of the width is outside the frame
    left to make: captions, 6 in the original
    look at frames: 210
    ");
}

proptest! {
    #[test]
    fn any_cuts_come_back_and_any_length_fits(
        cuts in prop::collection::vec((1_u32..120, 0_u32..300), 1..9),
        before in 0_u32..90,
        after in 0_u32..90,
        zoom in 1.0_f32..2.0,
        focus in (0.0_f32..1.0, 0.0_f32..1.0),
        by in 0_u32..100,
    ) {
        let mut p = ad();
        p.clips.retain(|c| ["music", "logo", "order"].contains(&c.id.as_str()));
        let [w, h] = [1080.0 * zoom, 1920.0 * zoom];
        let mut at = before;
        for (n, (length, first)) in cuts.iter().enumerate() {
            let content = Content::Video {
                asset: "coat".into(),
                x: (540.0 - focus.0 * w).clamp(1080.0 - w, 0.0),
                y: (960.0 - focus.1 * h).clamp(1920.0 - h, 0.0),
                width: w,
                height: h,
                from: *first,
                volume: 0.5,
            };
            p.clips.push(clip(&format!("cut-{n}"), "footage", at, *length, content));
            at += length;
        }
        p.duration = at + after.max(1);
        for c in &mut p.clips {
            match c.id.as_str() {
                "music" | "logo" => c.duration = p.duration,
                "order" => (c.start, c.duration) = (at, p.duration - at),
                _ => {}
            }
        }
        let mut plan = Plan::suggested(&p, &items(&p, &seen()));
        plan.name = "Any".into();
        for length in [Length::Fixed, Length::Follows("main".into())] {
            plan.length = length;
            let (template, report) = extract(&p, &plan);
            prop_assert_eq!(codes(&report), vec![], "{}", report.text(""));
            let template = template.unwrap();
            // Every length from the least to twice as much gives a whole video.
            if plan.length != Length::Fixed {
                let old = template.main().unwrap().places[0].clip.duration;
                let frames = template.shortest + (old * 2 - template.shortest) * by / 100;
                let part = [[0.0, f64::from(frames) / 30.0]];
                let mut values = with("next", &part, "x");
                values.remove("words");
                let (doc, report) = fill(&empty(&p), &template, &values);
                prop_assert!(doc.is_some(), "{}", report.text(""));
                let doc = doc.unwrap();
                prop_assert_eq!(doc.duration + old, p.duration + frames);
                prop_assert!(doc.check().is_ok());
            }
        }
    }
}

#[test]
fn another_file_takes_the_place_and_the_time_of_a_clip() {
    let mut project = ad();
    let id = project
        .clips
        .iter()
        .find(|c| matches!(c.content, Content::Video { .. }))
        .unwrap()
        .id
        .clone();
    let old = project.clip(&id).unwrap().clone();
    let (content, notes) = swap(&project, &id, &video("new", "new.mov", [1920, 1080], 60)).unwrap();
    assert_eq!((content.asset(), content.from()), (Some("new"), 0));
    assert_eq!(content.volume(), old.content.volume());
    assert!(
        notes.iter().any(|n| n.contains("outside the frame")),
        "{notes:?}"
    );
    let frame = project.size.pixels();
    assert!(items::covers(&content, frame));
    // Where it is and how long it stays is not the file's business, even on a locked track.
    project.tracks.iter_mut().for_each(|t| t.locked = true);
    assert!(swap(&project, &id, &video("new", "new.mov", [1920, 1080], 60)).is_ok());
    let short = Asset {
        media: Media::Video {
            width: 1080,
            height: 1920,
            turn: 0,
            frames: 2,
            sound: true,
        },
        ..video("short", "short.mov", [1080, 1920], 1)
    };
    let why = swap(&project, &id, &short).unwrap_err();
    assert!(why.contains("missing"), "{why}");
    assert!(swap(&project, &id, &sound("song", "song.mp3", 60)).is_err());
}
