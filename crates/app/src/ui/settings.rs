//! The settings page.

use emotion_agent::{Agent, Missing};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, CopyButton, Kit, SegmentedControl};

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
        vec![
            general,
            chat_agents(s, k),
            models(s, k),
            voice(s, k),
            keys,
            about,
        ],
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
        row()
            .w_full()
            .gap(6.)
            .center_y()
            .child(
                text(command)
                    .min_w(0.)
                    .shrink()
                    .selectable(true)
                    .wrap()
                    .wrap_anywhere()
                    .font(mono(k))
                    .color(k.c.text_base),
            )
            .child(
                CopyButton::new(command)
                    .help("Copy command")
                    .copied_help("Copied")
                    .build(k)
                    .key(format!("copy-command-{}", agent.program())),
            )
    });
    let state = col()
        .w_full()
        .gap(4.0)
        .child(small(state, k).w_full().wrap())
        .children(command);
    let found = s.chat.found(agent);
    let check = Button::new(if found.is_none() {
        "Check"
    } else {
        "Check again"
    })
    .variant(ButtonVariant::Outline)
    .disabled(
        matches!(found, Some(Found::Looking))
            || s.chat.working.as_ref().is_some_and(|w| w.agent == agent),
    )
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

fn btn(id: &str, name: &str, k: &Kit, f: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    Button::new(name.to_owned())
        .variant(ButtonVariant::Outline)
        .on_press(f)
        .build(k)
        .key(id.to_owned())
}
fn chat_agents(s: &Studio, k: &Kit) -> El {
    let mut items = vec![line(k)
        .child(muted_line("Choose an agent beside + in Chat. Checking a CLI may contact its provider. Editing tools run locally.", k)
            .min_w(0.).grow(1.).wrap())
        .child(btn("back-chat", "Back to chat", k, |s, t| {
            s.go(Page::Editor);
            s.set_open(crate::layout::Panel::Chat, true);
            t.focus("composer", false)
        }))];
    items.extend(Agent::ALL.map(|a| agent(s, a, k)));
    group("Chat agents", items, k)
}

fn models(s: &Studio, k: &Kit) -> El {
    let a = &s.chat.choice.access;
    let mut items: Vec<_> = [
        (
            "Whisper",
            "Local captions · whisper-cli and .bin",
            a.whisper.as_ref(),
        ),
        (
            "Language",
            "Local edit suggestions · llama-cli and .gguf",
            a.llm.as_ref(),
        ),
        (
            "Cutout",
            "Image masks · U²-Net .onnx and Python ONNX Runtime",
            a.mask.as_ref(),
        ),
    ]
    .into_iter()
    .map(|(name, hint, path)| {
        let desc = path.map_or_else(
            || hint.to_string(),
            |p| {
                let size = a
                    .sizes
                    .get(name)
                    .map(|n| format!(" · {:.1} MiB", *n as f64 / 1048576.))
                    .unwrap_or_default();
                format!("{hint}{size} · {}", p.display())
            },
        );
        let mut buttons = row().gap(4.).child(btn(
            &format!("choose-{name}"),
            "Choose file…",
            k,
            move |s, t| s.choose_model_file(name, t),
        ));
        if path.is_some() {
            buttons = buttons.child(btn(&format!("forget-{name}"), "Forget", k, move |s, _| {
                s.set_access(|a| match name {
                    "Whisper" => a.whisper = None,
                    "Language" => a.llm = None,
                    _ => a.mask = None,
                })
            }))
        }
        setting(name, muted(desc, k).wrap().wrap_anywhere(), buttons, k)
    })
    .collect();
    let mut picker = row().gap(4.).child(btn(
        "choose-temp",
        "Choose folder…",
        k,
        Studio::choose_scratch,
    ));
    if a.scratch.is_some() {
        picker = picker.child(btn("reset-temp", "Reset", k, |s, _| {
            s.set_access(|o| o.scratch = None)
        }));
    }
    let location = a
        .scratch
        .as_ref()
        .map_or_else(|| "Project cache".into(), |p| p.display().to_string());
    items.push(setting(
        "Temporary files",
        muted(location, k).wrap().wrap_anywhere(),
        picker,
        k,
    ));
    group("Local models", items, k)
}
fn voice(s: &Studio, k: &Kit) -> El {
    use crate::services::ServiceAction::*;
    let access = &s.chat.choice.access;
    let mut items = vec![setting(
        "ElevenLabs",
        muted_line(
            "Send approved text for voiceover. Your own account may be billed.",
            k,
        )
        .wrap(),
        btn(
            "toggle-eleven",
            if access.eleven {
                "Disable service"
            } else {
                "Enable service"
            },
            k,
            |s, _| s.set_access(|a| a.eleven ^= true),
        ),
        k,
    )];
    if !s.chat.local.service_status.is_empty() {
        items.push(line(k).child(muted(&s.chat.local.service_status, k).wrap()))
    }
    if access.eleven {
        items.push(setting(
            "Voice model",
            muted_line("Choose the model for approved requests.", k),
            btn("voice-model", access.voice_model(), k, |s, _| {
                s.set_access(|a| a.fast_voice ^= true)
            }),
            k,
        ));
        let key = rune::text_input(&s.chat.local.key, k.ty.ui)
            .key("service-secret")
            .label("ElevenLabs API key")
            .secure()
            .single_line()
            .h(32.)
            .grow(1.)
            .min_w(0.)
            .px(8.)
            .radius(8.)
            .fill(k.c.pressed)
            .color(k.c.text_base)
            .placeholder("API key · Keychain only", k.c.text_muted)
            .on_edit(|s: &mut Studio| &mut s.chat.local.key);
        let voice = rune::text_input(&s.chat.local.voice, k.ty.ui)
            .key("voice-id")
            .label("Voice ID")
            .single_line()
            .h(32.)
            .grow(1.)
            .min_w(0.)
            .px(8.)
            .radius(8.)
            .fill(k.c.pressed)
            .color(k.c.text_base)
            .placeholder("Voice ID", k.c.text_muted)
            .on_edit(|s: &mut Studio| &mut s.chat.local.voice);
        items.push(
            line(k)
                .child(voice)
                .child(btn("save-voice", "Use voice", k, |s, _| {
                    let id = s.chat.local.voice.text.trim().to_owned();
                    let mut a = s.chat.choice.access.clone();
                    a.voice = id.clone();
                    if let Err(e) = crate::services::validate(&a) {
                        s.chat.local.service_status = e
                    } else {
                        s.set_access(|a| a.voice = id)
                    }
                })),
        );
        items.push(
            line(k)
                .child(key)
                .child(btn("save-key", "Save / replace key", k, |s, _| {
                    s.service_action(Save)
                })),
        );
        items.push(setting(
            "Check account",
            muted_line(
                "One request to ElevenLabs with your key. No project data.",
                k,
            ),
            btn("test-key", "Test connection", k, |s, _| {
                s.service_action(Test)
            }),
            k,
        ));
    }
    items.push(setting(
        "System Keychain",
        muted_line(
            "Remove the ElevenLabs key at any time, even while offline.",
            k,
        ),
        btn("remove-key", "Remove key", k, |s, _| {
            s.service_action(Remove)
        }),
        k,
    ));
    group("Voice service", items, k)
}
