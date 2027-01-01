//! Pictures, videos and sounds from files, through the preview, the light copies and the export.
//! Media is generated locally. The golden checks also use ffmpeg and ffprobe.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use emotion_project::{Asset, Clip, Content, Edit, Files, Media, Project, Track};
use fframes::media::PreloadedAudioData;

use crate::{
    Export, FrameRender, PreviewEngine, Probe, Progress, Quality, RATE, Shown, Speaker, export,
    make_light, needs_rewrap, peaks, probe, rewrap,
};

/// Length of the test files in frames.
const LENGTH: u32 = 90;
/// When the tone in them plays, in seconds.
const TONE: std::ops::Range<f64> = 1.0..1.5;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "emotion-media-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::create_dir_all(dir.join("cache")).unwrap();
        Self(dir)
    }

    fn files(&self) -> Arc<Files> {
        Arc::new(Files {
            assets: self.0.join("assets"),
            cache: self.0.join("cache"),
        })
    }

    /// Three seconds with a tone in the second one.
    fn tone(&self) -> Asset {
        let samples: Vec<f32> = (0..3 * RATE)
            .map(|i| f64::from(i) / f64::from(RATE))
            .map(|t| {
                if TONE.contains(&t) {
                    (t * 2764.6).sin() as f32 * 0.5
                } else {
                    0.0
                }
            })
            .collect();
        let wav = fframes::encode_wav(&samples, &samples, RATE as usize, false);
        std::fs::write(self.files().assets.join("tone.wav"), wav).unwrap();
        asset("tone", "tone.wav", Media::Audio { frames: LENGTH })
    }

    /// A white bar that moves 10 points to the right with every frame, and the tone.
    fn video(&self) -> Asset {
        let tone = self.tone();
        let mut project = project(vec![tone.clone()]);
        let bar = Content::Rect {
            x: 200.0,
            y: 0.0,
            width: 200.0,
            height: 1080.0,
            radius: 0.0,
            fill: "#fff".into(),
        };
        let mut bar = clip("bar", bar, 0, LENGTH);
        bar.motion = [[0.0; 2], [10.0 * (LENGTH - 1) as f32, 0.0]];
        project.clips = vec![
            bar,
            clip("tone", tone.content([1920, 1080]).unwrap(), 0, LENGTH),
        ];
        project.duration = LENGTH;
        let file = self.files().assets.join("video.mp4");
        write(&project, &self.files(), &file);
        let media = Media::Video {
            width: 960,
            height: 540,
            turn: 0,
            frames: LENGTH,
            sound: true,
        };
        asset("video", "video.mp4", media)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(project: &Project, files: &Arc<Files>, to: &Path) {
    let how = Export {
        scale: 0.5,
        quality: Quality::Best,
    };
    let project = Arc::new(project.clone());
    export(&project, files, how, to, &Arc::new(Progress::default())).unwrap();
}

fn asset(id: &str, file: &str, media: Media) -> Asset {
    Asset {
        id: id.into(),
        name: file.into(),
        file: file.into(),
        media,
    }
}

fn clip(id: &str, content: Content, start: u32, duration: u32) -> Clip {
    Clip {
        id: id.into(),
        track: "track-1".into(),
        label: id.into(),
        start,
        duration,
        content,
        motion: [[0.0; 2]; 2],
        fade: [0, 0],
    }
}

fn project(assets: Vec<Asset>) -> Project {
    Project {
        assets,
        ..Project::new("test")
    }
}

/// A project that shows and plays frames 30..90 of the video at 15..75.
fn with_video(folder: &Folder) -> Project {
    let video = folder.video();
    let mut content = video.content([1920, 1080]).unwrap();
    content.set_from(30);
    let mut project = project(vec![video]);
    project.clips = vec![clip("v", content, 15, 60)];
    project.duration = 75;
    project
}

/// The frame of the test video a picture shows, from where the bar is.
fn shown(picture: &crate::PreviewFrame) -> f32 {
    let row = picture.height as usize / 2 * picture.width as usize * 4;
    let pixels = picture.bgra[row..].chunks(4).take(picture.width as usize);
    let white: Vec<usize> = pixels
        .enumerate()
        .filter(|(_, p)| p[1] > 128)
        .map(|(x, _)| x)
        .collect();
    assert!(!white.is_empty(), "frame {} shows no bar", picture.frame);
    let middle = (white[0] + white[white.len() - 1] + 1) as f32 / 2.0;
    (middle * 1920.0 / picture.width as f32 - 300.0) / 10.0
}

/// Seconds at which the sound of a file starts and stops.
fn tone_in(file: &Path) -> Option<(f64, f64)> {
    let sound = PreloadedAudioData::decode_raw_file_stereo(Some(RATE), &file.to_path_buf());
    let sound = sound.ok()?;
    let loud = |s: &f32| s.abs() > 0.1;
    let first = sound.samples.iter().position(loud)?;
    let last = sound.samples.iter().rposition(loud)?;
    Some((
        first as f64 / f64::from(RATE),
        last as f64 / f64::from(RATE),
    ))
}

#[test]
fn a_probe_tells_pictures_videos_and_sounds_apart() {
    let folder = Folder::new();
    let files = folder.files();
    folder.video();
    let Probe::Video {
        size,
        turn,
        seconds,
        sound,
    } = probe(&files.assets.join("video.mp4")).unwrap()
    else {
        panic!("not a video")
    };
    assert_eq!((size, turn, sound), ([960, 540], 0, true));
    assert!((seconds - 3.0).abs() < 0.05, "{seconds}");
    let Probe::Audio { seconds } = probe(&files.assets.join("tone.wav")).unwrap() else {
        panic!("not a sound")
    };
    assert!((seconds - 3.0).abs() < 0.01, "{seconds}");
    let picture = files.assets.join("a.png");
    image::RgbImage::new(30, 20).save(&picture).unwrap();
    assert_eq!(probe(&picture).unwrap(), Probe::Image { size: [30, 20] });
    std::fs::write(files.assets.join("a.txt"), "words").unwrap();
    for name in ["a.txt", "gone.mp4"] {
        assert!(probe(&files.assets.join(name)).is_err(), "{name}");
    }
}

#[test]
fn the_light_copy_and_the_export_show_the_same_frames_as_the_file() {
    let folder = Folder::new();
    let files = folder.files();
    let project = with_video(&folder);
    let mut draw = FrameRender::new().unwrap();
    let at = [15, 16, 40, 73, 74, 20];
    let mut look = |project: &Project, sharp: bool| {
        let project = Arc::new(project.clone());
        draw.with_project(&project, &files, 0.5, |frames| {
            let copy = files.light(&project.assets[0]).is_file();
            assert_eq!(frames.has_light(20), copy);
            at.iter()
                .map(|f| Ok(shown(&frames.render(*f, sharp)?)))
                .collect::<Result<Vec<f32>, crate::Error>>()
        })
        .unwrap()
    };
    let same = |found: Vec<f32>| {
        for (frame, found) in at.iter().zip(found) {
            let wanted = (frame - 15 + 30) as f32;
            assert!(
                (found - wanted).abs() < 0.3,
                "{frame}: {found} for {wanted}"
            );
        }
    };
    same(look(&project, true));
    make_light(&project.assets[0], &files, 30, &Arc::default()).unwrap();
    same(look(&project, false));
    same(look(&project, true));

    let file = files.assets.join("again.mp4");
    write(&project, &files, &file);
    let mut again = self::project(vec![asset("again", "again.mp4", project.assets[0].media)]);
    let content = again.assets[0].content([1920, 1080]).unwrap();
    again.clips = vec![clip("v", content, 0, 75)];
    again.duration = 75;
    same(look(&again, true));
    // The tone is at 1.0 s of the video, whose frame 30 is at 0.5 s of the project.
    let (start, end) = tone_in(&file).unwrap();
    assert!(
        (start - 0.5).abs() < 0.01 && (end - 1.0).abs() < 0.01,
        "{start} {end}"
    );
}

#[test]
fn volume_mute_and_fades_are_in_the_export() {
    let folder = Folder::new();
    let files = folder.files();
    let tone = folder.tone();
    let mut project = project(vec![tone.clone()]);
    let content = tone.content([1920, 1080]).unwrap();
    project.clips = vec![clip("tone", content.clone(), 0, 60)];
    project.duration = 60;
    let file = folder.0.join("out.mp4");
    let loudest = |project: &Project| {
        write(project, &files, &file);
        let found = peaks(&file).unwrap_or_default();
        // The middle of the tone.
        found.get(120..130).map_or(0, |p| *p.iter().max().unwrap())
    };
    assert!(
        (120..136).contains(&loudest(&project)),
        "{}",
        loudest(&project)
    );
    let mut quiet = project.clone();
    quiet.clips[0].content.set_volume(0.25);
    assert!((28..36).contains(&loudest(&quiet)), "{}", loudest(&quiet));
    let mut faded = project.clone();
    // Half way through a fade over the last 1.5 s: sin(45°).
    faded.clips[0].fade = [0, 45];
    assert!((80..100).contains(&loudest(&faded)), "{}", loudest(&faded));
    let muted = Edit::SetTrack {
        track: Track {
            muted: true,
            ..project.tracks[0].clone()
        },
    };
    project.apply(muted).unwrap();
    assert_eq!(loudest(&project), 0);
}

#[test]
fn an_export_names_the_file_that_is_gone() {
    let folder = Folder::new();
    let project = with_video(&folder);
    let files = folder.files();
    std::fs::remove_file(files.asset(&project.assets[0])).unwrap();
    let how = Export {
        scale: 0.25,
        quality: Quality::Small,
    };
    let file = folder.0.join("out.mp4");
    let project = Arc::new(project);
    let error = export(&project, &files, how, &file, &Arc::default()).unwrap_err();
    assert!(error.to_string().contains("video.mp4"), "{error}");
    assert!(!file.exists());
    // The preview shows that something is missing.
    let grey = FrameRender::new()
        .unwrap()
        .with_project(&project, &files, 0.25, |frames| {
            Ok(frames.render(20, true)?.bgra[..3].to_vec())
        });
    assert_eq!(grey.unwrap(), [0x46, 0x3f, 0x3f]);
}

/// A speaker whose time the test sets.
#[derive(Default)]
struct Fake {
    heard: AtomicU64,
    taken: Mutex<Vec<f32>>,
    playing: AtomicUsize,
}

impl Speaker for Fake {
    fn push(&self, samples: &[f32]) -> usize {
        let mut taken = self.taken.lock().unwrap();
        // It holds a fifth of a second.
        let room = self.heard.load(Ordering::Relaxed) as usize + RATE as usize / 5;
        let pairs = room.saturating_sub(taken.len() / 2).min(samples.len() / 2);
        taken.extend(&samples[..pairs * 2]);
        pairs
    }

    fn play(&self) {
        self.playing.fetch_add(1, Ordering::Relaxed);
    }

    fn stop(&self) {
        self.taken.lock().unwrap().clear();
        self.heard.store(0, Ordering::Relaxed);
    }

    fn heard(&self) -> u64 {
        self.heard.load(Ordering::Relaxed)
    }

    fn is_lost(&self) -> bool {
        false
    }
}

impl Fake {
    /// Plays on to a time, as fast as it is filled.
    fn run_to(&self, seconds: f64) {
        let end = (seconds * f64::from(RATE)) as u64;
        until(|| {
            let ready = self.taken.lock().unwrap().len() as u64 / 2;
            self.heard.store(ready.min(end), Ordering::Relaxed);
            ready >= end
        });
    }

    /// Seconds at which the sound given so far gets loud.
    fn tones(&self) -> Vec<f64> {
        let taken = self.taken.lock().unwrap();
        let mut tones = Vec::new();
        let mut silence = RATE;
        for (i, pair) in taken.chunks(2).enumerate() {
            if pair[0].abs() > 0.1 {
                if silence > RATE / 10 {
                    tones.push(i as f64 / f64::from(RATE));
                }
                silence = 0;
            } else {
                silence += 1;
            }
        }
        tones
    }
}

fn until(mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "it takes too long"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn engine(project: &Project, folder: &Folder) -> (PreviewEngine, Arc<Fake>, mpsc::Receiver<Shown>) {
    let (sender, shown) = mpsc::channel();
    let fake = Arc::new(Fake::default());
    let speaker = fake.clone();
    let engine = PreviewEngine::spawn(
        Arc::new(project.clone()),
        folder.files(),
        0.1,
        Box::new(move || Some(speaker.clone())),
        move |frame| {
            let _ = sender.send(frame);
        },
    );
    (engine, fake, shown)
}

fn with_tone(folder: &Folder) -> Project {
    let tone = folder.tone();
    let mut project = project(vec![tone.clone()]);
    project.clips = vec![clip("tone", tone.content([1920, 1080]).unwrap(), 0, 60)];
    project.duration = 60;
    project
}

#[test]
fn the_picture_follows_what_the_speaker_has_played() {
    let folder = Folder::new();
    let (engine, speaker, _shown) = engine(&with_tone(&folder), &folder);
    engine.seek(15);
    engine.play();
    until(|| speaker.playing.load(Ordering::Relaxed) == 1);
    // However long that takes, nothing moves before the sound does.
    assert_eq!(engine.frame(), 15);
    speaker.run_to(0.5);
    assert_eq!(engine.frame(), 30);
    // Just before the end: the picture is a little ahead.
    speaker.run_to(1.48);
    assert_eq!(engine.frame(), 59);
    // It loops after 2 s of project, without a gap: 0.5 s and 1.5 s + 1.0 s from here.
    speaker.run_to(3.0);
    assert_eq!(engine.frame(), 45);
    let tones = speaker.tones();
    assert_eq!(tones.len(), 2, "{tones:?}");
    assert!(
        (tones[0] - 0.5).abs() < 0.01 && (tones[1] - 2.5).abs() < 0.01,
        "{tones:?}"
    );
    engine.pause();
    assert_eq!(engine.frame(), 45);
    until(|| speaker.heard() == 0);
    assert!(!engine.is_playing());
}

#[test]
fn an_edit_changes_the_sound_without_a_stop() {
    let folder = Folder::new();
    let mut project = with_tone(&folder);
    let (engine, speaker, _shown) = engine(&project, &folder);
    engine.play();
    until(|| speaker.playing.load(Ordering::Relaxed) == 1);
    speaker.run_to(0.2);
    project.clips[0].content.set_from(15);
    engine.set_project(Arc::new(project.clone()));
    // The mix is replaced within a moment; what was given before still plays.
    std::thread::sleep(Duration::from_millis(50));
    speaker.run_to(1.2);
    assert_eq!(speaker.playing.load(Ordering::Relaxed), 1);
    let tones = speaker.tones();
    assert!((tones[0] - 0.5).abs() < 0.01, "{tones:?}");
    assert_eq!(engine.frame(), 36);

    // With nothing left to hear it goes on by itself.
    project.clips[0].content.set_volume(0.0);
    engine.set_project(Arc::new(project));
    let before = engine.frame();
    until(|| engine.frame() != before);
    assert!(engine.is_playing());
}

#[test]
fn without_a_speaker_the_picture_still_plays() {
    let folder = Folder::new();
    let project = Arc::new(with_tone(&folder));
    let none = Box::new(|| None);
    let engine = PreviewEngine::spawn(project, folder.files(), 0.1, none, |_| {});
    engine.play();
    until(|| engine.frame() > 3);
}

#[test]
fn a_still_picture_gets_sharp_after_a_moment() {
    let folder = Folder::new();
    let project = with_video(&folder);
    make_light(&project.assets[0], &folder.files(), 30, &Arc::default()).unwrap();
    let (engine, _speaker, shown) = engine(&project, &folder);
    engine.seek(20);
    let wait = Duration::from_secs(20);
    let frames: Vec<_> = std::iter::from_fn(|| shown.recv_timeout(wait).ok())
        .map(|s| (s.picture.frame, s.sharp))
        .take_while(|f| *f != (20, true))
        .collect();
    assert_eq!(frames.last(), Some(&(20, false)));
}

#[test]
fn export_range_preserves_original_video_offset_and_audio_onset() {
    let folder = Folder::new();
    let files = folder.files();
    let project = Arc::new(with_video(&folder));
    let output = files.assets.join("cut.mp4");
    let progress = Arc::new(Progress::default());
    let how = Export {
        scale: 0.5,
        quality: Quality::Best,
    };
    crate::export_range(&project, &files, how, 9..38, &output, &progress).unwrap();
    assert_eq!(progress.frames(), 29);
    let (start, end) = tone_in(&output).unwrap();
    assert!(
        (start - 0.2).abs() < 0.012 && (end - 0.7).abs() < 0.012,
        "{start} {end}"
    );
    let mut result = self::project(vec![asset("cut", "cut.mp4", project.assets[0].media)]);
    result.clips = vec![clip(
        "cut",
        result.assets[0].content([1920, 1080]).unwrap(),
        0,
        29,
    )];
    result.duration = 29;
    FrameRender::new()
        .unwrap()
        .with_project(&Arc::new(result), &files, 0.5, |frames| {
            for frame in [6, 14, 28] {
                let actual = shown(&frames.render(frame, true)?);
                assert!(
                    (actual - (frame + 24) as f32).abs() < 0.3,
                    "frame {frame} shows {actual}"
                );
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn only_sources_visible_or_audible_in_the_selection_are_required() {
    let folder = Folder::new();
    let files = folder.files();
    let mut doc = with_video(&folder);
    std::fs::remove_file(files.asset(&doc.assets[0])).unwrap();
    let output = folder.0.join("result.mp4");
    let attempt = |doc: &Project, range| {
        crate::export_range(
            &Arc::new(doc.clone()),
            &files,
            Export {
                scale: 0.25,
                quality: Quality::Small,
            },
            range,
            &output,
            &Arc::default(),
        )
    };
    assert!(attempt(&doc, 0..0).is_err());
    assert!(attempt(&doc, 0..76).is_err());
    attempt(&doc, 0..15).unwrap();
    doc.tracks[0].hidden = true;
    assert!(matches!(
        attempt(&doc, 15..30),
        Err(crate::Error::MissingRequiredMedia(_))
    ));
    doc.tracks[0].muted = true;
    attempt(&doc, 15..30).unwrap();
}

mod fonts;
mod formats;
mod golden;
mod text;
