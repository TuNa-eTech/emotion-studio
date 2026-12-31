use super::*;
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
fn fixture(n: u8) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("examples/brand_video/cases/{n}.mp4"))
}
fn ffmpeg() -> &'static Path {
    Path::new("ffmpeg")
}
fn runtime() -> bool {
    std::process::Command::new(ffmpeg())
        .arg("-version")
        .output()
        .is_ok_and(|r| r.status.success())
}
#[test]
fn read_at_real_source_times() {
    if !runtime() {
        return;
    }
    let src = Source::file(&fixture(1), 3000)
        .unwrap()
        .within(533..1733)
        .unwrap();
    let stop = AtomicBool::new(false);
    let d = decode::Decoder::new(ffmpeg(), &stop);
    let (times, _) = d.scan(&src).unwrap();
    assert_eq!(times[0], 600_000);
    for t in times {
        assert!((533_000..1_733_000).contains(&t));
        let (actual, frame) = d.frame(&src, t..t + 1).unwrap();
        assert_eq!(actual, t);
        assert_eq!(frame.dimensions(), (480, 640));
    }
}

fn options() -> Value {
    json!({"language":"vi","mode":"create","intent":"Kiểu giá và bảng nền của Mây."})
}

fn price(package: &Package<'_>) -> Value {
    let evidence = |bounds: [f64; 4]| {
        package.request()["samples"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| json!({"sample":s["id"],"box":bounds}))
            .collect::<Vec<_>>()
    };
    json!({"schema":"brand-video.v1","session":package.request()["session"],"revision":1,"name":"Mây","items":[
        {"key":"price","kind":"text","role":"Giá bán","measure":["fill","size","center"],
            "evidence":evidence([0.247,0.689,0.506,0.058]),"reason":"Giá bán","caution":""},
        {"key":"panel","kind":"color","role":"Bảng giá","measure":["fill"],
            "evidence":evidence([0.15,0.6875,0.05,0.0625]),"reason":"Nền","caution":""}],
        "question":null,"missing":[]})
}

#[test]
fn measure_price_not_panel_on_three_automatically_selected_originals() {
    if !runtime() {
        return;
    }
    let stop = AtomicBool::new(false);
    let s = Session::prepare(
        ffmpeg(),
        Source::file(&fixture(1), 3000).unwrap(),
        &stop,
        |_, _| {},
    )
    .unwrap();
    let batch = s.package(options(), 4_000_000).unwrap();

    let a = batch
        .measure(&price(&batch).to_string(), &Typeface::inter(), &stop)
        .unwrap();
    let cost = &a.items[0];
    let matches_color = |field: &Property, target: [u8; 3]| {
        let Some(Reading::Fill(s)) = &field.value else {
            panic!("missing fill")
        };
        let rgb =
            std::array::from_fn(|i| u8::from_str_radix(&s[1 + 2 * i..3 + 2 * i], 16).unwrap());
        assert!(pixels::distance(rgb, target) <= 12, "{rgb:?}");
    };
    matches_color(&cost.properties[0], [255, 219, 89]);
    matches_color(&a.items[1].properties[0], [36, 30, 55]);
    assert_eq!(cost.properties[1].status, Status::Estimated);
    assert_eq!(cost.scenes, 3);
    let proof = cost.trial.as_ref().unwrap();
    assert!((proof.calibration_height / 36. - 1.).abs() <= 0.15);
    assert!(proof.substitute && !proof.short.overflow && proof.long.overflow);
    assert!(
        matches!(cost.properties[2].value,Some(Reading::Center([x,y])) if (x-0.5).abs()<=0.03 && (y-0.71875).abs()<=0.03)
    );
}

