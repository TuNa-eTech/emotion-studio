use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use emotion_project::{Files, Project};
use fframes::{
    AbortSignal, DynamicMediaProvider, EncoderOptions, FFramesLogger, FFramesLoggerVariant,
    RenderOptions, Video, YuvMatrix,
};
use fframes_skia_renderer::{SkiaFFramesRenderer, SkiaPipelineConfig};

use crate::Error;
use crate::composition::with_composition;
use crate::sources::{RATE, Sources};

const AUDIO_BITRATE: i64 = 256_000;

/// How to write a video file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Export {
    /// Size of the video against the composition.
    pub scale: f64,
    pub quality: Quality,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Small,
    Good,
    Best,
}

impl Export {
    /// Use the encoder's even-pixel rounding, including 854 × 480.
    pub fn dimensions(&self, project: &Project) -> [usize; 2] {
        let [w, h] = project.size.pixels();
        let size = fframes::VideoSize::new_scaled(w as usize, h as usize, self.scale);
        [size.width, size.height]
    }

    pub fn target_bytes(&self, project: &Project, frames: u32, audio: bool) -> u64 {
        let bits = self.bitrate(project) + if audio { AUDIO_BITRATE } else { 0 };
        (bits as f64 * f64::from(frames) / (8. * f64::from(project.fps.max(1)))) as u64
    }

    /// Bits per second: the same for every pixel, so a larger video gets more.
    pub fn bitrate(&self, project: &Project) -> i64 {
        let per_pixel = match self.quality {
            Quality::Small => 0.08,
            Quality::Good => 0.19,
            Quality::Best => 0.386,
        };
        let [width, height] = self.dimensions(project).map(|s| s as f64);
        (width * height * f64::from(project.fps) * per_pixel) as i64
    }
}

/// How far an export is. Share it with the thread that shows it.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicUsize,
    stop: AbortSignal,
}

impl Progress {
    /// Frames drawn so far.
    pub fn frames(&self) -> usize {
        self.done.load(Ordering::Relaxed)
    }

    pub fn cancelled(&self) -> bool {
        self.stop.is_aborted()
    }

    /// Makes [`export`] end with [`Error::Aborted`].
    pub fn cancel(&self) {
        self.stop.abort();
    }
}

struct Counter(Arc<Progress>);

impl FFramesLogger for Counter {
    fn log_frame(&self, _: usize, _: usize) {
        self.0.done.fetch_add(1, Ordering::Relaxed);
    }

    fn success(&self, _: &Path, _: Option<&PathBuf>) {}

    fn warn(&self, _: &str) {}
}

/// Renders the whole project to a video file. Blocks until it is done.
///
/// `output` only appears, or is replaced, once the video is complete: an export that fails or is
/// cancelled leaves what was there.
pub fn export(
    project: &Arc<Project>,
    files: &Arc<Files>,
    how: Export,
    output: &Path,
    progress: &Arc<Progress>,
) -> Result<(), Error> {
    export_range(project, files, how, 0..project.duration, output, progress)
}

/// Preserve original clip timing, offsets and fades. fframes selects both the
/// rendered frames and the corresponding interval of the original audio mix.
pub fn export_range(
    project: &Arc<Project>,
    files: &Arc<Files>,
    how: Export,
    frames: Range<u32>,
    output: &Path,
    progress: &Arc<Progress>,
) -> Result<(), Error> {
    if frames.is_empty() || frames.end > project.duration {
        return Err(Error::Custom("Invalid export range".into()));
    }
    let mut cut = (**project).clone();
    cut.clips
        .retain(|c| c.start < frames.end && c.end() > frames.start);
    let heard: std::collections::HashSet<_> = cut.heard().map(|(c, _, _)| c.id.clone()).collect();
    cut.clips.retain(|c| {
        heard.contains(&c.id)
            || (c.content.is_drawn() && project.tracks.iter().any(|t| t.id == c.track && !t.hidden))
    });
    let used: std::collections::HashSet<_> = cut
        .clips
        .iter()
        .flat_map(|c| c.content.used_assets())
        .collect();
    cut.assets.retain(|a| used.contains(a.id.as_str()));
    for asset in &cut.assets {
        if !files.asset(asset).is_file() {
            return Err(Error::MissingRequiredMedia(asset.name.clone()));
        }
    }
    let project = Arc::new(cut);
    let mut sources = Sources::new(files);
    sources.load_pictures(&project)?;
    sources.load_sounds(&project);
    let scenes = sources.load_scenes(&project, how.scale)?;
    let media = sources.provider(&project);
    let format = Output {
        fps: project.fps,
        size: project.size.pixels().map(|s| s as usize),
        scale: how.scale,
        bitrate: how.bitrate(&project),
        range: Some(frames.start as usize..frames.end as usize),
        keyframes: 24,
        part: None,
    };
    with_composition!(
        project.clone(), &media, scenes.clone(), how.scale,
        video => write(&video, &media, format, output, progress)
    )
}

