//! What there is to know about the code of scenes, at the top of the preview.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Progress};

use super::icons;
use crate::models::{ENGINE, State, engine};
use crate::studio::Studio;

pub fn status(s: &Studio, width: f32, k: &Kit) -> Option<El> {
    let scenes = &s.scenes;
    if s.on_cover() {
        return None;
    }
    if scenes.needs_engine {
        return Some(get_engine(s, width, k));
    }
    if scenes.working {
        return Some(card(k).child(title("Compiling scenes…", k)));
    }
    let mistake = scenes.error.as_deref()?;
    let words = "The scene code has an error. The preview shows the last version that worked.";
    let fix = button("Ask agent to fix")
        .icon(&icons::SPARKLE)
        .disabled(s.chat.is_working())
        .on_press(|s: &mut Studio| s.ask_to_fix_scenes())
        .build(k)
        .key("fix-scenes");
    // Where it is and what it is. The agent gets the rest.
    let short: Vec<_> = mistake.lines().filter(|l| !l.trim().is_empty()).collect();
    let short = short[..short.len().min(2)].join("\n");
    Some(
        wide(width, k)
            .child(line(words, Some(fix), k))
            .child(wrong(short, k).key("scene-error").selectable(true)),
    )
}

/// How the setup of the engine goes, or a button that starts it again.
pub fn get_engine(s: &Studio, width: f32, k: &Kit) -> El {
    let card = wide(width, k);
    let Some(package) = engine::package() else {
        let hint = match cfg!(debug_assertions) {
            true => "Run cargo xtask engine, then open the project again.",
            false => "This version of the app does not have it.",
        };
        let words = format!("Rust scenes need the scene engine. {hint}");
        return card.child(line(&words, None, k));
    };
    if let State::Busy(step) = &s.downloads.states[ENGINE] {
        let stop = button("Cancel")
            .on_press(|s: &mut Studio| s.downloads.cancel(ENGINE))
            .build(k)
            .key("stop-engine");
        let percent = percent(step);
        let words = format!("Setting up the scene engine. {step}");
        return card
            .child(line(&words, Some(stop), k))
            .children(percent.map(|n| Progress::new(Some(n / 100.)).build(k).w_full()));
    }
    let get = button("Download")
        .on_press(|s: &mut Studio| s.download_model(ENGINE))
        .build(k)
        .key("get-engine");
    let size = (package.bytes as f64 / 1e6).ceil();
    let words = format!("Rust scenes need the scene engine, a {size} MB download.");
    let failure = match &s.downloads.states[ENGINE] {
        State::Failed(why) if why != "Cancelled" => Some(wrong(why.clone(), k)),
        _ => None,
    };
    card.child(line(&words, Some(get), k)).children(failure)
}

/// How much of a download is here.
pub fn percent(step: &str) -> Option<f32> {
    let percent = step.strip_prefix("Downloading ")?.trim_end_matches('%');
    percent.parse().ok()
}

fn card(k: &Kit) -> El {
    col()
        .key("scene-status")
        .absolute(6., 6.)
        .radius(9.)
        .px(10.)
        .py(6.)
        .gap(4.)
        .fill(k.c.bg_base)
        .border(1., k.c.border_base)
        .on_background_press(|_: &mut Studio| {})
}

fn wide(width: f32, k: &Kit) -> El {
    card(k).w((width - 12.).min(460.))
}

fn title(words: &str, k: &Kit) -> El {
    text(words.to_owned())
        .grow(1.)
        .min_w(0.)
        .wrap()
        .font(k.ty.small)
        .color(k.c.text_base)
}

fn line(words: &str, action: Option<El>, k: &Kit) -> El {
    let line = row().w_full().gap(8.).center_y();
    line.child(title(words, k)).children(action)
}

fn wrong(words: String, k: &Kit) -> El {
    text(words).wrap().font(k.ty.small).color(k.c.danger.fg)
}

fn button(label: &'static str) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Small)
}
