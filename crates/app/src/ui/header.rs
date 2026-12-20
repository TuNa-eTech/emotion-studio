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
    bar.trailing(
        Button::new("Xuất video")
            .variant(ButtonVariant::Contrast)
            .control_size(ControlSize::Large)
            .disabled(true)
            .help("Chưa xuất được từ app. Dùng `cargo measure` để xuất dự án mẫu.")
            .build(k)
            .key("export"),
    )
    .build(k)
}
