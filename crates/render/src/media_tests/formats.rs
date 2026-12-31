//! The less common formats the import offers, read, drawn and played by the FFmpeg the app is
//! built with. The files are made by the `ffmpeg` command.

use std::process::Command;

use super::*;

/// Every container beside MP4, MOV, WebM and MKV, with codecs that are usual in it.
const VIDEOS: [(&str, &str, &str); 9] = [
    // Compressed sound makes the command put the first picture a frame late.
    ("avi", "mpeg4", "pcm_s16le"),
    ("mpg", "mpeg2video", "mp2"),
    ("mpeg", "mpeg2video", "mp2"),
    ("mts", "mpeg2video", "ac3"),
    ("ts", "mpeg2video", "aac"),
    ("wmv", "wmv2", "wmav2"),
    ("flv", "flv1", "aac"),
    ("3gp", "mpeg4", "aac"),
    ("mxf", "mpeg2video", "pcm_s16le"),
];

const SOUNDS: [(&str, &str); 8] = [
    ("aiff", "pcm_s16be"),
    ("aif", "pcm_s16be"),
    ("caf", "pcm_s16le"),
    ("m4b", "aac"),
    ("mp2", "mp2"),
    ("wma", "wmav2"),
    ("ac3", "ac3"),
    ("opus", "libopus"),
];

fn convert(from: &Path, to: &Path, options: &[&str]) {
    let made = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(from)
        .args(options)
        .arg(to)
        .output()
        .expect("install ffmpeg for the format tests");
    let said = String::from_utf8_lossy(&made.stderr);
    assert!(made.status.success(), "{}: {said}", to.display());
}

#[test]
fn videos_in_other_formats_show_the_right_frames_and_play() {
    let folder = Folder::new();
    let files = folder.files();
    folder.video();
    let from = files.assets.join("video.mp4");
    let mut draw = FrameRender::new().unwrap();
    for (extension, picture, sound) in VIDEOS {
        let name = format!("other.{extension}");
        let path = files.assets.join(&name);
        let options = ["-c:v", picture, "-q:v", "2", "-c:a", sound, "-ar", "48000"];
        convert(&from, &path, &options);
        let (name, path) = if needs_rewrap(extension) {
            let name = format!("{extension}.mkv");
            let copy = files.assets.join(&name);
            rewrap(&path, &copy).unwrap();
            let once = std::fs::read(&copy).unwrap();
            rewrap(&path, &copy).unwrap();
            // A lost file is found again by its content.
            assert!(once == std::fs::read(&copy).unwrap(), "{name} differs");
            (name, copy)
        } else {
            (name, path)
        };
        let Ok(Probe::Video {
            size,
            turn,
            seconds,
            sound: true,
        }) = probe(&path)
        else {
            panic!("{name}: {:?}", probe(&path))
        };
        assert_eq!((size, turn), ([960, 540], 0), "{name}");
        assert!((seconds - 3.0).abs() < 0.15, "{name}: {seconds}");
        let media = Media::Video {
            width: 960,
            height: 540,
            turn: 0,
            frames: LENGTH,
            sound: true,
        };
        let video = asset(extension, &name, media);
        let mut project = project(vec![video.clone()]);
        project.clips = vec![clip("v", video.content([1920, 1080]).unwrap(), 0, LENGTH)];
        project.duration = LENGTH;
        make_light(&video, &files, 30, &Arc::default()).unwrap();
        let project = Arc::new(project);
        draw.with_project(&project, &files, 0.5, |frames| {
            // The original and the light copy, forwards and back.
            for (at, sharp) in [10, 60, 30]
                .into_iter()
                .flat_map(|f| [(f, true), (f, false)])
            {
                let found = shown(&frames.render(at, sharp)?);
                assert!(
                    (found - at as f32).abs() < 0.3,
                    "{name}, sharp {sharp}: {found} for {at}"
                );
            }
            Ok(())
        })
        .unwrap();
        let out = folder.0.join("out.mp4");
        write(&project, &files, &out);
        let (start, end) = tone_in(&out).unwrap();
        assert!(
            (start - TONE.start).abs() < 0.12 && (end - TONE.end).abs() < 0.12,
            "{name}: {start} {end}"
        );
    }
}

#[test]
fn sounds_in_other_formats_are_read_and_heard() {
    let folder = Folder::new();
    let files = folder.files();
    folder.tone();
    for (extension, codec) in SOUNDS {
        let path = files.assets.join(format!("other.{extension}"));
        let mut options = vec!["-c:a", codec, "-ar", "48000"];
        if extension == "m4b" {
            options.extend(["-f", "mp4"]);
        }
        convert(&files.assets.join("tone.wav"), &path, &options);
        let Ok(Probe::Audio { seconds }) = probe(&path) else {
            panic!("{extension}: {:?}", probe(&path))
        };
        assert!((seconds - 3.0).abs() < 0.1, "{extension}: {seconds}");
        let peaks = peaks(&path).unwrap();
        assert!(peaks.iter().any(|p| *p > 100), "{extension} is silent");
        let (start, _) = tone_in(&path).unwrap();
        assert!((start - TONE.start).abs() < 0.12, "{extension}: {start}");
    }
}
