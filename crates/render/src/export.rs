use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use emotion_project::Project;
use fframes::{
    AbortSignal, EncoderOptions, FFramesLogger, FFramesLoggerVariant, RenderOptions, YuvMatrix,
};
use fframes_skia_renderer::metal::SkiaMetalCtx;
use fframes_skia_renderer::{SkiaFFramesRenderer, SkiaPipelineConfig};

use crate::composition::with_composition;
use crate::{Error, media};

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
    /// Bits per second: the same for every pixel, so a larger video gets more.
    fn bitrate(&self, project: &Project) -> i64 {
        let per_pixel = match self.quality {
            Quality::Small => 0.08,
            Quality::Good => 0.19,
            Quality::Best => 0.386,
        };
        let [width, height] = project.size.pixels().map(|s| f64::from(s) * self.scale);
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
    how: Export,
    output: &Path,
    progress: &Arc<Progress>,
) -> Result<(), Error> {
    let drafts = Drafts::new(output)?;
    let media = media();
    let [width, height] = project
        .size
        .pixels()
        .map(|s| (f64::from(s) * how.scale).round() as usize);
    let gpu = SkiaMetalCtx::new(width, height)?;
    let backend = SkiaFFramesRenderer::new_metal(&gpu, SkiaPipelineConfig::default())?;
    let options = RenderOptions {
        media: Some(&media),
        override_fps: Some(project.fps as usize),
        scale_resolution: how.scale,
        logger: FFramesLoggerVariant::Custom(Arc::new(Counter(progress.clone()))),
        abort_signal: Some(&progress.stop),
        tmp_files_directory: Some(&drafts.parts),
        video_encoder_options: EncoderOptions {
            preferred_encoder: Some("h264_videotoolbox"),
            color_matrix: YuvMatrix::Bt709,
            bitrate: Some(how.bitrate(project)),
            ..Default::default()
        },
        ..Default::default()
    };
    with_composition!(
        project.clone(),
        video => fframes::render(&drafts.video, &video, backend, &options)
    )?;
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
        export(&project, SMALL, &dir.join("a.mp4"), &progress).unwrap();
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
            move || export(&project, SMALL, &output, &progress)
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
