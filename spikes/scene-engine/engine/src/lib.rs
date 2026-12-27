//! Everything a project needs except its scenes: the timeline, Skia, FFmpeg and the host loop.
//!
//! `run` must not be generic. Generic Skia code would be compiled into the user's crate, which
//! then needs Skia's native symbols to link.

use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fframes::{
    AudioMap, Color, DynamicMediaProvider, EncoderOptions, FFramesContext, FFramesRendererError,
    Frame, Previewer, RawFontData, RenderOptions, Svgr, Video, YuvMatrix, svgr,
};
use fframes_skia_renderer::{SkiaFFramesRenderer, SkiaFrameRenderer, SkiaPipelineConfig};
use serde::Deserialize;

#[cfg(target_os = "macos")]
mod backend {
    pub use fframes_skia_renderer::metal::SkiaMetalCtx as Context;
    pub const ENCODER: &str = "h264_videotoolbox";
    pub fn context(width: usize, height: usize) -> Result<Context, super::FFramesRendererError> {
        Context::new(width, height)
    }
    pub fn device(context: &Context) -> String {
        format!("Metal, {}", context.device().name())
    }
}

#[cfg(not(target_os = "macos"))]
mod backend {
    pub use fframes_skia_renderer::SkiaCpuCtx as Context;
    pub const ENCODER: &str = "mpeg4";
    pub fn context(width: usize, height: usize) -> Result<Context, super::FFramesRendererError> {
        Ok(Context::new(width, height))
    }
    pub fn device(_: &Context) -> String {
        "Skia on the CPU".into()
    }
}

const WIDTH: usize = 1920;
const HEIGHT: usize = 1080;

pub type Props = BTreeMap<String, String>;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The Rust scenes of a project. `frame.index` counts from the start of the clip.
pub trait Scenes: Sync {
    fn draw<'a>(
        &'a self,
        name: &str,
        props: &'a Props,
        frame: &Frame,
        ctx: &FFramesContext<'a, '_>,
    ) -> Option<Svgr<'a>>;
}

/// The part of `project.json` this spike needs. The first clip is at the back.
#[derive(Debug, Deserialize)]
struct Timeline {
    fps: u32,
    duration: u32,
    clips: Vec<Clip>,
}

#[derive(Debug, Deserialize)]
struct Clip {
    start: u32,
    duration: u32,
    content: Content,
}

#[derive(Debug, Deserialize)]
enum Content {
    Scene {
        name: String,
        #[serde(default)]
        props: Props,
    },
    Text {
        x: f32,
        y: f32,
        size: f32,
        fill: String,
        text: String,
    },
}

struct Film {
    timeline: Timeline,
    scenes: &'static dyn Scenes,
}

impl std::fmt::Debug for Film {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.timeline.fmt(f)
    }
}

impl Video for Film {
    const FPS: usize = 30;
    const WIDTH: usize = WIDTH;
    const HEIGHT: usize = HEIGHT;
    const BACKGROUND_COLOR: Color = Color::BLACK;

    fn duration(&self) -> fframes::Duration<'_> {
        fframes::Duration::Frames(self.timeline.duration as usize)
    }

    fn audio(&self) -> AudioMap<'_> {
        AudioMap::none()
    }

    fn render_frame<'a>(&'a self, frame: Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        let now = frame.index as u32;
        let clips: Svgr<'a> = self
            .timeline
            .clips
            .iter()
            .filter(|clip| (clip.start..clip.start + clip.duration).contains(&now))
            .map(|clip| self.draw(clip, &frame, ctx))
            .collect();
        svgr!(
            <svg xmlns="http://www.w3.org/2000/svg" viewBox={format!("0 0 {WIDTH} {HEIGHT}")} width={WIDTH} height={HEIGHT}>
                <rect width={WIDTH} height={HEIGHT} fill="#0b1020" />
                {clips}
            </svg>
        )
    }
}

impl Film {
    fn draw<'a>(&'a self, clip: &'a Clip, frame: &Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        let mut local = frame.clone();
        local.index -= clip.start as usize;
        match &clip.content {
            Content::Scene { name, props } => {
                let scene = self.scenes.draw(name, props, &local, ctx);
                scene.unwrap_or_else(|| svgr!(<g></g>))
            }
            Content::Text {
                x,
                y,
                size,
                fill,
                text,
            } => {
                let opacity = ((local.index + 1) as f32 / 12.0).min(1.0);
                svgr!(
                    <text x={*x} y={*y} font-family="Inter" font-size={*size} font-weight="500"
                          fill={fill.as_str()} opacity={opacity} text-anchor="middle">
                        {text.as_str()}
                    </text>
                )
            }
        }
    }
}

fn media() -> DynamicMediaProvider<'static> {
    let font: &'static [u8] = include_bytes!("../../../../crates/render/assets/Inter-Medium.ttf");
    DynamicMediaProvider::default().with_font(RawFontData {
        file_name: "Inter-Medium.ttf".into(),
        data: std::sync::Arc::new(font),
    })
}

