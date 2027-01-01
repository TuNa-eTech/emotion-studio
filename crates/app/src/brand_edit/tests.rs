use super::*;
use emotion_project::{Author, History, Track};

fn text(id: &str, start: u32) -> Clip {
    Clip {
        id: id.into(),
        track: "track-1".into(),
        start,
        duration: 12,
        label: id.into(),
        content: Content::Text {
            style: Default::default(),
            font: None,
            x: 900.,
            y: 700.,
            size: 30.,
            fill: "#ffffff".into(),
            text: "Hidden script".into(),
        },
        fade: [1, 2],
        motion: [[0., 0.], [10., 0.]],
    }
}
fn style() -> Item {
    Item {
        id: uid(),
        name: "Caps".into(),
        size: Some(0.05),
        color: "#123456".into(),
        ..Default::default()
    }
}
#[test]
fn check_skips_partial_and_locked_and_keeps_exceptions() {
    let mut p = Project::new("B");
    p.tracks.push(Track {
        id: "locked".into(),
        locked: true,
        ..Default::default()
    });
    let mut ad = text("ad", 15);
    ad.track = "locked".into();
    p.clips = vec![
        text("partial", 0),
        text("subtitle", 12),
        text("exception", 24),
        ad,
    ];
    p.settle();
    let mut r = Review::new(Arc::new(p.clone()), "B", Files::default(), 5..36);
    r.text(&[style()], |_| true, true).unwrap();
    assert_eq!(r.notes.len(), 2);
    assert_eq!(r.rows.len(), 2);
    assert!(r.edits().is_empty());
    r.rows[0].selected = true;
    let mut history = History::new(r.original.clone());
    history.edit("brand", Author::You, r.edits()).unwrap();
    let mut expected = p.clone();
    expected.clips[1].content.set_font_size(54.);
    if let Content::Text { fill, .. } = &mut expected.clips[1].content {
        *fill = "#123456".into();
    }
    assert_eq!(**history.project(), expected);
    assert!(history.undo());
    assert_eq!(**history.project(), p);
    assert!(history.redo());
    assert_eq!(**history.project(), expected);
}

#[test]
fn style_conflict_requires_a_choice_and_position_is_independent() {
    let mut p = Project::new("B");
    p.clips = vec![text("a", 0), text("b", 12)];
    p.settle();
    let mut r = Review::new(Arc::new(p), "B", Files::default(), 0..24);
    let mut second = style();
    second.color = "#bbbbbb".into();
    assert!(r.text(&[style(), second], |_| true, false).is_err());
    let position = Item {
        position: Some([0.5, 0.5]),
        ..Default::default()
    };
    r.text(&[position], |c| c.id == "a", false).unwrap();
    let after = r.proposed(&r.edits()).unwrap();
    assert_eq!(after.clips[1], r.original.clips[1]);
    assert_eq!(after.clips[0].content.font_size(), Some(30.));
    assert!(
        matches!(&after.clips[0].content,Content::Text{x,y,fill,..} if *x==960. && *y==540. && fill=="#ffffff")
    );
}

fn sample(dir: &std::path::Path) -> (Review, Store, String, Item) {
    let store = Store::new(dir);
    let id = uid();
    let mut pix = tiny_skia::Pixmap::new(50, 50).unwrap();
    pix.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
    let path = dir.join("mark.png");
    pix.save_png(&path).unwrap();
    let logo = Item {
        id: uid(),
        name: "Red mark".into(),
        logo: store.import_logo(&id, &path).unwrap(),
        ..Default::default()
    };
    std::fs::remove_file(path).unwrap();
    let files = Files {
        assets: dir.join("assets"),
        cache: dir.join("cache"),
    };
    std::fs::create_dir_all(&files.assets).unwrap();
    std::fs::create_dir_all(&files.cache).unwrap();
    let mut p = Project::new("B");
    p.clips = vec![text("caption", 2)];
    p.duration = 16;
    // Keep two frames beyond the reviewed interval.
    let mut clip = text("end", 14);
    clip.duration = 2;
    clip.fade = [0, 0];
    p.clips.push(clip);
    let mut r = Review::new(Arc::new(p), "B", files, 2..14);
    r.text(&[style()], |_| true, false).unwrap();
    r.inspect_logo(&store, &id, &logo, false, |_| true).unwrap();
    (r, store, id, logo)
}

