//! Review a release from Settings without committing to an install.
use super::*;
use crate::updates::Phase;
use rune_kit::{ControlSize, Progress, Switch};

pub(super) fn panel(s: &Studio, k: &Kit) -> El {
    let dev = cfg!(debug_assertions) && !rune::is_headless();
    let automatic = setting(
        s,
        "Automatic downloads",
        label(
            if dev {
                "Development builds only check for updates when you ask."
            } else if !s.updates.automatic {
                "Check for updates and download them manually."
            } else {
                "Check daily and download updates in the background. You choose when to install."
            },
            k,
        ),
        Switch::new(!dev && s.updates.automatic)
            .label("Automatic downloads")
            .hide_label()
            .disabled(dev || matches!(s.updates.phase, Phase::Installing))
            .on_toggle(Studio::toggle_updates)
            .build(k)
            .key("update-automatic"),
        k,
    );
    group("Software updates", vec![status(s, k, dev), automatic], k)
}

fn status(s: &Studio, k: &Kit, dev: bool) -> El {
    let installed = env!("CARGO_PKG_VERSION");
    let phase = &s.updates.phase;
    let title = match phase {
        Phase::Idle => format!("Version {installed} installed"),
        Phase::Current => format!("Version {installed} is up to date"),
        Phase::Checking => "Checking for updates…".into(),
        Phase::Available { version, size } => {
            format!("Version {version} available ({:.1} MB)", *size as f64 / 1e6)
        }
        Phase::Downloading {
            version,
            received,
            size,
        } if received >= size => {
            format!("Verifying version {version}…")
        }
        Phase::Downloading {
            version,
            received,
            size,
        } => {
            let percent = received.saturating_mul(100) / size;
            format!("Downloading {version} ({percent}%)")
        }
        Phase::Ready { version } => format!("Version {version} is ready"),
        Phase::Installing => "Preparing to install…".into(),
        Phase::Failed(_) => "Update unsuccessful".into(),
    };
    let mut info = col().grow(1.).min_w(0.).gap(6.).child(
        text(title)
            .key("update-status")
            .role("status")
            .w_full()
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .wrap()
            .wrap_anywhere(),
    );
    let check = || {
        btn("update-check", "Check for updates", k, |s, _| {
            s.check_for_updates()
        })
    };
    let action = match phase {
        Phase::Checking | Phase::Installing => {
            if matches!(phase, Phase::Installing) {
                info = info.child(label("Leaving About cancels the update.", k));
            }
            info = info.child(Progress::new(None).color(k.c.icon_accent).build(k).w_full());
            None
        }
        Phase::Available { .. } => Some(
            Button::new("Download")
                .variant(ButtonVariant::Contrast)
                .control_size(ControlSize::Large)
                .on_press(Studio::download_update)
                .build(k)
                .key("update-download"),
        ),
        Phase::Downloading { received, size, .. } => {
            info = info.child(
                Progress::new(Some(*received as f32 / (*size).max(1) as f32))
                    .color(k.c.icon_accent)
                    .build(k)
                    .w_full()
                    .key("update-progress"),
            );
            Some(btn("update-cancel", "Cancel", k, |s, _| s.cancel_update()))
        }
        Phase::Ready { .. } if dev => {
            info = info.child(label(
                "Install this release separately from the development build.",
                k,
            ));
            None
        }
        Phase::Ready { .. } => {
            let (action, help) = if cfg!(target_os = "linux") {
                (
                    "Open installer",
                    "Save drafts before Studio closes. Confirm the update, then reopen Studio from Applications.",
                )
            } else {
                (
                    "Install and restart",
                    "Save any drafts before Emotion Studio restarts.",
                )
            };
            info = info.child(match &s.updates.notice {
                Some(message) => label(message, k).role("alert").key("update-notice-message"),
                None => label(help, k),
            });
            Some(
                Button::new(action)
                    .variant(ButtonVariant::Contrast)
                    .control_size(ControlSize::Large)
                    .on_press(Studio::install_update)
                    .build(k)
                    .key("update-install"),
            )
        }
        Phase::Failed(error) => {
            info = info.child(
                label(error, k)
                    .color(k.c.danger.fg)
                    .role("alert")
                    .key("update-error"),
            );
            Some(check())
        }
        Phase::Idle | Phase::Current => Some(check()),
    };
    let mut controls = row().center_y().gap(8.).children(action);
    if matches!(phase, Phase::Available { .. } | Phase::Ready { .. }) {
        controls = controls.child(
            Button::new(if dev && matches!(phase, Phase::Ready { .. }) {
                "Get release"
            } else {
                "Release notes"
            })
            .variant(ButtonVariant::Ghost)
            .on_press(Studio::update_notes)
            .build(k)
            .key("update-notes"),
        );
    }
    anchor(s, "Software updates", line(k), k)
        .child(info)
        .child(controls)
}