#[test]
fn clip_uses_captured_original_not_proxy_or_mutable_timeline() {
    use emotion_project::{Asset, Clip, Content, Files, Media, Project};
    if !runtime() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let files = Files {
        assets: dir.path().into(),
        cache: dir.path().join("empty-cache"),
    };
    std::fs::copy(fixture(1), dir.path().join("a.mp4")).unwrap();
    let mut p = Project::new("Test");
    p.fps = 30;
    let asset = Asset {
        id: "one".into(),
        file: "a.mp4".into(),
        name: "Private title".into(),
        media: Media::Video {
            width: 480,
            height: 640,
            frames: 90,
            turn: 0,
            sound: false,
        },
    };
    let mut content = asset.content([480, 640]).unwrap();
    if let Content::Video { from, .. } = &mut content {
        *from = 16
    }
    p.assets.push(asset);
    p.clips.push(Clip {
        id: "v".into(),
        track: "1".into(),
        label: String::new(),
        start: 73,
        duration: 36,
        content,
        motion: [[0.; 2]; 2],
        fade: [0; 2],
    });
    let source = Source::clip(&files, &p, "v").unwrap();
    assert!(
        Source::clip(&files, &p, "v")
            .unwrap()
            .within(500..1000)
            .is_err()
    );
    p.clips.clear();
    let s = Session::prepare(ffmpeg(), source, &AtomicBool::new(false), |_, _| {}).unwrap();
    assert_eq!(s.samples().len(), 2);
    for sample in s.samples() {
        assert!((533_334..1_733_334).contains(&sample.at_us));
        assert_eq!(
            sample.timeline,
            Some(73 + (sample.at_us * 30 / 1_000_000) as u32 - 16)
        );
    }
    assert!(!files.cache.exists());
    p.assets[0].file = "../a.mp4".into();
    assert!(Source::media(&files, &p.assets[0], p.fps).is_err());
}

