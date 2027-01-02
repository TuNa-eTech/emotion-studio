use super::super::chat::mono;
use super::*;
use crate::{
    chat::Found,
    models::{ENGINE, MODELS, State, engine, runtime::RUNTIMES},
};
use emotion_agent::{Agent, Missing};
use rune_kit::{Collapsible, ControlSize, CopyButton};
fn agent(s: &Studio, agent: Agent, k: &Kit) -> El {
    if agent == Agent::Emotion {
        let mut words = match s.chat.found(agent) {
            Some(Found::Missing(Missing::Broken(why))) => why.clone(),
            Some(Found::Ready(_)) => "Ready".into(),
            _ => "Checking…".into(),
        };
        if let Some(a) = &s.account.wallet.access {
            words.push_str(&format!(" · {}", super::billing::plan(a)));
        }
        if let Some(list) = &s.chat.emotion.models {
            if let Some(q) = &list.quota {
                words.push_str(&format!(
                    " · {} messages left",
                    q.limit.saturating_sub(q.used.saturating_add(q.held))
                ))
            }
            for m in &list.models {
                words.push_str(&format!(
                    "\n{} · Up to {} credits per message",
                    m.name,
                    crate::account::cloud::credits(m.ceiling_credits)
                ));
            }
        }
        let label = if matches!(s.chat.found(agent), Some(Found::Missing(_))) {
            s.chat.emotion.button
        } else {
            "Check again"
        };
        let check = Button::new(label)
            .variant(ButtonVariant::Outline)
            .on_press(Studio::emotion_action)
            .build(k)
            .key("check-emotion");
        return setting(s, "Emotion", small(words, k).w_full().wrap(), check, k);
    }
    let (state, command) = match s.chat.found(agent) {
        Some(Found::Looking) => ("Checking…".to_owned(), None),
        None => ("Not checked yet".to_owned(), None),
        Some(Found::Ready(_)) => ("Ready".to_owned(), None),
        Some(Found::Missing(Missing::NotInstalled)) => {
            ("Not installed".into(), agent.cli().map(|cli| cli.install))
        }
        Some(Found::Missing(Missing::SignedOut)) => {
            ("Not signed in".into(), agent.cli().map(|cli| cli.sign_in))
        }
        Some(Found::Missing(Missing::Broken(why))) => (format!("Not responding ({why})"), None),
    };
    let setup = command.map(|command| {
        let line = row()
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
                    .key(format!("copy-command-{}", agent.id())),
            );
        let open = s.settings.agent_setup == Some(agent);
        Collapsible::new("Setup instructions", open)
            .key(format!("setup-{}", agent.id()))
            .control_size(ControlSize::Small)
            .arrow_always()
            .arrow_start()
            .on_toggle(move |s: &mut Studio| s.settings.agent_setup = (!open).then_some(agent))
            .child(
                col()
                    .w_full()
                    .pt(6.)
                    .gap(4.)
                    .child(
                        small("Run this in Terminal, then check again.", k)
                            .w_full()
                            .wrap()
                            .key(format!("setup-tip-{}", agent.id())),
                    )
                    .child(line),
            )
            .build(k)
    });
    let state = col()
        .w_full()
        .gap(4.0)
        .child(small(state, k).w_full().wrap())
        .children(setup);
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
    .on_press(move |s: &mut Studio| {
        s.settings.agent_setup = None;
        s.chat.look_again(agent)
    })
    .build(k)
    .key(format!("check-{}", agent.id()));
    setting(s, agent.name(), state, check, k)
}

