use rune::{ChromeInsets, El, Tx, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, WindowTitlebar,
};

use super::{icons, scenes::percent};
use crate::layout::HEADER;
use crate::models::{ENGINE, State, engine};
use crate::pages::Page;
use crate::settings::Section;
use crate::studio::Studio;
use crate::updates::Phase;

/// Leaving Brand kits resets the open form. Never offer that detour for a notice.
fn may_leave(s: &Studio) -> bool {
    !matches!(s.pages.now, Page::BrandKits | Page::CreativeDna)
}

/// The app sets itself up when it is opened for the first time. Stays until scenes can be shown.
fn setup(s: &Studio, k: &Kit) -> Option<El> {
    if !may_leave(s) || engine::package().is_none() || emotion_scenes::Engine::find().is_some() {
        return None;
    }
    let button = |label: String, help: String| {
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .icon(&icons::IMPORT)
            .help(help)
    };
    let notice = match &s.downloads.states[ENGINE] {
        State::Busy(step) => {
            let label = match percent(step) {
                Some(n) => format!("Setting up {n:.0}%"),
                None => "Setting up…".into(),
            };
            button(
                label,
                "The scene engine is being installed. Go on editing.".into(),
            )
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                s.go(Page::Settings);
                s.visit_settings(Section::Models, Some("Scene engine"), tx);
            })
        }
        State::Failed(why) => button("Finish setup".into(), format!("{why}. Try again."))
            .on_press(|s: &mut Studio| s.download_model(ENGINE)),
        _ => return None,
    };
    Some(notice.build(k).key("setup-notice"))
}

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
    } else if let Some(notice) = setup(s, k) {
        bar = bar.leading(notice);
    } else if may_leave(s)
        && !s.updates.dismissed
        && matches!(
            s.updates.phase,
            Phase::Available { .. } | Phase::Ready { .. }
        )
    {
        let ready = matches!(s.updates.phase, Phase::Ready { .. });
        bar = bar
            .leading(
                Button::new(if ready {
                    "Update ready"
                } else {
                    "Update available"
                })
                .variant(ButtonVariant::Outline)
                .icon(&icons::IMPORT)
                .help("View software updates")
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.go(Page::Settings);
                    s.settings.focus = Some("update-notice".into());
                    s.visit_settings(Section::About, Some("Software updates"), tx);
                })
                .build(k)
                .key("update-notice"),
            )
            .leading(
                IconButton::new(&icons::CLOSE)
                    .side(26.)
                    .variant(IconButtonVariant::Ghost)
                    .help("Dismiss update notice")
                    .on_press(Studio::dismiss_update)
                    .build(k)
                    .key("update-dismiss"),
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