#[test]
fn logo_and_text_are_one_step_and_no_second_logo_is_added() {
    let tmp = tempfile::tempdir().unwrap();
    let (r, store, id, item) = sample(tmp.path());
    assert_eq!(r.rows.len(), 2);
    assert_eq!(r.files.assets.read_dir().unwrap().count(), 0);
    let logo = r.selected_logo().unwrap();
    logo.commit(&r.files).unwrap();
    let mut h = History::new(r.original.clone());
    h.edit("Brand", Author::You, r.edits()).unwrap();
    assert_eq!(h.project().clips.len(), 3);
    assert_eq!(h.project().assets.len(), 1);
    let mut again = Review::new(h.project().clone(), "B", r.files.clone(), 2..14);
    again
        .inspect_logo(&store, &id, &item, false, |_| true)
        .unwrap();
    again.text(&[style()], |_| true, false).unwrap();
    assert!(again.edits().is_empty());
    assert!(h.undo());
    assert_eq!(h.project(), &r.original);
    let path = r.files.asset(&logo.asset);
    assert!(path.exists());
    assert!(h.redo());
    std::fs::write(&path, b"changed").unwrap();
    assert!(logo.commit(&r.files).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"changed");
}

#[test]
#[cfg(target_os = "macos")]
fn brand_frame_and_decoded_mp4_show_the_logo_only_in_range() {
    let _encoder = crate::test_encoder();
    use emotion_render::{Export, Progress, Quality};
    let tmp = tempfile::tempdir().unwrap();
    let (r, _, _, _) = sample(tmp.path());
    let (before, after) = r.render(5).unwrap();
    let red = (60 * 960 + 85) * 4;
    assert!(before.rgba()[red] < 10);
    assert!(after.rgba()[red] > 200);
    assert_eq!(r.files.assets.read_dir().unwrap().count(), 0);
    r.selected_logo().unwrap().commit(&r.files).unwrap();
    let project = r.proposed(&r.edits()).unwrap();
    let files = Arc::new(r.files.clone());
    let video = tmp.path().join("result.mp4");
    emotion_render::export(
        &project,
        &files,
        Export {
            quality: Quality::Best,
            scale: 0.5,
        },
        &video,
        &Arc::new(Progress::default()),
    )
    .unwrap();
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&video)
        .args(["-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout.len(), 960 * 540 * 3 * 16);
    let mut renderer = emotion_render::FrameRender::new().unwrap();
    for (n, expected) in [(0, false), (2, true), (13, true), (14, false)] {
        let frame = renderer
            .with_project(&project, &files, 0.5, |frames| frames.render(n, true))
            .unwrap();
        let at = 60 * 960 + 85;
        assert_eq!(frame.bgra[at * 4 + 2] > 200, expected);
        assert_eq!(
            out.stdout[(n as usize * 540 * 960 + at) * 3] > 200,
            expected
        );
    }
}

#[test]
fn capture_extracts_only_style_and_reuses_it_on_another_aspect() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut a = Project::new("Source");
    let mut c = text("secret", 0);
    c.label = "Private words".into();
    a.clips.push(c);
    let items = collect_items(&a, a.clips.iter(), &s, &uid(), &Files::default()).unwrap();
    assert_eq!(items.len(), 1);
    let serialized = serde_json::to_string(&items).unwrap();
    for excluded in ["secret", "Private", "script", "duration", "start", "Source"] {
        assert!(!serialized.contains(excluded));
    }
    let mut p = Project::new("Destination");
    p.size = emotion_project::Size::Portrait;
    let mut c = text("target", 0);
    c.content.set_color("#aaaaaa");
    p.clips.push(c);
    p.settle();
    let mut r = Review::new(Arc::new(p), "B", Files::default(), 0..12);
    r.text(&items, |_| true, false).unwrap();
    let out = r.proposed(&r.edits()).unwrap();
    assert!(
        matches!(&out.clips[0].content, Content::Text{x,y,fill,..} if *x<600. && *y>1200. && fill=="#ffffff")
    );
}

