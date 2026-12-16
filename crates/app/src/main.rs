//! Emotion Studio prototype: an fframes preview over a timeline, in one Rune window.

mod studio;
mod timeline;
mod view;

use rune::AppSpec;

use studio::Studio;

fn main() {
    rune::run(AppSpec::<Studio> {
        min_size: Some((720.0, 520.0)),
        setup: Some(Studio::setup),
        poll: Some(Studio::poll),
        on_key: Some(Studio::on_key),
        scenes: &[("middle", |s| s.seek(75))],
        ..AppSpec::new("Emotion Studio", (1280.0, 860.0), Studio::new, view::view)
    });
}
