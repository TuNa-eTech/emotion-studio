use std::path::Path;
use std::sync::Arc;

use emotion_project::Project;
use fframes::{EncoderOptions, FFramesLoggerVariant, RenderOptions, YuvMatrix};
use fframes_skia_renderer::metal::SkiaMetalCtx;
use fframes_skia_renderer::{SkiaFFramesRenderer, SkiaPipelineConfig};

use crate::{Composition, Error, HEIGHT, WIDTH, media};

/// Renders the whole project to a video file. Blocks until it is done.
pub fn export(project: Arc<Project>, output: &Path) -> Result<(), Error> {
    let media = media();
    let fps = project.fps as usize;
    let video = Composition::<WIDTH, HEIGHT>::new(project);
    let gpu = SkiaMetalCtx::new(WIDTH, HEIGHT)?;
    let backend = SkiaFFramesRenderer::new_metal(&gpu, SkiaPipelineConfig::default())?;
    fframes::render(
        output,
        &video,
        backend,
        &RenderOptions {
            media: Some(&media),
            override_fps: Some(fps),
            logger: FFramesLoggerVariant::Compact,
            video_encoder_options: EncoderOptions {
                preferred_encoder: Some("h264_videotoolbox"),
                color_matrix: YuvMatrix::Bt709,
                bitrate: Some(24_000_000),
                ..Default::default()
            },
            ..Default::default()
        },
    )
}
