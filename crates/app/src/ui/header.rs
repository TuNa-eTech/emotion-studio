use rune::{ChromeInsets, El, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, WindowTitlebar};

use crate::layout::HEADER;
use crate::studio::Studio;

/// Replaces the window's title bar, so it also moves the window.
pub fn view(s: &Studio, insets: ChromeInsets, k: &Kit) -> El {
    let mut bar = WindowTitlebar::from_insets(insets)
        .key("header")
        .height(HEADER)
        .title(s.history.project().title.clone());
    if let Some(problem) = &s.projects.problem {
        bar = bar.leading(
            text(problem.clone())
                .key("problem")
                .role("alert")
                .w(360.0)
                .truncate()
                .help(problem.clone())
                .font(k.ty.small)
                .color(k.c.danger.fg),
        );
    }
    // The progress stays in view with the panel closed.
    let export = match s.exporter.status() {
        Some(status) => format!("Exporting {:.0}%", status.share() * 100.0),
        None => "Export video".into(),
    };
    bar.trailing(
        Button::new(export)
            .variant(ButtonVariant::Contrast)
            .control_size(ControlSize::Large)
            .expanded(s.exporter.open.is_some())
            .on_press(Studio::toggle_export)
            .build(k)
            .key("export"),
    )
    .build(k)
}