#[test]
fn mandatory_dna_blocks_only_conflicting_fields() {
    let p = Project::new("Example");
    let mut rule = Rule {
        priority: "must".into(),
        key: "color".into(),
        value: "#ff0011".into(),
        ..Default::default()
    };
    assert!(check_required(&p, &[style()], &rule).is_err());
    let mut other = style();
    other.color.clear();
    check_required(&p, &[other], &rule).unwrap();
    rule.key = "font_size".into();
    rule.value = "54".into();
    check_required(&p, &[style()], &rule).unwrap();
    rule.value = "52".into();
    assert!(check_required(&p, &[style()], &rule).is_err());
    rule.priority = "prefer".into();
    check_required(&p, &[style()], &rule).unwrap();
}

#[test]
fn keep_exception_survives_reopen_but_not_reused_clip_id_or_updated_target() {
    use emotion_library::brand::Kit;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let mut k = Kit {
        id: uid(),
        name: "A".into(),
        items: vec![style()],
        ..Default::default()
    };
    store.publish(&mut k).unwrap();
    let make = |clip: Clip, item: Item| {
        let mut p = Project::new("Example");
        p.clips.push(clip);
        p.settle();
        let mut r = Review::new(Arc::new(p), "B", Files::default(), 0..12);
        r.text(&[item], |_| true, false).unwrap();
        r.pin = k.pin();
        r.load_exceptions(&store).unwrap();
        r
    };
    let mut r = make(text("a", 0), style());
    assert_eq!(r.edits().len(), 1);
    r.toggle_exception(&store, 0).unwrap();
    assert!(r.edits().is_empty());
    let mut restored = make(text("a", 0), style());
    assert!(restored.rows[0].kept);
    restored.rows[0].selected = true;
    assert!(restored.edits().is_empty());
    let mut other = text("a", 0);
    other.content.set_text("Another subtitle");
    assert!(!make(other, style()).rows[0].kept);
    let mut color_only = style();
    color_only.size = None;
    assert!(!make(text("a", 0), color_only).rows[0].kept);
    restored.toggle_exception(&store, 0).unwrap();
    assert!(!make(text("a", 0), style()).rows[0].kept);
}

#[test]
fn same_logo_outside_the_selection_or_target_track_never_moves() {
    let tmp = tempfile::tempdir().unwrap();
    let (r, store, id, mut item) = sample(tmp.path());
    r.selected_logo().unwrap().commit(&r.files).unwrap();
    let p = r.proposed(&r.edits()).unwrap();
    item.position = Some([0.5, 0.5]);
    for by_track in [false, true] {
        let mut review = Review::new(p.clone(), "B", r.files.clone(), 2..14);
        review
            .inspect_logo(&store, &id, &item, false, |c| {
                if by_track {
                    c.track == "track-1"
                } else {
                    c.id == "caption"
                }
            })
            .unwrap();
        assert!(review.edits().is_empty());
        assert!(review.notes[0].contains("outside"));
    }
    let mut review = Review::new(p, "B", r.files.clone(), 2..14);
    review
        .inspect_logo(&store, &id, &item, false, |c| c.track != "track-1")
        .unwrap();
    assert!(matches!(
        review.edits().as_slice(),
        [Edit::SetContent { .. }]
    ));
}

#[test]
fn protected_spelling_is_a_scoped_note_even_without_style_changes() {
    let mut p = Project::new("Example");
    p.clips = vec![text("a", 0), text("b", 12)];
    p.clips[0].content.set_text("OpenAI and openai. OpenAIs");
    p.clips[1].content.set_text("openai");
    p.settle();
    let mut r = Review::new(Arc::new(p), "B", Files::default(), 0..24);
    r.text(
        &[Item {
            term: "OpenAI".into(),
            ..Default::default()
        }],
        |c| c.id == "a",
        false,
    )
    .unwrap();
    assert!(r.edits().is_empty());
    assert_eq!(r.notes.len(), 1);
    assert!(r.notes[0].contains("00:00:00") && r.notes[0].contains("OpenAI"));
    assert!(!font::spelling_mismatch("OpenAI OpenAIs", "OpenAI"));
    assert!(font::spelling_mismatch("cửa hàng Việt nam", "Việt Nam"));
}

