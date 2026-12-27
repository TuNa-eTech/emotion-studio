//! Independent pixel and sound oracles for two frozen document formats.
use std::{ops::Range, process::Command};

use serde_json::{Value, json};

use super::*;

const WIDTH: usize = 480;
const HEIGHT: usize = 270;
const FRAME: usize = WIDTH * HEIGHT * 4;

fn check_frame(pixels: &[u8], at: u32, sync: bool) -> f64 {
    // A 200-point wide bar travels 20 points per frame, rendered at quarter scale.
    let left = 50 + at as usize * 5;
    let cue = sync && (30..45).contains(&at);
    assert_eq!(pixels.len(), FRAME);
    let mut difference = 0_u64;
    for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let x = index % WIDTH;
        let white = (left..left + 50).contains(&x) || (cue && x >= 420);
        let expected = if white { 255 } else { 0 };
        difference += pixel[..3]
            .iter()
            .map(|v| u64::from(v.abs_diff(expected)))
            .sum::<u64>();
    }
    let error = difference as f64 / (WIDTH * HEIGHT * 3) as f64;
    // A one-frame displacement changes 10 columns (~5.31 levels).
    assert!(error < 3.0, "frame {at}: mean absolute RGB error {error}");
    error
}

fn exercise(source: &str, fps: u32, range: Range<u32>, sync: bool) -> Value {
    let folder = Folder::new();
    let files = folder.files();
    if sync {
        folder.tone();
    }
    let original: Project = serde_json::from_str(source).unwrap();
    original.check().unwrap();
    assert_eq!(original.fps, fps);
    let path = folder.0.join("project.json");
    std::fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
    let project: Arc<Project> =
        Arc::new(serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap());
    assert_eq!(*project, original);
    let mut costs = Vec::new();
    let mut preview_error = 0.0_f64;
    FrameRender::new()
        .unwrap()
        .with_project(&project, &files, 0.25, |frames| {
            for at in range.clone() {
                let now = Instant::now();
                let picture = frames.render(at, true)?;
                costs.push(now.elapsed().as_secs_f64() * 1000.0);
                preview_error = preview_error.max(check_frame(&picture.bgra, at, sync));
            }
            Ok(())
        })
        .unwrap();
    costs.sort_by(f64::total_cmp);

    let movie = folder.0.join("test.mp4");
    let now = Instant::now();
    crate::export_range(
        &project,
        &files,
        Export {
            scale: 0.25,
            quality: Quality::Best,
        },
        range.clone(),
        &movie,
        &Arc::default(),
    )
    .unwrap();
    let export_ms = now.elapsed().as_secs_f64() * 1000.0;

    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-xerror", "-i"])
        .arg(&movie)
        .args([
            "-an",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "bgra",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .expect("install ffmpeg for golden video tests");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout.len(), range.len() * FRAME);
    let mut export_error = 0.0_f64;
    for (at, pixels) in range.clone().zip(output.stdout.as_chunks::<FRAME>().0) {
        export_error = export_error.max(check_frame(pixels, at, sync));
    }
    let meta = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height,avg_frame_rate,duration",
            "-of",
            "json",
        ])
        .arg(&movie)
        .output()
        .expect("install ffprobe");
    assert!(meta.status.success());
    let info: Value = serde_json::from_slice(&meta.stdout).unwrap();
    let streams = info["streams"].as_array().unwrap();
    let stream = streams.iter().find(|s| s["codec_type"] == "video").unwrap();
    let codec = if cfg!(all(target_os = "macos", not(feature = "software-renderer"))) {
        "h264"
    } else {
        "mpeg4"
    };
    assert_eq!(stream["codec_name"], codec);
    if sync {
        let audio = streams.iter().find(|s| s["codec_type"] == "audio").unwrap();
        assert_eq!(audio["codec_name"], "aac");
    }
    assert_eq!(stream["width"], WIDTH);
    assert_eq!(stream["height"], HEIGHT);
    assert_eq!(stream["avg_frame_rate"], format!("{fps}/1"));
    let duration = stream["duration"].as_str().unwrap().parse::<f64>().unwrap();
    assert!((duration - range.len() as f64 / f64::from(fps)).abs() < 0.001);
    let skew = sync.then(|| {
        let (start, end) = tone_in(&movie).expect("missing tone");
        let offset = f64::from(range.start) / f64::from(fps);
        let skew = (start + offset - 1.0).abs().max((end + offset - 1.5).abs());
        assert!(skew < 0.012, "audio off by {skew}s");
        skew * 1000.0
    });
    json!({"fps":fps,"frames":range.len(),"max_audio_skew_ms":skew,
        "preview_max_mae":preview_error,"export_max_mae":export_error,
        "preview_p95_ms":costs[(costs.len()*95).div_ceil(100)-1],"export_ms":export_ms})
}

#[test]
fn golden_motion_and_sync() {
    let report = json!({
        "motion_v1":exercise(include_str!("landscape-v1.json"), 25, 0..50, false),
        "sync_v2":exercise(include_str!("sync-v2.json"), 30, 9..52, true)
    });
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/verification");
    std::fs::create_dir_all(&dir).unwrap();
    let json = serde_json::to_string_pretty(&report).unwrap();
    println!("{json}");
    if let Some(path) = std::env::var_os("EMOTION_RENDER_BASELINE") {
        let baseline: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for scene in ["motion_v1", "sync_v2"] {
            for metric in ["preview_p95_ms", "export_ms"] {
                let previous = baseline[scene][metric].as_f64().unwrap();
                let current = report[scene][metric].as_f64().unwrap();
                assert!(previous > 0.0);
                if current > previous * 1.10 {
                    eprintln!(
                        "::warning::{scene} {metric} increased from {previous:.2} to {current:.2}"
                    );
                }
            }
        }
    }
    std::fs::write(dir.join("render.json"), json).unwrap();
}
