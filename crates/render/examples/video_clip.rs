//! Phase 0 spike: can the preview play a video clip? Plays files through fframes the way
//! `PreviewEngine` does (draw the frame due now, skip what was missed) and counts skipped frames.
//!
//! ```sh
//! cargo run --release -p emotion-render --example video_clip
//! ```
//! The test files are made with the `ffmpeg` command and kept in `out/spike`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use fframes::media::VideoMedia;
use fframes::{
    AudioMap, Clip, DynamicMediaProvider, FFramesContext, FFramesSyncedVideoFrame, Frame,
    Previewer, RenderOptions, Svgr, Video, svgr,
};
use fframes_skia_renderer::SkiaFrameRenderer;
use fframes_skia_renderer::metal::SkiaMetalCtx;

// `ffmpeg` encodes the files on the first run, so run it twice for quiet numbers.
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const WIDTH: usize = 1920;
const HEIGHT: usize = 1080;
const PLAYED: f64 = 8.0;

/// How the file is used in the video, always under a moving shape.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shot {
    One,
    /// The same file again as a small picture.
    Two,
    /// Cut every second to another part of the file, one `Clip` per part.
    CutClips,
    /// The same cuts, read by position, so all parts share one decoder.
    CutShared,
}

/// Where in the file the second `second` of a cut video starts.
fn part(second: usize) -> f64 {
    (second * 7 % 9) as f64 + 0.5
}

impl Video for Shot {
    const FPS: usize = 30;
    const WIDTH: usize = WIDTH;
    const HEIGHT: usize = HEIGHT;

    fn duration(&self) -> fframes::Duration<'_> {
        fframes::Duration::Seconds(10.0)
    }

    fn audio(&self) -> AudioMap<'_> {
        AudioMap::none()
    }

    fn render_frame<'a>(&'a self, frame: Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        // Decoded at the size it is shown, so a 4K file does not upload 4K pixels.
        let second = frame.index / frame.fps;
        let main = match self {
            Self::One | Self::Two => {
                Clip::new("clip", 0.0..10.0).image_at_width(&frame, ctx, WIDTH as u32)
            }
            Self::CutClips => Clip::new("clip", part(second)..part(second) + 1.0)
                .at(second as f32)
                .image_at_width(&frame, ctx, WIDTH as u32),
            Self::CutShared => {
                let at = part(second) + (frame.index % frame.fps) as f64 / frame.fps as f64;
                frame
                    .video_frame_at(ctx, "clip", at, None)
                    .map(|image| image.into_image())
            }
        };
        let small = (*self == Self::Two)
            .then(|| Clip::new("clip", 2.0..10.0).image_at_width(&frame, ctx, 480))
            .flatten();
        let x = frame.index as f32 * 5.0;
        svgr!(
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" width={WIDTH} height={HEIGHT}>
                {main.map(|image| svgr!(
                    <image href={image.href()} x="0" y="0" width="1920" height="1080" />
                ))}
                {small.map(|image| svgr!(
                    <image href={image.href()} x="1400" y="60" width="480" height="270" />
                ))}
                <rect x={x} y="900" width="200" height="80" rx="20" fill="#f43f5e" />
            </svg>
        )
    }
}

fn main() -> Result<()> {
    // Keyframes every second, as phones write, and every 250 frames, the default of x264.
    let files = [
        (
            "1080p30 H.264, 1 s GOP",
            "h264-hd.mp4",
            "1920x1080",
            30,
            30,
            "16M",
        ),
        (
            "1080p30 H.264, 250 GOP",
            "h264-long.mp4",
            "1920x1080",
            30,
            250,
            "16M",
        ),
        (
            "1080p60 H.264, 1 s GOP",
            "h264-hd60.mp4",
            "1920x1080",
            60,
            60,
            "24M",
        ),
        (
            "2160p30 HEVC, 1 s GOP",
            "hevc-uhd.mp4",
            "3840x2160",
            30,
            30,
            "50M",
        ),
        // What a light copy for the preview would be: half size, keyframes only.
        ("540p30 light copy", "light.mp4", "960x540", 30, 1, "12M"),
    ];
    let gpu = SkiaMetalCtx::new(WIDTH, HEIGHT)?;
    for (name, file, size, fps, gop, rate) in files {
        let file = make(file, size, fps, gop, rate)?;
        for shot in [Shot::One, Shot::Two, Shot::CutClips, Shot::CutShared] {
            measure(&gpu, name, &file, fps as usize, shot)?;
        }
    }
    Ok(())
}