#[test]
#[cfg(target_os = "macos")]
fn brand_font_multiscript_coverage_preview_mp4_and_recovery() {
    let _encoder = crate::test_encoder();
    use emotion_render::{Export, Progress, Quality};
    let temp = tempfile::tempdir().unwrap();
    let (base, store, id, _) = sample(temp.path());
    let source = std::path::Path::new("/System/Library/Fonts/Supplemental/Times New Roman.ttf");
    let hash = store.import_font(&id, source).unwrap();
    let items = [Item {
        font: hash.clone(),
        ..Default::default()
    }];
    let mut p = Project::new("Font");
    p.clips = vec![text("first", 0), text("second", 12)];
    p.clips[0].content.set_text("Việt Nam · Ελληνικά · Привет");
    p.clips[0].content.set_font_size(72.);
    p.clips[1].content.set_text("東京");
    p.settle();
    let mut r = Review::new(Arc::new(p), "B", base.files, 0..24);
    r.prepare_font(&store, &id, &items).unwrap();
    r.text(&items, |_| true, false).unwrap();
    assert_eq!(r.rows.len(), 1, "{:?}", r.notes);
    assert!(r.notes.iter().any(|n| n.contains("U+6771")));
    let (before, after) = r.render(5).unwrap();
    let path = r.files.font(&hash).unwrap();
    assert!(!path.exists());
    assert_ne!(before.rgba(), after.rgba());
    let font = r.selected_font().unwrap();
    font::commit(font, &r.files).unwrap();
    let project = r.proposed(&r.edits()).unwrap();
    let captured = collect_items(
        &project,
        project.clips.iter().take(1),
        &store,
        &uid(),
        &r.files,
    )
    .unwrap();
    assert_eq!(captured[0].font, hash);
    std::fs::remove_file(store.font(&id, &hash).unwrap()).unwrap();
    let output = temp.path().join("font.mp4");
    let files = Arc::new(r.files.clone());
    emotion_render::export_range(
        &project,
        &files,
        Export {
            quality: Quality::Best,
            scale: 0.5,
        },
        5..6,
        &output,
        &Arc::new(Progress::default()),
    )
    .unwrap();
    let frame = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&output)
        .args(["-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert!(frame.status.success());
    assert_eq!(frame.stdout.len(), 960 * 540 * 3);
    let difference = |pixels: &[u8]| {
        frame
            .stdout
            .as_chunks::<3>()
            .0
            .iter()
            .zip(pixels.as_chunks::<4>().0)
            .filter(|(a, b)| (a[0] > 120) != (b[0] > 120))
            .count()
    };
    assert!(difference(&after.rgba()) * 4 < difference(&before.rgba()));
    std::fs::write(&path, b"changed").unwrap();
    assert!(emotion_render::check_fonts(&project, &files).is_err());
    assert!(font::commit(font, &files).is_err());
    std::fs::remove_file(&path).unwrap();
    font::commit(font, &files).unwrap();
    emotion_render::check_fonts(&project, &files).unwrap();
}

#[test]
fn missing_project_font_has_a_reviewable_file_only_repair() {
    let temp = tempfile::tempdir().unwrap();
    let (base, store, id, _) = sample(temp.path());
    let source =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../render/assets/Inter-Medium.ttf");
    let hash = store.import_font(&id, &source).unwrap();
    let item = Item {
        font: hash.clone(),
        ..Default::default()
    };
    let mut project = (*base.original).clone();
    for c in &mut project.clips {
        if let Content::Text { font, .. } = &mut c.content {
            *font = Some(hash.clone());
        }
    }
    let mut repair = Review::new(Arc::new(project), "B", base.files, 0..16);
    repair
        .prepare_font(&store, &id, std::slice::from_ref(&item))
        .unwrap();
    repair.text(&[item], |_| true, true).unwrap();
    assert_eq!(repair.rows.len(), 1);
    assert!(repair.selected_font().is_none());
    repair.rows[0].selected = true;
    assert!(repair.edits().is_empty());
    let path = repair.files.font(&hash).unwrap();
    repair.render(5).unwrap();
    assert!(!path.exists());
    font::commit(repair.selected_font().unwrap(), &repair.files).unwrap();
    let staged = Files {
        assets: temp.path().join("staged"),
        ..Files::default()
    };
    std::fs::create_dir_all(&staged.assets).unwrap();
    repair.stage_fonts(&staged).unwrap();
    std::fs::write(path, b"changed").unwrap();
    emotion_render::check_fonts(&repair.original, &staged).unwrap();
    assert!(emotion_render::check_fonts(&repair.original, &repair.files).is_err());
}
