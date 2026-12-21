use rune::{ChromeInsets, El, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, WindowTitlebar};

use crate::layout::HEADER;
use crate::pages::Page;
use crate::studio::Studio;

/// Replaces the window's title bar, so it also moves the window.
pub fn view(s: &Studio, insets: ChromeInsets, k: &Kit) -> El {
    let editing = s.pages.now == Page::Editor;
    let mut bar = WindowTitlebar::from_insets(insets)
        .key("header")
        .height(HEADER)
        .title(match editing {
            true => s.history.project().title.clone(),
            false => s.pages.now.name().into(),
        });
    if s.pages.now == Page::Settings {
        bar = bar.leading(
            Button::new(format!(
                "‹   Back to {}",
                if s.settings.focus.as_deref() == Some("composer") {
                    if s.chat.local.review.is_some() {
                        "review"
                    } else {
                        "chat"
                    }
                } else {
                    s.settings.from.name()
                }
            ))
            .variant(ButtonVariant::Ghost)
            .disabled(s.settings.disk.cleaning)
            .on_press(Studio::leave_settings)
            .build(k)
            .key("settings-back"),
        );
    } else if let Some(problem) = &s.projects.problem {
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
        None => match s.exporter.end {
            Some(crate::export::End::Done { .. }) => "Export complete",
            Some(crate::export::End::Failed(_)) => "Export failed",
            Some(crate::export::End::Conflict(_)) => "File exists",
            _ => "Export video",
        }
        .into(),
    };
    if !editing && s.exporter.status().is_none() && s.exporter.end.is_none() {
        return bar.build(k);
    }
    bar.trailing(
        Button::new(export)
            .variant(ButtonVariant::Contrast)
            .control_size(ControlSize::Large)
            .expanded(s.exporter.open)
            .on_press(Studio::open_export)
            .build(k)
            .key("export"),
    )
    .build(k)
}