/// What `main` of a project calls. The runner is the only caller of the commands.
#[inline(never)]
pub fn run(scenes: &'static dyn Scenes) -> std::process::ExitCode {
    match command(scenes) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn command(scenes: &'static dyn Scenes) -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str).ok_or("missing argument");
    if arg(0)? == "probe" {
        probe(Path::new(arg(1)?), Path::new(arg(2)?), arg(3)?);
        return Ok(());
    }
    let timeline: Timeline = serde_json::from_slice(&std::fs::read(arg(1)?)?)?;
    let film = Film { timeline, scenes };
    match arg(0)? {
        "look" => look(&film),
        "bench" => bench(&film, Path::new(arg(2)?), arg(3)?.parse()?),
        "serve" => serve(&film, Path::new(arg(2)?)),
        "export" => export(&film, Path::new(arg(2)?)),
        other => Err(format!("unknown command {other}").into()),
    }
}

/// Tries what a hostile scene would try, and says what worked.
fn probe(secret: &Path, outside: &Path, address: &str) {
    let word = |worked: bool| if worked { "allowed" } else { "denied" };
    let mut text = String::new();
    let read = std::fs::File::open(secret).and_then(|mut f| f.read_to_string(&mut text));
    let write = std::fs::write(outside, "escaped");
    let connect = address.parse().map(|address| {
        std::net::TcpStream::connect_timeout(&address, Duration::from_secs(2)).is_ok()
    });
    let spawn = std::process::Command::new("/bin/echo").output();
    println!("read={}", word(read.is_ok()));
    println!("write={}", word(write.is_ok()));
    println!("network={}", word(connect.unwrap_or(false)));
    println!(
        "spawn={}",
        word(spawn.is_ok_and(|out| out.status.success()))
    );
}

/// Pixels in a file both processes map.
struct Shared(std::fs::File);

impl Shared {
    fn open(path: &Path) -> Result<Self> {
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        Ok(Self(options.open(path)?))
    }

    /// The app maps memory instead. A write through the page cache costs one copy as well.
    fn show(&mut self, pixels: &[u8]) -> Result<()> {
        use std::io::Seek;
        self.0.rewind()?;
        Ok(self.0.write_all(pixels)?)
    }
}

fn hash(pixels: &[u8]) -> u64 {
    pixels.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn bench(film: &Film, shared: &Path, scale: f64) -> Result<()> {
    let started = Instant::now();
    let media = media();
    let context = backend::context(16, 16)?;
    let mut renderer = SkiaFrameRenderer::new(&context);
    let options = RenderOptions {
        media: Some(&media),
        override_fps: Some(film.timeline.fps as usize),
        scale_resolution: scale,
        ..Default::default()
    };
    let mut previewer = Previewer::new(film, &options)?;
    let mut shared = Shared::open(shared)?;
    let first = previewer.render(0, &mut renderer)?;
    shared.show(&first.pixels)?;
    println!("size={}x{}", first.width, first.height);
    println!("first_ms={:.2}", ms(started.elapsed()));

    let mut costs = Vec::new();
    for frame in 0..film.timeline.duration as usize {
        let started = Instant::now();
        let picture = previewer.render(frame, &mut renderer)?;
        shared.show(&picture.pixels)?;
        costs.push(started.elapsed());
    }
    costs.sort();
    let at = |part: usize| ms(costs[(costs.len() * part / 100).min(costs.len() - 1)]);
    println!("p50_ms={:.2}", at(50));
    println!("p95_ms={:.2}", at(95));
    println!("max_ms={:.2}", at(100));
    Ok(())
}

/// Hashes of a few frames, to compare runs with each other.
fn look(film: &Film) -> Result<()> {
    let media = media();
    let context = backend::context(16, 16)?;
    let mut renderer = SkiaFrameRenderer::new(&context);
    let options = RenderOptions {
        media: Some(&media),
        override_fps: Some(film.timeline.fps as usize),
        ..Default::default()
    };
    let mut previewer = Previewer::new(film, &options)?;
    println!("device={}", backend::device(&context));
    let mut blank = false;
    for part in 1..=3 {
        let frame = film.timeline.duration as usize * part / 4;
        let pixels = previewer.render(frame, &mut renderer)?.pixels;
        blank |= pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[..] == pixels[..4]);
        println!("hash{part}={:016x}", hash(&pixels));
    }
    println!("blank={blank}");
    Ok(())
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

/// One line in, one line out. The pixels are in the shared file before the answer is sent.
fn serve(film: &Film, shared: &Path) -> Result<()> {
    let media = media();
    let context = backend::context(16, 16)?;
    let mut renderer = SkiaFrameRenderer::new(&context);
    let options = RenderOptions {
        media: Some(&media),
        override_fps: Some(film.timeline.fps as usize),
        scale_resolution: 0.25,
        ..Default::default()
    };
    let mut previewer = Previewer::new(film, &options)?;
    let mut shared = Shared::open(shared)?;
    let mut out = std::io::stdout().lock();
    writeln!(out, "ready")?;
    out.flush()?;
    for line in std::io::stdin().lock().lines() {
        let frame: usize = line?.parse()?;
        shared.show(&previewer.render(frame, &mut renderer)?.pixels)?;
        writeln!(out, "{frame}")?;
        out.flush()?;
    }
    Ok(())
}

fn export(film: &Film, output: &Path) -> Result<()> {
    let media = media();
    let context = backend::context(WIDTH, HEIGHT)?;
    let parts = PathBuf::from(format!("{}.parts", output.display()));
    std::fs::create_dir_all(&parts)?;
    let options = RenderOptions {
        media: Some(&media),
        override_fps: Some(film.timeline.fps as usize),
        tmp_files_directory: Some(&parts),
        video_encoder_options: EncoderOptions {
            preferred_encoder: Some(backend::ENCODER),
            color_matrix: YuvMatrix::Bt709,
            bitrate: Some(8_000_000),
            ..Default::default()
        },
        ..Default::default()
    };
    let renderer = SkiaFFramesRenderer::new(SkiaPipelineConfig::default(), &context);
    let started = Instant::now();
    let result = fframes::render(output, film, renderer, &options);
    let _ = std::fs::remove_dir_all(&parts);
    result?;
    println!("encoder={}", backend::ENCODER);
    println!("export_ms={:.0}", ms(started.elapsed()));
    println!("bytes={}", std::fs::metadata(output)?.len());
    Ok(())
}
