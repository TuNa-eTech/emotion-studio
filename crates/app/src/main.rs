//! Emotion Studio prototype: an fframes preview over a timeline, in one Rune window.

mod studio;
mod timeline;
mod view;

use rune::AppSpec;

use studio::Studio;
use tracing_subscriber::EnvFilter;

fn main() {
    // `RUST_LOG` overrides the default level, e.g. `RUST_LOG=emotion_studio=debug`.
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .init();

    rune::run(AppSpec::<Studio> {
        min_size: Some((720.0, 520.0)),
        setup: Some(Studio::setup),
        poll: Some(Studio::poll),
        on_key: Some(Studio::on_key),
        scenes: &[("middle", |s| s.seek(75))],
        ..AppSpec::new("Emotion Studio", (1280.0, 860.0), Studio::new, view::view)
    });
}