pub(super) fn agents(s: &Studio, k: &Kit) -> Vec<El> {
    let items = Agent::ALL.map(|a| agent(s, a, k)).into();
    let trusted = s.project_trusted();
    let title = &s.history.project().title;
    let status = if s.projects.trust_key.is_none() {
        format!("Cannot verify the folder for “{title}”. Copy your draft and restart Studio.")
    } else if trusted {
        format!("In “{title}”, any agent you choose can start as soon as you send a message.")
    } else {
        format!("In “{title}”, Studio asks before sending each message to any agent.")
    };
    vec![
        group(
            "Project permissions",
            vec![setting(
                s,
                "Always allow",
                label(status, k),
                super::super::chat::always_allow(s)
                    .hide_label()
                    .build(k)
                    .key("project-trust"),
                k,
            )],
            k,
        ),
        note(
            "Agents run commands in the project sandbox. They can share project data with their AI provider and use credits when you send a message.",
            k,
        ),
        group("Your agents", items, k),
        group(
            "Using Chat",
            vec![setting(
                s,
                "Agent and model",
                label("Choose them in the Chat input.", k),
                btn("back-chat", "Back to chat", k, |s, t| {
                    s.go(crate::pages::Page::Editor);
                    s.set_open(crate::layout::Panel::Chat, true);
                    t.focus("composer", false)
                }),
                k,
            )],
            k,
        ),
        note("Checking an agent may contact its provider.", k),
    ]
}
pub(super) fn models(s: &Studio, k: &Kit) -> Vec<El> {
    if !cfg!(target_os = "macos") {
        return vec![note(
            "You can still use connected providers in Voice & Audio and your own CLI in Chat agents.",
            k,
        )];
    }
    let access = &s.chat.choice.access;
    let mut weights = Vec::new();
    let mut runtimes = Vec::new();
    let engine = emotion_scenes::Engine::find().map(|engine| engine.root.clone());
    let artifacts = MODELS.into_iter().chain(RUNTIMES).chain(engine::package());
    for (i, artifact) in artifacts.enumerate() {
        let name = artifact.name;
        let weight = i < MODELS.len();
        let path = match i {
            0 => &access.whisper,
            1 => &access.llm,
            2 => &access.mask,
            ENGINE => &engine,
            _ => &access.runtimes[i - MODELS.len()],
        };
        let custom = weight && path.as_ref().is_some_and(|p| !s.downloads.managed(i, p));
        let state = &s.downloads.states[i];
        let mut buttons = col().gap(5.);
        let busy = matches!(state, State::Busy(_));
        let (status, action) = match state {
            _ if custom && busy => ("Custom file · Managed download in progress".into(), None),
            _ if custom => ("Custom file".into(), None),
            State::Busy(msg) => (msg.clone(), None),
            State::Ready if path.is_some() => (
                "Ready".into(),
                Some(if weight {
                    "Download again"
                } else {
                    "Reinstall"
                }),
            ),
            // It is only downloaded once a project needs it, so it can be there from before.
            State::Idle if i == ENGINE && path.is_some() => ("Ready".into(), Some("Reinstall")),
            State::Failed(e) => (
                if path.is_some() {
                    format!("{e} · Previous version kept")
                } else {
                    e.clone()
                },
                Some("Retry"),
            ),
            _ => (
                "Not installed".into(),
                Some(if weight { "Download" } else { "Install" }),
            ),
        };
        let source = artifact.url.split('/').nth(2).unwrap_or_default();
        let bytes = if custom {
            access.sizes.get(name).copied().unwrap_or(0)
        } else {
            artifact.bytes
        };
        let hint = match i {
            0 => "Captions · .bin",
            1 => "Edit suggestions · .gguf",
            2 => "Remove backgrounds · .onnx",
            _ => "Runtime",
        };
        let origin = if custom {
            "Local file".to_owned()
        } else {
            format!("{} · {source}", artifact.label)
        };
        let mut info = col().gap(4.).w_full().child(label(
            format!(
                "{origin} · {:.1} MiB ({bytes} bytes){}",
                bytes as f64 / 1048576.,
                if i == 3 { " + packages" } else { "" }
            ),
            k,
        ));
        if weight {
            info = info.child(label(hint, k))
        } else if i == ENGINE {
            info = info.child(label("Scenes written in Rust", k))
        }
        if let Some(p) = path {
            info = info.child(label(p.display().to_string(), k))
        }
        let color = if custom || status == "Ready" {
            k.c.icon_accent
        } else if matches!(state, State::Failed(_)) {
            k.c.danger.fg
        } else {
            k.c.text_muted
        };
        info = info.child(label(&status, k).color(color));
        if let Some(percent) = status
            .strip_prefix("Downloading ")
            .and_then(|v| v.trim_end_matches('%').parse::<f32>().ok())
        {
            info = info.child(
                rune_kit::Progress::new(Some(percent / 100.))
                    .build(k)
                    .w_full(),
            )
        }
        if let Some(action) = action {
            let id = if weight {
                format!("download-{name}")
            } else {
                format!("runtime-{}", i - MODELS.len())
            };
            buttons = buttons.child(
                btn(&id, action, k, move |s, _| s.download_model(i))
                    .disabled(s.chat.local.job.is_some()),
            );
        }
        if busy && !matches!(state,State::Busy(msg) if msg=="Cancelling…") {
            buttons = buttons.child(btn(&format!("stop-{i}"), "Cancel", k, move |s, _| {
                s.downloads.cancel(i)
            }))
        }
        if weight {
            let runtime = usize::from(i == 1);
            if path.is_some() && access.runtimes[runtime].is_none() {
                let need = RUNTIMES[runtime].name;
                info = info.child(btn(
                    &format!("need-{i}"),
                    &format!("Check {need} →"),
                    k,
                    move |s, t| s.visit_settings(Section::Models, Some(need), t),
                ));
            }
            if let Some(error) = &s.settings.model_errors[i] {
                info = info.child(label(error, k).color(k.c.danger.fg))
            }
            buttons = buttons.child(
                btn(
                    &format!("choose-{name}"),
                    "Choose file…",
                    k,
                    move |s, t| s.choose_model_file(name, t),
                )
                .disabled(s.access_locked()),
            );
            if path.is_some() && !busy {
                buttons = buttons.child(
                    btn(&format!("forget-{name}"), "Forget…", k, move |s, _| {
                        s.settings.confirm = Some(Confirm::Forget(i))
                    })
                    .disabled(s.access_locked()),
                )
            }
        }
        let item = setting(s, name, info, buttons, k);
        if weight {
            weights.push(item)
        } else {
            runtimes.push(item)
        }
    }
    vec![
        group("Models", weights, k),
        group("Runtimes", runtimes, k),
        note(
            "Downloads use the internet. Your media stays on this device during local processing.",
            k,
        ),
    ]
}
