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
pub use export::export;
pub use pictures::{Picture, clip_pictures, look};
pub use poster::poster;
pub use preview::{FrameRender, PreviewEngine, PreviewFrame, PreviewStats, Transport};

use std::sync::Arc;

use fframes::{DynamicMediaProvider, RawFontData};

/// Size of the composition. fframes needs it at compile time.
pub const WIDTH: usize = 1920;
pub const HEIGHT: usize = 1080;

pub type Error = fframes::FFramesRendererError;

pub(crate) const FONT: &str = "DM Sans";

/// Fonts and files the composition can use.
pub(crate) fn media() -> DynamicMediaProvider<'static> {
    let font: &'static [u8] = include_bytes!("../assets/DMSans-Medium.ttf");
    DynamicMediaProvider::default().with_font(RawFontData {
        file_name: "DMSans-Medium.ttf".into(),
        data: Arc::new(font),
    })
}