fn measure(gpu: &SkiaMetalCtx, name: &str, file: &Path, fps: usize, video: Shot) -> Result<()> {
    let media = DynamicMediaProvider::default().with_video(
        "clip",
        VideoMedia {
            metadata: None,
            path: file.into(),
        },
    );
    let options = RenderOptions {
        media: Some(&media),
        override_fps: Some(fps),
        ..Default::default()
    };
    let opened = Instant::now();
    let mut previewer = Previewer::new(&video, &options)?;
    let mut renderer = SkiaFrameRenderer::new(gpu);
    let mut draw = |frame: usize| -> Result<Duration> {
        let started = Instant::now();
        let mut pixels = previewer.render(frame, &mut renderer)?.pixels;
        // The copy to BGRA is part of what the preview does for every frame.
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        std::hint::black_box(&pixels);
        Ok(started.elapsed())
    };
    draw(0)?;
    let opening = opened.elapsed();
    // The engine makes a new `Previewer` after every edit, which closes all decoders.
    let mut reloads = Vec::new();
    for i in 0..10 {
        let started = Instant::now();
        let mut fresh = Previewer::new(&video, &options)?;
        fresh.render(fps * 3 + i * 5, &mut SkiaFrameRenderer::new(gpu))?;
        reloads.push(started.elapsed());
    }

    let mut costs = Vec::new();
    let mut skipped = 0;
    let mut last = 0;
    let due = (PLAYED * fps as f64) as usize;
    let started = Instant::now();
    loop {
        let now = (started.elapsed().as_secs_f64() * fps as f64) as usize;
        if now >= due {
            break;
        }
        if now == last {
            std::thread::sleep(Duration::from_micros(500));
            continue;
        }
        skipped += now - last - 1;
        last = now;
        costs.push(draw(now)?);
    }
    println!(
        "{name}, {video:?}: open {:.0} ms; play {}, skipped {skipped} of {due} ({:.2}%)",
        ms(opening),
        spread(&mut costs),
        skipped as f64 * 100.0 / due as f64,
    );

    // Scrubbing: small steps back and forth, then jumps all over the file.
    let total = 10 * fps;
    let mut steps = (0..20)
        .map(|i| draw(total / 2 - i * 2))
        .collect::<Result<Vec<_>>>()?;
    let mut jumps = (0..20)
        .map(|i| draw(i * 7919 % total))
        .collect::<Result<Vec<_>>>()?;
    println!(
        "  scrub back {}; jump {}\n  reload after an edit {}",
        spread(&mut steps),
        spread(&mut jumps),
        spread(&mut reloads)
    );
    Ok(())
}

fn spread(costs: &mut [Duration]) -> String {
    costs.sort();
    let at = |q: f64| ms(costs[((costs.len() - 1) as f64 * q) as usize]);
    format!(
        "p50 {:.1} p95 {:.1} max {:.1} ms",
        at(0.5),
        at(0.95),
        at(1.0)
    )
}

/// A 10 s file with moving detail at the bitrate of camera footage.
fn make(name: &str, size: &str, fps: u32, gop: u32, rate: &str) -> Result<PathBuf> {
    let file = Path::new("out/spike").join(name);
    if !file.exists() {
        std::fs::create_dir_all("out/spike")?;
        let source = format!("testsrc2=size={size}:rate={fps}:duration=10,noise=alls=6:allf=t");
        let encoder = if name.starts_with("hevc") {
            ["hevc_videotoolbox", "hvc1"]
        } else {
            ["libx264", "avc1"]
        };
        let done = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", &source])
            .args(["-c:v", encoder[0], "-tag:v", encoder[1], "-b:v", rate])
            .args(["-g", &gop.to_string(), "-pix_fmt", "yuv420p", "-y"])
            .arg(&file)
            .status()?;
        if !done.success() {
            return Err(format!("ffmpeg could not make {name}").into());
        }
    }
    Ok(file)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}
