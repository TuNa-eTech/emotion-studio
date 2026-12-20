//! Draws an [`emotion_project::Project`] with fframes: live for the preview, to a file for export.
//! Both go through [`Composition`] and the Skia Metal backend, so they show the same picture.

#[cfg(not(target_os = "macos"))]
compile_error!("emotion-render only has a Metal backend so far; see crates/render/Cargo.toml");

mod composition;
mod export;
mod pictures;
mod poster;
mod preview;

pub use composition::Composition;
pub use export::{Export, Progress, Quality, export};
pub use pictures::{Picture, clip_pictures, look};
pub use poster::poster;
pub use preview::{
    ClipBox, FrameRender, Frames, PreviewEngine, PreviewFrame, PreviewStats, Shown, Transport,
};

use std::sync::Arc;

use fframes::{DynamicMediaProvider, RawFontData};
use fframes_skia_renderer::metal::SkiaMetalCtx;

pub type Error = fframes::FFramesRendererError;

/// A GPU context for drawing at any size. Its own size only matters when it is the output's, and
/// then saves a surface.
pub(crate) fn gpu() -> Result<SkiaMetalCtx, Error> {
    SkiaMetalCtx::new(16, 16)
}

/// Has every Vietnamese letter, which many fonts do not.
pub(crate) const FONT: &str = "Inter";

/// Fonts and files the composition can use.
pub(crate) fn media() -> DynamicMediaProvider<'static> {
    let font: &'static [u8] = include_bytes!("../assets/Inter-Medium.ttf");
    DynamicMediaProvider::default().with_font(RawFontData {
        file_name: "Inter-Medium.ttf".into(),
        data: Arc::new(font),
    })
}
