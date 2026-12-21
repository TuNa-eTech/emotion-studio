use super::super::chat::mono;
use super::*;
use crate::{
    chat::Found,
    models::{MODELS, State, runtime::RUNTIMES},
};
use emotion_agent::{Agent, Missing};
use rune_kit::CopyButton;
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
    setting(s, agent.name(), state, check, k)
}

fn muted_line(words: &'static str, k: &Kit) -> El {
    muted(words, k).font(k.ty.small)
}

pub(super) fn agents(s: &Studio, k: &Kit) -> Vec<El> {
    let items = Agent::ALL.map(|a| agent(s, a, k)).into();
    vec![
        group("Command-line tools", items, k),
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
        note(
            "Checking a CLI may contact its provider. Sending a message requires your approval for that turn.",
            k,
        ),
    ]
}
pub(super) fn voice(s: &Studio, k: &Kit) -> Vec<El> {
    use crate::services::ServiceAction::*;
    let access = &s.chat.choice.access;
    let mut items = vec![setting(
        s,
        "ElevenLabs",
        muted_line(
            "Send approved text for voiceover. Your own account may be billed.",
            k,
        )
        .wrap(),
        workspace::toggle("toggle-eleven", "ElevenLabs", access.eleven, k, |s| {
            s.set_access(|a| a.eleven ^= true)
        })
        .disabled(s.access_locked()),
        k,
    )];
    if !s.chat.local.service_status.is_empty() {
        items.push(line(k).child(muted(&s.chat.local.service_status, k).wrap()))
    }
    if access.eleven {
        items.push(setting(
            s,
            "Voice model",
            muted_line("Choose the model for approved requests.", k),
            btn("voice-model", access.voice_model(), k, |s, _| {
                s.set_access(|a| a.fast_voice ^= true)
            })
            .disabled(s.access_locked()),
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
            line(k).child(voice).child(
                btn("save-voice", "Use voice", k, |s, _| {
                    let id = s.chat.local.voice.text.trim().to_owned();
                    let mut a = s.chat.choice.access.clone();
                    a.voice = id.clone();
                    if let Err(e) = crate::services::validate(&a) {
                        s.chat.local.service_status = e
                    } else {
                        s.set_access(|a| a.voice = id)
                    }
                })
                .disabled(s.access_locked()),
            ),
        );
        items.push(
            line(k).child(key).child(
                btn("save-key", "Save / replace key", k, |s, _| {
                    s.service_action(Save)
                })
                .disabled(s.chat.local.credentials.is_some()),
            ),
        );
        items.push(setting(
            s,
            "Check account",
            muted_line(
                "One request to ElevenLabs with your key. No project data.",
                k,
            ),
            btn("test-key", "Test connection", k, |s, _| {
                s.service_action(Test)
            })
            .disabled(s.chat.local.credentials.is_some()),
            k,
        ));
    }
    items.push(setting(
        s,
        "System Keychain",
        muted_line(
            "Remove the ElevenLabs key at any time, even while offline.",
            k,
        ),
        btn("remove-key", "Remove key", k, |s, _| {
            s.settings.confirm = Some(Confirm::RemoveKey)
        })
        .disabled(s.chat.local.credentials.is_some()),
        k,
    ));
    vec![
        group(
            "On this Mac",
            vec![setting(
                s,
                "System voice",
                label("Voiceover uses your installed macOS voice.", k),
                small("Local", k).color(k.c.icon_accent),
                k,
            )],
            k,
        ),
        group("Voice service", items, k),
        note(
            "Saving a key makes no network request. Disabling the service keeps your key.",
            k,
        ),
    ]
}
pub(super) fn models(s: &Studio, k: &Kit) -> Vec<El> {
    let access = &s.chat.choice.access;
    let mut weights = Vec::new();
    let mut runtimes = Vec::new();
    for (i, artifact) in MODELS.into_iter().chain(RUNTIMES).enumerate() {
        let name = artifact.name;
        let weight = i < MODELS.len();
        let path = match i {
            0 => &access.whisper,
            1 => &access.llm,
            2 => &access.mask,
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
            "Downloads use the internet. Your media stays on this Mac during local processing.",
            k,
        ),
    ]
}