/// The technical side of a video file.
pub(crate) struct Output {
    pub fps: u32,
    /// Of the composition.
    pub size: [usize; 2],
    pub scale: f64,
    pub bitrate: i64,
    /// Frames from one keyframe to the next.
    pub keyframes: i32,
    /// The fewest frames encoded in one go.
    pub part: Option<usize>,
    pub range: Option<Range<usize>>,
}

/// Writes any video to a file that appears when it is complete.
pub(crate) fn write<V: Video + Sync + Send>(
    video: &V,
    media: &DynamicMediaProvider<'_>,
    format: Output,
    output: &Path,
    progress: &Arc<Progress>,
) -> Result<(), Error> {
    // With five or more at once, as `cargo test` would have, macOS stops answering. The app has two
    // at most: an export and a light copy.
    #[cfg(test)]
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    #[cfg(test)]
    let _one = ONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let drafts = Drafts::new(output)?;
    let fframes::VideoSize { width, height } =
        fframes::VideoSize::new_scaled(format.size[0], format.size[1], format.scale);
    let context = crate::backend::context(width, height)?;
    let backend = SkiaFFramesRenderer::new(SkiaPipelineConfig::default(), &context);
    let options = RenderOptions {
        media: Some(media),
        override_fps: Some(format.fps as usize),
        scale_resolution: format.scale,
        frame_range: format.range,
        logger: FFramesLoggerVariant::Custom(Arc::new(Counter(progress.clone()))),
        abort_signal: Some(&progress.stop),
        tmp_files_directory: Some(&drafts.parts),
        video_encoder_options: EncoderOptions {
            preferred_encoder: Some(crate::backend::ENCODER),
            color_matrix: YuvMatrix::Bt709,
            bitrate: Some(format.bitrate),
            gop_size: format.keyframes,
            segment_frames: format.part,
            ..Default::default()
        },
        audio_encoder_options: EncoderOptions {
            sample_rate: RATE as usize,
            bitrate: Some(AUDIO_BITRATE),
            ..Default::default()
        },
        ..Default::default()
    };
    fframes::render(&drafts.video, video, backend, &options)?;
    // fframes does not look at the signal while it joins the parts.
    if progress.stop.is_aborted() {
        return Err(Error::Aborted);
    }
    std::fs::rename(&drafts.video, output)?;
    Ok(())
}

/// Where an export is written until it is complete. Dropping it removes what is left.
struct Drafts {
    /// Next to the output, so that moving it there is one step.
    video: PathBuf,
    /// The parts fframes encodes at the same time.
    parts: PathBuf,
}

impl Drafts {
    fn new(output: &Path) -> Result<Self, Error> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = output.file_name().ok_or(Error::InvalidOutput)?;
        let own = format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let video = output.with_file_name(format!(".{own}-{}", name.to_string_lossy()));
        let parts = std::env::temp_dir().join(format!("emotion-export-{own}"));
        std::fs::create_dir_all(&parts)?;
        Ok(Self { video, parts })
    }
}

impl Drop for Drafts {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.video);
        let _ = std::fs::remove_dir_all(&self.parts);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const SMALL: Export = Export {
        scale: 0.25,
        quality: Quality::Small,
    };

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("emotion-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn files(dir: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(dir).unwrap();
        entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[test]
    fn an_export_counts_its_frames_and_leaves_one_file() {
        let dir = folder("export");
        let project = Arc::new(Project::demo());
        let progress = Arc::new(Progress::default());
        export(
            &project,
            &Arc::default(),
            SMALL,
            &dir.join("a.mp4"),
            &progress,
        )
        .unwrap();
        assert_eq!(progress.frames(), project.duration as usize);
        assert_eq!(files(&dir), ["a.mp4"]);
        assert!(std::fs::metadata(dir.join("a.mp4")).unwrap().len() > 10_000);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_cancelled_export_keeps_the_file_that_was_there() {
        let dir = folder("cancel");
        let output = dir.join("a.mp4");
        std::fs::write(&output, "older").unwrap();
        let project = Arc::new(Project {
            duration: 20_000,
            ..Project::demo()
        });
        let progress = Arc::new(Progress::default());
        let worker = std::thread::spawn({
            let (output, progress) = (output.clone(), progress.clone());
            move || export(&project, &Arc::default(), SMALL, &output, &progress)
        });
        while progress.frames() < 50 && !worker.is_finished() {
            std::thread::sleep(Duration::from_millis(1));
        }
        progress.cancel();
        assert!(matches!(worker.join().unwrap(), Err(Error::Aborted)));
        assert!(progress.frames() < 20_000);
        assert_eq!(files(&dir), ["a.mp4"]);
        assert_eq!(std::fs::read(&output).unwrap(), b"older");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
