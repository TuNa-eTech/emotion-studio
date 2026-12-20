//! The settings page.

use emotion_agent::{Agent, Missing};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl};

use super::chat::mono;
use super::page::{heading, muted, page, small, tile};
use crate::chat::Found;
use crate::pages::Page;
use crate::studio::Studio;
use crate::theme::Theme;

const KEYS: [(&str, &str); 23] = [
    ("Find a project or run a command", "⌘K"),
    ("New project", "⌘N"),
    ("Import projects from a folder", "⌘O"),
    ("Settings", "⌘,"),
    ("Open or collapse the sidebar", "⇧⌘S"),
    ("Undo, redo", "⌘Z, ⇧⌘Z"),
    ("Play or pause", "Space"),
    ("Play backward, pause, play forward", "J K L"),
    ("Back or forward one frame", "← →"),
    ("Back or forward ten frames", "⇧← ⇧→"),
    ("Start and end of the loop", "I O"),
    ("Split at playhead", "S"),
    ("Select tool, split tool", "V B"),
    ("Snapping", "N"),
    ("Zoom to selection", "Z"),
    ("Full screen", "F"),
    ("Select all", "⌘A"),
    ("Duplicate", "⌘D"),
    ("Delete", "⌫"),
    ("Drag without snapping", "Hold ⌥"),
    ("Keep a shape's proportions", "Hold ⇧"),
    ("Ask the agent about the selection", "A"),
    ("Mention a clip in the chat", "@"),
];

pub fn view(s: &Studio, width: f32, k: &Kit) -> El {
    let theme = Theme::ALL.iter().position(|t| *t == s.theme);
    let names = Theme::ALL.map(|theme| match theme {
        Theme::System => "System",
        Theme::Light => "Light",
        Theme::Dark => "Dark",
    });
    let theme = SegmentedControl::new(&names, theme)
        .key("theme")
        .label("Appearance")
        .width(Some(240.0))
        .on_pick(|s: &mut Studio, i, _| s.set_theme(Theme::ALL[i]))
        .build(k);
    let general = group(
        "General",
        vec![
            setting(
                "Appearance",
                muted_line("Colors of the window.", k),
                theme,
                k,
            ),
            setting(
                "Projects folder",
                small(s.projects.library().root().display().to_string(), k)
                    .key("library-folder")
                    .w_full()
                    .truncate(),
                Button::new("Show in Finder")
                    .variant(ButtonVariant::Outline)
                    .on_press(|s: &mut Studio, tx: &mut Tx| {
                        let root = s.projects.library().root().to_owned();
                        if let Err(error) = tx.reveal_path(&root) {
                            tracing::warn!(%error, "the projects folder cannot be shown");
                        }
                    })
                    .build(k)
                    .key("show-library"),
                k,
            ),
        ],
        k,
    );
    let agents = group("Agents", Agent::ALL.map(|a| agent(s, a, k)).into(), k);
    let keys = group(
        "Keyboard shortcuts",
        KEYS.iter()
            .map(|(what, keys)| {
                let keys = text(*keys).font(mono(k)).color(k.c.text_base);
                line(k)
                    .py(8.0)
                    .child(
                        text(*what)
                            .grow(1.0)
                            .font(k.ty.ui_compact)
                            .color(k.c.text_base),
                    )
                    .child(keys)
            })
            .collect(),
        k,
    );
    let about = group(
        "About",
        vec![setting(
            "Emotion Studio",
            muted_line("An early version, for macOS.", k),
            small(format!("Version {}", env!("CARGO_PKG_VERSION")), k),
            k,
        )],
        k,
    );
    page(
        Page::Settings,
        "Kept on this Mac.",
        Vec::new(),
        vec![general, agents, keys, about],
        width,
        k,
    )
}

fn agent(s: &Studio, agent: Agent, k: &Kit) -> El {
    let (state, command) = match s.chat.found(agent) {
        Some(Found::Looking) => ("Checking…".to_owned(), None),
        None => ("Not checked yet".to_owned(), None),
        Some(Found::Ready(_)) => ("Ready".to_owned(), None),
        Some(Found::Missing(Missing::NotInstalled)) => (
            "Not installed. Run in Terminal:".into(),
            Some(agent.install()),
        ),
        Some(Found::Missing(Missing::SignedOut)) => (
            "Not signed in. Run in Terminal:".into(),
            Some(agent.sign_in()),
        ),
        Some(Found::Missing(Missing::Broken(why))) => (format!("Not responding ({why})"), None),
    };
    let command = command.map(|command| {
        text(command)
            .selectable(true)
            .wrap()
            .wrap_anywhere()
            .font(mono(k))
            .color(k.c.text_base)
    });
    let state = col()
        .w_full()
        .gap(4.0)
        .child(small(state, k).w_full().wrap())
        .children(command);
    let check = Button::new("Check again")
        .variant(ButtonVariant::Outline)
        .disabled(s.chat.is_looking())
        .on_press(move |s: &mut Studio| s.chat.look_again(agent))
        .build(k)
        .key(format!("check-{}", agent.program()));
    setting(agent.name(), state, check, k)
}

fn muted_line(words: &'static str, k: &Kit) -> El {
    muted(words, k).font(k.ty.small)
}

fn group(title: &'static str, rows: Vec<El>, k: &Kit) -> El {
    let count = rows.len();
    let rows = rows.into_iter().enumerate().map(|(i, row)| {
        let line = (i + 1 < count).then(|| el().w_full().h(1.0).fill(k.c.border_muted));
        col().w_full().child(row).children(line)
    });
    col()
        .key(title)
        .w_full()
        .gap(10.0)
        .child(heading(title, k))
        .child(tile(k).w_full().children(rows))
}

fn line(_: &Kit) -> El {
    row().w_full().px(16.0).py(12.0).gap(16.0).center_y()
}

fn setting(name: &'static str, about: El, control: El, k: &Kit) -> El {
    line(k)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(name).font(k.ty.ui_compact).color(k.c.text_base))
                .child(about),
        )
        .child(control)
}
