//! Emotion Studio prototype: five zones around an fframes preview, in one Rune window.

// Start from Explorer without opening an extra console. Agent commands use pipes.
#![cfg_attr(
    all(windows, not(debug_assertions), not(test)),
    windows_subsystem = "windows"
)]

mod abilities;
mod account;
mod actions;
mod agent_tools;
mod ai;
mod annotation;
mod bench;
mod brand;
mod brand_chat;
mod brand_edit;
mod brand_sources;
mod browser;
mod calendar;
mod canvas;
mod canvas_actions;
mod catalog;
mod chat;
mod chat_actions;
mod chat_jobs;
mod chat_local;
mod chat_picker;
mod cover;
mod cover_actions;
mod desk;
mod dna;
mod dna_chat;
mod dna_editor;
mod documents;
mod emotion;
mod export;
mod file_access;
mod finder;
mod fonts;
mod importer;
mod layout;
mod local_tools;
mod media;
mod media_actions;
mod models;
mod page_actions;
mod pages;
mod pictures;
mod post;
mod post_actions;
mod projects;
#[cfg(target_os = "macos")]
mod renamed;
mod replies;
mod request;
mod review;
mod review_actions;
mod saver;
mod scenes;
mod services;
mod settings;
mod shelf;
mod speaker;
mod studio;
mod templates;
mod theme;
mod timeline;
mod timeline_refs;
mod tools;
mod ui;
mod updates;
mod viewer;
mod watch;
mod workflow;

use std::process::ExitCode;

use rune::{App, AppSpec, Titlebar};

use studio::Studio;
use tracing_subscriber::EnvFilter;

/// VideoToolbox has a machine-wide session limit. Keep unrelated app tests
/// parallel, but give each real MP4 fixture exclusive use of our encoder.
#[cfg(test)]
fn test_encoder() -> std::sync::MutexGuard<'static, ()> {
    static ENCODER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ENCODER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn main() -> ExitCode {
    if let Some(done) = tools::run() {
        return done;
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--version")
    {
        println!("emotion-studio {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    // `RUST_LOG` overrides the default level, e.g. `RUST_LOG=emotion_studio=debug`.
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .init();

    // Unbundled macOS builds have no Info.plist to supply the Dock icon.
    #[cfg(target_os = "macos")]
    if let Err(error) =
        rune::set_app_icon(include_bytes!("../assets/brand/EmotionStudio.icns").as_slice())
    {
        tracing::warn!(%error, "Could not set the Dock icon");
    }

    App::new(AppSpec::<Studio> {
        min_size: Some(layout::WINDOW_MIN),
        setup: Some(Studio::setup),
        poll: Some(Studio::poll),
        on_key: Some(Studio::on_key),
        scenes: &[("middle", |s| s.seek(75))],
        ..AppSpec::new("Emotion Studio", layout::WINDOW, Studio::new, ui::view)
    })
    .app_id(studio::APP_ID)
    .titlebar(Titlebar::new(layout::HEADER))
    .on_quit_request(Studio::confirm_quit)
    .on_close(Studio::close)
    .on_open_url(Studio::open_link)
    .run();
    ExitCode::SUCCESS
}