#[test]
fn frozen_bytes_exclude_removed_images_and_reject_late_replies() {
    if !runtime() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private-video.mp4");
    std::fs::copy(fixture(1), &path).unwrap();
    let stop = AtomicBool::new(false);
    let mut s = Session::prepare(
        ffmpeg(),
        Source::file(&path, 3000).unwrap(),
        &stop,
        |_, _| {},
    )
    .unwrap();
    let old = price(&s.package(options(), 4_000_000).unwrap());
    s.remove("S2");
    let packet = s.package(options(), 4_000_000).unwrap();
    let bytes = packet.bytes().unwrap();
    let body: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(body["images"].as_array().unwrap().len(), 2);
    for (i, sample) in s.samples().iter().enumerate() {
        assert_eq!(body["images"][i]["id"], sample.id);
        assert_eq!(
            STANDARD
                .decode(body["images"][i]["pngBase64"].as_str().unwrap())
                .unwrap(),
            sample.png
        );
    }
    assert!(!packet.request().to_string().contains("S2"));
    assert!(!String::from_utf8_lossy(bytes).contains("private-video"));
    assert!(s.package(options(), bytes.len() - 32).is_err());
    assert!(packet.review(&old.to_string()).is_err());
    let mut malicious = old;
    malicious["session"] = packet.request()["session"].clone();
    assert!(packet.review(&malicious.to_string()).is_err());
    std::fs::write(&path, b"replacement").unwrap();
    assert!(packet.bytes().is_err());
    assert!(packet.review(&price(&packet).to_string()).is_err());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn details_map_back_to_original_and_never_count_as_another_scene() {
    if !runtime() {
        return;
    }
    let stop = AtomicBool::new(false);
    let mut s = Session::prepare(
        ffmpeg(),
        Source::file(&fixture(1), 3000)
            .unwrap()
            .within(0..900)
            .unwrap(),
        &stop,
        |_, _| {},
    )
    .unwrap();
    s.detail("S1", [0.25, 0.5, 0.5, 0.5], &stop).unwrap();
    assert_eq!(s.samples()[1].size, [240, 320]);
    assert_eq!(
        s.samples()[1].project([0.5, 0., 0.5, 0.5]),
        [240, 320, 120, 160]
    );
    s.add(100, &stop).unwrap();
    let b = s.package(options(), 4_000_000).unwrap();
    let a = b
        .measure(&price(&b).to_string(), &Typeface::inter(), &stop)
        .unwrap();
    for m in a.items {
        assert_eq!(m.scenes, 1);
        assert!(
            m.properties
                .iter()
                .all(|p| p.status == Status::NeedsReview && p.value.is_none())
        );
    }
}

#[test]
fn explicit_range_and_cancellation_are_required_before_returning_frames() {
    let stop = AtomicBool::new(false);
    let long = Source::file(&fixture(1), 300_001).unwrap();
    assert!(
        matches!(Session::prepare(ffmpeg(),long,&stop,|_,_|{}),Err(s) if s.contains("five minutes"))
    );
    if !runtime() {
        return;
    }
    let stopped = Session::prepare(
        ffmpeg(),
        Source::file(&fixture(1), 3000).unwrap(),
        &stop,
        |n, total| {
            if n == 1 && total > 0 {
                stop.store(true, std::sync::atomic::Ordering::Release)
            }
        },
    );
    assert!(matches!(stopped,Err(s) if s.contains("stopped")));
}

#[test]
fn changed_caption_in_one_shot_and_brief_final_card_survive_black_and_duplicate_frames() {
    use super::decode::{H, W};
    let mut first = vec![70; W * H * 3];
    first[0..W * 3].fill(200);
    let mut caption = first.clone();
    caption[W * 3 * 42..W * 3 * 45].fill(250);
    let mut outro = vec![225; W * H * 3];
    outro[..W * 9].fill(25);
    let data = [
        vec![0; W * H * 3],
        first.clone(),
        first,
        caption.clone(),
        caption,
        outro,
        vec![0; W * H * 3],
    ]
    .concat();
    let picks = select::choose(&[0, 250, 500, 750, 1000, 1250, 1300], &data);
    assert_eq!(picks.times, [500, 1000, 1250]);
    assert!(!picks.cuts.contains(&750));
}

#[test]
fn rotated_metadata_uses_display_pixels() {
    if !runtime() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let rotated = dir.path().join("portrait.mov");
    assert!(
        std::process::Command::new(ffmpeg())
            .args(["-nostdin", "-v", "error", "-display_rotation", "90", "-i"])
            .arg(fixture(4))
            .args(["-c", "copy"])
            .arg(&rotated)
            .status()
            .unwrap()
            .success()
    );
    let stop = AtomicBool::new(false);
    let s = Session::prepare(
        ffmpeg(),
        Source::file(&rotated, 3000).unwrap(),
        &stop,
        |_, _| {},
    )
    .unwrap();
    assert_eq!(s.samples()[0].original, [360, 640]);
}

#[test]
fn reject_inconsistent_or_low_contrast_ink_and_unusable_typefaces() {
    let mut pixels = vec![[48; 3]; 80 * 40];
    for y in 5..33 {
        for x in 2..77 {
            if x % 10 < 4 {
                pixels[y * 80 + x] = [60; 3]
            }
        }
    }
    assert!(pixels::ink(&pixels, 80).is_none());
    assert!(
        Typeface {
            bytes: b"invalid",
            label: "Font",
            substitute: false
        }
        .trial([480, 640], 36., 0.4, [0.5; 2], [255; 3])
        .is_none()
    );
    assert!(pixels::solid(&[[[32; 3]; 30], [[128; 3]; 30]].concat()).is_none());
}

#[test]
fn removing_a_frame_also_revokes_all_its_details() {
    if !runtime() {
        return;
    }
    let stop = AtomicBool::new(false);
    let mut s = Session::prepare(
        ffmpeg(),
        Source::file(&fixture(1), 3000).unwrap(),
        &stop,
        |_, _| {},
    )
    .unwrap();
    s.detail("S1", [0., 0., 0.9, 0.9], &stop).unwrap();
    s.remove("S4");
    assert_eq!(s.samples().len(), 3);
    s.detail("S1", [0., 0., 0.9, 0.9], &stop).unwrap();
    s.remove("S1");
    assert_eq!(s.samples().len(), 2);
    assert!(s.samples().iter().all(|f| f.at_us >= 1_000_000));
}

#[test]
fn adding_the_first_frame_of_a_shot_is_not_new_corroboration() {
    if !runtime() {
        return;
    }
    let stop = AtomicBool::new(false);
    let mut s = Session::prepare(
        ffmpeg(),
        Source::file(&fixture(1), 3000).unwrap(),
        &stop,
        |_, _| {},
    )
    .unwrap();
    s.remove("S1");
    s.remove("S3");
    s.add(1000, &stop).unwrap();
    let b = s.package(options(), 4_000_000).unwrap();
    let a = b
        .measure(&price(&b).to_string(), &Typeface::inter(), &stop)
        .unwrap();
    assert_eq!(a.items[0].scenes, 1);
    assert!(a.items[0].properties.iter().all(|p| p.value.is_none()));
}

#[test]
fn thick_outline_is_not_an_interior_fill() {
    let mut rgb = vec![[20; 3]; 120 * 40];
    for y in 5..35 {
        for x in 0..120 {
            let dx = x % 20;
            if (4..=14).contains(&dx) {
                rgb[y * 120 + x] = if (8..=10).contains(&dx) && (9..31).contains(&y) {
                    [255; 3]
                } else {
                    [245, 45, 50]
                };
            }
        }
    }
    assert!(pixels::ink(&rgb, 120).is_none_or(|hit| hit.fill == [255; 3]));
}
