//! Draws an [`emotion_project::Project`] with fframes: live for the preview, to a file for export.
//! Both go through [`Composition`] and the same Skia backend, so they show the same picture.

mod composition;
mod export;
mod font;
pub use font::{InstalledFont, ProjectFont, installed_fonts};
mod light;
#[cfg(test)]
mod media_tests;
mod pictures;
mod poster;
mod preview;
mod probe;
mod rewrap;
mod scene;
mod sfnt;
mod sound;
mod sources;
mod text;

pub use backend::EXPORT_FORMAT;
pub use composition::Composition;
pub use export::{Export, Progress, Quality, export, export_range};
pub use light::make_light;
pub use pictures::{Picture, clip_pictures, look, timeline_pictures};
pub use poster::{boxes, close_up, cover, poster, still};
pub use preview::{ClipBox, FrameRender, Frames, PreviewEngine, PreviewFrame, PreviewStats, Shown};
pub use probe::{Probe, is_picture, probe};
pub use rewrap::{needs_rewrap, rewrap};

pub type Error = fframes::FFramesRendererError;

pub use scene::{Scene, SceneSet, install_scenes};
pub use sound::{OpenSpeaker, PEAKS, Speaker, peak, peaks};
pub use sources::{RATE, check_fonts, missing_letters};

#[cfg(all(target_os = "macos", not(feature = "software-renderer")))]
mod backend {
    pub use fframes_skia_renderer::metal::SkiaMetalCtx as Context;

    pub const ENCODER: &str = "h264_videotoolbox";
    pub const EXPORT_FORMAT: &str = "MP4 · H.264";

    pub fn context(width: usize, height: usize) -> Result<Context, super::Error> {
        Context::new(width, height)
    }
}

#[cfg(any(not(target_os = "macos"), feature = "software-renderer"))]
mod backend {
    pub use fframes_skia_renderer::SkiaCpuCtx as Context;

    // FFmpeg's native MPEG-4 encoder works without x264 or a hardware encoder.
    pub const ENCODER: &str = "mpeg4";
    pub const EXPORT_FORMAT: &str = "MP4 · MPEG-4 Part 2";

    pub fn context(width: usize, height: usize) -> Result<Context, super::Error> {
        Ok(Context::new(width, height))
    }
}

/// For previews Skia creates a surface at the requested size on the first draw.
fn preview_context() -> Result<backend::Context, Error> {
    backend::context(16, 16)
}

/// Has every Vietnamese letter, which many fonts do not.
pub(crate) const FONT: &str = "Inter";
