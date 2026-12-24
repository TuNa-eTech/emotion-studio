//! Draws an [`emotion_project::Project`] with fframes: live for the preview, to a file for export.
//! Both go through [`Composition`] and the Skia Metal backend, so they show the same picture.

#[cfg(not(target_os = "macos"))]
compile_error!("emotion-render only has a Metal backend so far; see crates/render/Cargo.toml");

mod composition;
mod export;
mod font;
pub use font::ProjectFont;
mod light;
#[cfg(test)]
mod media_tests;
mod pictures;
mod poster;
mod preview;
mod probe;
mod sound;
mod sources;

pub use composition::Composition;
pub use export::{Export, Progress, Quality, export, export_range};
pub use light::make_light;
pub use pictures::{Picture, clip_pictures, look, timeline_pictures};
pub use poster::{close_up, cover, poster, still};
pub use preview::{ClipBox, FrameRender, Frames, PreviewEngine, PreviewFrame, PreviewStats, Shown};
pub use probe::{Probe, is_picture, probe};

use fframes_skia_renderer::metal::SkiaMetalCtx;

pub type Error = fframes::FFramesRendererError;

pub use sound::{OpenSpeaker, PEAKS, Speaker, peaks};
pub use sources::{RATE, check_fonts};

/// A GPU context for drawing at any size. Its own size only matters when it is the output's, and
/// then saves a surface.
pub(crate) fn gpu() -> Result<SkiaMetalCtx, Error> {
    SkiaMetalCtx::new(16, 16)
}

/// Has every Vietnamese letter, which many fonts do not.
pub(crate) const FONT: &str = "Inter";
