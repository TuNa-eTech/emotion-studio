//! Measures what the preview depends on, and checks the preview against an exported file.
//!
//! ```sh
//! cargo run --release -p emotion-render --example measure
//! ```
//! The comparison decodes the exported file with the `ffmpeg` command.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use emotion_project::{Content, Edit, Project, Size};
use emotion_render::{Export, FrameRender, Progress, Quality, export};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> Result<()> {
    let project = Arc::new(Project::demo());
    let mut draw = FrameRender::new()?;

    let frames: Vec<u32> = (0..project.duration).collect();
    report("in order", &time_frames(&mut draw, &project, &frames)?);
    // 7919 is prime, so this visits frames far apart from each other.
    let jumps: Vec<u32> = (0..200).map(|i| i * 7919 % project.duration).collect();
    report("seeking", &time_frames(&mut draw, &project, &jumps)?);

    let started = Instant::now();
    draw.with_project(&project, &Arc::default(), 1.0, |frames| {
        frames.render(0, true)
    })?;
    println!("reload after an edit: {:.1} ms", ms(started.elapsed()));

    std::fs::create_dir_all("out")?;
    let how = Export {
        scale: 1.0,
        quality: Quality::Best,
    };
    for size in Size::ALL {
        let mut project = Project::demo();
        project.apply(Edit::SetSize { size })?;
        // The frame number has to be in view, or still parts look the same in every frame.
        for clip in project.clips.iter_mut().filter(|c| c.id == "counter") {
            clip.content = Content::FrameCounter {
                x: 64.0,
                y: size.pixels()[1] as f32 - 60.0,
                size: 40.0,
                fill: "#c7d2fe".into(),
            };
        }
        let project = Arc::new(project);
        let output = format!("out/demo-{}.mp4", size.name().replace(':', "x"));
        let output = Path::new(&output);
        let started = Instant::now();
        let progress = Arc::new(Progress::default());
        export(&project, &Arc::default(), how, output, &progress)?;
        println!(
            "\n{}: exported {} frames in {:.2} s",
            size.name(),
            project.duration,
            started.elapsed().as_secs_f64(),
        );
        compare(&mut draw, &project, output)?;
    }
    Ok(())
}

fn time_frames(
    draw: &mut FrameRender,
    project: &Arc<Project>,
    frames: &[u32],
) -> Result<Vec<Duration>> {
    Ok(draw.with_project(project, &Arc::default(), 1.0, |draw| {
        let costs = frames.iter().map(|&f| draw.render(f, true).map(|p| p.cost));
        costs.collect()
    })?)
}

fn report(name: &str, costs: &[Duration]) {
    // The first frames compile shaders and fill the glyph cache.
    let first = costs[0];
    let mut rest = costs[1..].to_vec();
    rest.sort();
    let at = |q: f64| ms(rest[((rest.len() - 1) as f64 * q) as usize]);
    println!(
        "{name}: first {:.1} ms, then p50 {:.1} ms, p95 {:.1} ms, max {:.1} ms",
        ms(first),
        at(0.5),
        at(0.95),
        at(1.0),
    );
}

/// Every sampled preview frame has to be closest to the exported frame of the same number.
fn compare(draw: &mut FrameRender, project: &Arc<Project>, output: &Path) -> Result<()> {
    let mut off = 0;
    let mut worst = f64::INFINITY;
    for frame in (1..project.duration - 1).step_by(23) {
        let preview = draw
            .with_project(project, &Arc::default(), 1.0, |frames| {
                frames.render(frame, true)
            })?
            .bgra;
        let mut scores = Vec::new();
        for candidate in [frame - 1, frame, frame + 1] {
            scores.push((psnr(&preview, &decode(output, candidate)?), candidate));
        }
        let best = scores
            .iter()
            .copied()
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        worst = worst.min(scores[1].0);
        if best.1 != frame {
            off += 1;
            println!("frame {frame}: closest to exported frame {}", best.1);
        }
    }
    println!("preview against export: {off} frames out of step, lowest PSNR {worst:.1} dB");
    if off > 0 {
        return Err("the preview and the export disagree".into());
    }
    Ok(())
}

fn decode(file: &Path, frame: u32) -> Result<Vec<u8>> {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(file)
        .args([
            "-vf",
            &format!("select=eq(n\\,{frame}),scale=in_color_matrix=bt709:in_range=tv:out_range=pc"),
        ])
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "bgra", "-"])
        .output()?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err(format!("ffmpeg: {}", String::from_utf8_lossy(&out.stderr)).into());
    }
    Ok(out.stdout)
}

/// Peak signal to noise ratio of the color channels.
fn psnr(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sum: f64 = a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .flat_map(|(a, b)| (0..3).map(move |i| f64::from(a[i].abs_diff(b[i])).powi(2)))
        .sum();
    let mean = sum / (a.len() / 4 * 3) as f64;
    if mean == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (255.0_f64.powi(2) / mean).log10()
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}
