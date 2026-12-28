use super::*;
use emotion_project::{Asset, Clip, Content};
use serde_json::json;
#[test]
fn generated_sources() {
    let Some(bin) = crate::models::runtime::external("ffmpeg") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    let files = crate::tools::files(folder);
    std::fs::create_dir(&files.assets).unwrap();
    files.ensure_cache().unwrap();
    let mut p = Project::new("Sound");
    p.assets.push(Asset {
        id: "a".into(),
        file: "voice.wav".into(),
        name: "voice".into(),
        media: Media::Audio { frames: 120 },
    });
    p.clips.push(Clip {
        id: "c".into(),
        track: "track-1".into(),
        label: "".into(),
        start: 60,
        duration: 45,
        motion: Default::default(),
        fade: [0, 0],
        content: Content::Audio {
            asset: "a".into(),
            from: 45,
            volume: 1.,
        },
    });
    let audio = files.asset(&p.assets[0]);
    assert!(
        Command::new(&bin)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "aevalsrc=0.2*sin(440*2*PI*t)*lt(mod(t\\,1)\\,0.5):s=48000:d=3.5"
            ])
            .arg(&audio)
            .status()
            .unwrap()
            .success()
    );
    let query = |id: &str| json!({"id":id,"what":["pauses"]});
    let run = |q: Value| measure(folder, &p, &q, None, || false).unwrap();
    let pauses = run(query("a"));
    for t in ["0.500s–1.000s", "1.500s–2.000s", "2.500s–3.000s"] {
        assert!(pauses.contains(t), "{pauses}")
    }
    let cache = files.peaks(&p.assets[0]);
    std::fs::write(&cache, emotion_render::peaks(&audio).unwrap()).unwrap();
    let trimmed = run(query("c"));
    assert!(
        trimmed.contains("1.500s/f60–2.000s/f75")
            && trimmed.contains("2.500s/f90–3.000s/f105")
            && !trimmed.contains("0.500s"),
        "{trimmed}"
    );
    std::fs::write(&cache, [0; 400]).unwrap();
    assert!(run(json!({"id":"a","what":["pauses","loudness"]})).contains("0.000s–4.000s"));
    std::fs::remove_file(cache).unwrap();
    let n = std::cell::Cell::new(0);
    assert_eq!(
        measure(folder, &p, &query("a"), None, || {
            n.set(n.get() + 1);
            n.get() > 2
        }),
        Err("Stopped.".into())
    );
    p.assets[0].file = "cuts.mp4".into();
    p.assets[0].media = Media::Video {
        width: 64,
        height: 64,
        turn: 0,
        frames: 90,
        sound: false,
    };
    assert!(
        Command::new(bin)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=black:s=64x64:r=4:d=3",
                "-vf",
                "negate=enable='between(t,1,1.99)'",
                "-c:v",
                "mpeg4"
            ])
            .arg(files.asset(&p.assets[0]))
            .status()
            .unwrap()
            .success()
    );
    let cuts = measure(
        folder,
        &p,
        &json!({"id":"a","what":["cuts","pauses"]}),
        None,
        || false,
    )
    .unwrap();
    assert!(
        cuts.contains("no sound") && cuts.ends_with("Estimated cuts\n1.000s\n2.000s"),
        "{cuts}"
    );
    let outside = tempfile::NamedTempFile::new().unwrap();
    p.assets[0].file = outside.path().to_str().unwrap().into();
    assert!(
        measure(folder, &p, &query("a"), None, || false)
            .unwrap_err()
            .contains("outside")
    );
}

#[test]
fn two_hours_cached_range_limit_and_missing_source() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path();
    let files = crate::tools::files(folder);
    std::fs::create_dir(&files.assets).unwrap();
    files.ensure_cache().unwrap();
    let mut p = Project::new("Long");
    let mut asset = Asset {
        id: "a".into(),
        name: "test".into(),
        file: "test.wav".into(),
        media: Media::Audio { frames: 216000 },
    };
    p.assets.push(asset.clone());
    let run = |p: &Project, q: Value| measure(folder, p, &q, Some(Path::new("absent")), || false);
    let query = json!({"id":"a","what":["pauses"]});
    assert!(run(&p, query.clone()).unwrap_err().contains("missing"));
    std::fs::write(files.asset(&asset), []).unwrap();
    let mut peaks = vec![40u8; 720_000];
    for second in peaks.chunks_mut(100) {
        second[..50].fill(1)
    }
    std::fs::write(files.peaks(&asset), peaks).unwrap();
    let result = run(&p, query.clone()).unwrap();
    assert_eq!(result.lines().count(), 203);
    assert!(result.ends_with("7000 entries omitted."));
    let range = run(
        &p,
        json!({"id":"a","what":["loudness","pauses"],"from":7199,"to":7200}),
    )
    .unwrap();
    assert!(range.contains("7199.000s–7199.500s") && range.contains("Loudest 7199.500s"));
    assert!(range.lines().count() <= 64);
    let lower = run(
        &p,
        json!({"id":"a","what":["pauses"],"threshold_db":-40,"to":1}),
    )
    .unwrap();
    assert!(!lower.contains("0.500s"));
    asset.media = Media::Image {
        width: 1,
        height: 1,
    };
    p.assets[0] = asset;
    assert!(run(&p, query).unwrap_err().contains("picture"));
}

#[cfg(unix)]
#[test]
fn link_to_an_external_source_is_rejected() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::NamedTempFile::new().unwrap();
    let mut p = Project::new("Links");
    let files = crate::tools::files(root.path());
    std::fs::create_dir(&files.assets).unwrap();
    p.assets.push(Asset {
        id: "a".into(),
        name: "a".into(),
        file: "link.wav".into(),
        media: Media::Audio { frames: 30 },
    });
    std::os::unix::fs::symlink(outside.path(), files.asset(&p.assets[0])).unwrap();
    let q = json!({"id":"a","what":["pauses"]});
    assert!(
        measure(root.path(), &p, &q, None, || false)
            .unwrap_err()
            .contains("outside")
    );
}
