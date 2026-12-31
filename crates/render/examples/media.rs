//! Measures a video file the way the app uses it: the light copy, playback over cuts, and what an
//! edit costs.
//!
//! ```sh
//! cargo run --release -p emotion-render --example media -- FILE...
//! ```

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use emotion_project::{Asset, Clip, Files, Media, Project};
use emotion_render::{FrameRender, Frames, Probe, Progress, make_light, peaks, probe};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const FPS: u32 = 30;
const CUTS: u32 = 8;

fn main() -> Result<()> {
    for file in std::env::args().skip(1) {
        measure(&PathBuf::from(file))?;
    }
    Ok(())
}

fn measure(file: &Path) -> Result<()> {
    let found = probe(file)?;
    println!("\n{}: {found:?}", file.display());
    let started = Instant::now();
    let values = peaks(file).map_or(0, |p| p.len());
    println!("waveform: {values} values in {:.0} ms", ms(started));
    let Probe::Video {
        size: [width, height],
        turn,
        seconds,
        sound,
    } = found
    else {
        return Ok(());
    };
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let asset = Asset {
        id: "video".into(),
        name: name.clone().into(),
        file: name.clone().into(),
        media: Media::Video {
            width,
            height,
            turn,
            frames: (seconds * f64::from(FPS)) as u32,
            sound,
        },
    };
    let cache = std::env::temp_dir().join(format!("emotion-measure-{}", std::process::id()));
    std::fs::create_dir_all(&cache)?;
    let files = Arc::new(Files {
        assets: file.parent().unwrap_or(Path::new(".")).into(),
        cache: cache.clone(),
    });

    let started = Instant::now();
    make_light(&asset, &files, FPS, &Arc::new(Progress::default()))?;
    let bytes = std::fs::metadata(files.light(&asset))?.len();
    println!(
        "light copy: {:.1} s for {seconds:.1} s of video, {:.1} MB",
        ms(started) / 1000.0,
        bytes as f64 / 1e6,
    );

    let frames = asset.media.frames().unwrap_or(1);
    let part = (frames / CUTS).min(FPS);
    let mut project = Project::new("measure");
    // Every part from somewhere else in the file.
    project.clips = (0..CUTS)
        .map(|i| {
            let mut content = asset.content(project.size.pixels()).unwrap();
            content.set_from(i * 5 % CUTS * part);
            Clip {
                id: format!("part-{i}"),
                track: "track-1".into(),
                label: String::new(),
                start: i * part,
                duration: part,
                content,
                motion: [[0.0; 2]; 2],
                fade: [0, 0],
            }
        })
        .collect();
    project.duration = CUTS * part;
    project.assets = vec![asset];
    let project = Arc::new(project);
    let mut draw = FrameRender::new()?;
    for sharp in [false, true] {
        let of = if sharp { "the file" } else { "the light copy" };
        draw.with_project(&project, &files, 1.0, |frames| {
            let costs = (0..project.duration).map(|f| cost(frames, f, sharp));
            println!("{CUTS} cuts from {of}: {}", spread(costs.collect()));
            let jumps = (0..40).map(|i| cost(frames, i * 7919 % project.duration, sharp));
            println!("  jumps: {}", spread(jumps.collect()));
            Ok(())
        })?;
        let reloads = (0..10).map(|i| {
            let started = Instant::now();
            let drawn = draw.with_project(&project, &files, 1.0, |f| f.render(i * 9, sharp));
            drawn.map_or(f64::NAN, |_| ms(started))
        });
        println!("  after an edit: {}", spread(reloads.collect()));
    }
    std::fs::remove_dir_all(cache)?;
    Ok(())
}

fn cost(frames: &mut dyn Frames, frame: u32, sharp: bool) -> f64 {
    let picture = frames.render(frame, sharp);
    picture.map_or(f64::NAN, |p| p.cost.as_secs_f64() * 1000.0)
}

fn spread(mut costs: Vec<f64>) -> String {
    costs.sort_by(f64::total_cmp);
    let at = |q: f64| costs[((costs.len() - 1) as f64 * q) as usize];
    let late = costs
        .iter()
        .filter(|c| **c > 1000.0 / f64::from(FPS))
        .count();
    format!(
        "p50 {:.1} p95 {:.1} max {:.1} ms, {late} of {} slower than a frame",
        at(0.5),
        at(0.95),
        at(1.0),
        costs.len()
    )
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}
