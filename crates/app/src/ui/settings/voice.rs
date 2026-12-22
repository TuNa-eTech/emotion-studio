use super::*;
use crate::services::{self, ServiceAction::*};

fn primary(
    id: &'static str,
    title: &str,
    k: &Kit,
    disabled: bool,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    Button::new(title.to_string())
        .variant(ButtonVariant::Contrast)
        .disabled(disabled)
        .on_press(run)
        .build(k)
        .key(id)
}

fn connection(s: &Studio, k: &Kit) -> El {
    let l = &s.chat.local;
    let p = &l.eleven;
    let a = &s.chat.choice.access;
    let busy = s.access_locked();
    let saved = p.stored;
    let manage = !saved || p.manage_key || s.settings.target == Some("Local key storage");
    let typed = !l.key.text.trim().is_empty();
    let status = match p.busy() {
        Some(Connect | Refresh) => "Checking key and loading models and voices…",
        #[cfg(target_os = "macos")]
        Some(MoveKey) => "Moving key from Keychain…",
        Some(Remove) => "Removing key…",
        _ if l.needs_key && saved => "Check your saved key or replace it in Manage key.",
        _ if l.needs_key => p.message.as_deref().unwrap_or("Enter a key to reconnect."),
        _ if saved && !a.eleven => "Disabled · Settings kept on this Mac",
        _ => p.message.as_deref().unwrap_or(if saved {
            "Saved settings · Refresh to load voices"
        } else {
            "Connect your account to load models and voices."
        }),
    };
    let mut head = row()
        .key("eleven-connection")
        .w_full()
        .center_y()
        .gap(10.)
        .child(icon(&icons::SOUND, 20.).color(k.c.icon_accent))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(4.)
                .child(heading("ElevenLabs", k))
                .child(label(status, k).color(
                    if a.eleven && p.message.is_some() && !l.needs_key {
                        k.c.icon_accent
                    } else {
                        k.c.text_muted
                    },
                )),
        );
    let input = rune_kit::TextInput::new(&l.key)
        .width(None)
        .large()
        .label("ElevenLabs API key")
        .placeholder(if saved {
            "Paste a replacement API key"
        } else {
            "Paste your ElevenLabs API key"
        })
        .secure()
        .disabled(p.busy().is_some())
        .on_edit(|s: &mut Studio| &mut s.chat.local.key)
        .on_submit(|s: &mut Studio, _: &mut Tx| s.service_action(Connect))
        .build(k)
        .key("service-secret")
        .grow(1.)
        .min_w(0.);
    let connect = primary(
        "save-key",
        if p.busy() == Some(Connect) {
            "Connecting…"
        } else if saved {
            "Replace key"
        } else {
            "Connect"
        },
        k,
        !typed || busy,
        |s, _| s.service_action(Connect),
    );
    let refresh = btn("test-key", "Refresh", k, |s, _| s.service_action(Refresh))
        .help("Test the saved key and reload models and voices")
        .disabled(busy || typed);
    let controls = row()
        .key("eleven-credentials")
        .w_full()
        .center_y()
        .gap(8.)
        .child(input)
        .child(connect);
    if saved {
        head = head.child(refresh).child(
            btn(
                "manage-key",
                if manage { "Done" } else { "Manage key…" },
                k,
                |s, t| {
                    let open = !s.chat.local.eleven.manage_key
                        && s.settings.target != Some("Local key storage");
                    s.settings.target = None;
                    s.chat.local.eleven.manage_key = open;
                    if open {
                        t.focus("service-secret", false)
                    } else {
                        s.wipe_secret()
                    }
                },
            )
            .disabled(busy),
        );
    }
    #[cfg(target_os = "macos")]
    if !saved {
        head = head.child(
            btn("move-key", "Move from Keychain…", k, |s, _| {
                s.settings.confirm = Some(Confirm::MoveKey)
            })
            .disabled(busy || typed),
        );
    }
    head = head.children(saved.then(|| {
        workspace::toggle("toggle-eleven", "Enable ElevenLabs", a.eleven, k, |s| {
            s.chat.local.eleven.stop_preview();
            s.set_access(|a| a.eleven ^= true)
        })
        .disabled(busy)
    }));
    let footer = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(icon(&icons::LOCK, 14.).color(k.c.text_muted))
        .child(
            label(
                "Studio encrypts your key locally and unlocks it automatically.",
                k,
            )
            .grow(1.)
            .min_w(0.),
        )
        .children(saved.then(|| {
            btn("remove-key", "Remove key…", k, |s, _| {
                s.settings.confirm = Some(Confirm::RemoveKey)
            })
            .disabled(busy)
        }));
    let card = tile(k)
        .w_full()
        .padding(16.)
        .gap(12.)
        .fill(k.c.text_base.alpha(0.028))
        .child(head)
        .children(manage.then(|| {
            rune_kit::Field::new()
                .label("API key")
                .control(controls)
                .build(k)
        }))
        .children(
            p.error
                .as_ref()
                .map(|e| label(e, k).key("eleven-error").color(k.c.danger.fg)),
        )
        .children(
            p.warning
                .as_ref()
                .map(|e| label(e, k).key("eleven-warning")),
        )
        .children(manage.then(|| anchor(s, "Local key storage", footer, k)));
    anchor(s, "ElevenLabs", card, k)
}

fn voice_options(voices: &[services::eleven::Voice]) -> Vec<rune_kit::ComboboxOption> {
    let mut counts = std::collections::HashMap::new();
    for voice in voices {
        *counts.entry(voice.label()).or_insert(0usize) += 1;
    }
    voices
        .iter()
        .map(|v| {
            let name = if counts[v.label()] > 1 {
                format!("{} · {}", v.label(), v.voice_id)
            } else {
                v.label().to_owned()
            };
            rune_kit::ComboboxOption::new(v.voice_id.clone(), name)
        })
        .collect()
}
fn choose_voice(s: &mut Studio, id: &str, _: &mut Tx) {
    if let Some(v) = s
        .chat
        .local
        .eleven
        .voices
        .iter()
        .find(|v| v.voice_id == id)
        .cloned()
    {
        s.chat.local.eleven.stop_preview();
        s.chat.local.voice = rune::TextEdit::new(v.voice_id.clone());
        s.set_access(|a| a.use_voice(&v));
    }
}
fn choices(s: &Studio, k: &Kit, over: &mut Vec<El>) -> El {
    let l = &s.chat.local;
    let p = &l.eleven;
    let a = &s.chat.choice.access;
    let locked = s.access_locked();
    let selected = &a.speech.selected;
    let models: Vec<_> = a
        .speech
        .models
        .iter()
        .map(|m| rune_kit::SelectOption::new(&m.id, &m.name))
        .collect();
    let model = rune_kit::Select::options("voice-model", &models)
        .label("Active model")
        .appearance(rune_kit::SelectAppearance::Field)
        .fill()
        .current(Some(a.voice_model()))
        .placeholder(a.model_name().to_owned())
        .open_state(&s.settings.model_picker, |s: &mut Studio| {
            &mut s.settings.model_picker
        })
        .disabled(locked || models.is_empty())
        .on_choose(|s: &mut Studio, id, _| {
            s.chat.local.eleven.stop_preview();
            s.set_access(|a| a.speech.select(id, true))
        })
        .build(k, over);
    let voice = rune_kit::Combobox::new(
        "voice-picker",
        &s.settings.voice_picker,
        &voice_options(&p.voices),
        |s: &mut Studio| &mut s.settings.voice_picker,
    )
    .label("Voice")
    .fill()
    .placeholder("Choose a voice")
    .search_placeholder("Search voices")
    .current((!a.voice.is_empty()).then_some(a.voice.as_str()))
    .current_label(
        (!a.voice.is_empty() && !p.voices.iter().any(|v| v.voice_id == a.voice))
            .then(|| a.voice_name()),
    )
    .disabled(locked || p.voices.is_empty())
    .on_choose(choose_voice)
    .build(k, over);
    let field = |name: &str, control| {
        rune_kit::Field::new()
            .label(name.to_owned())
            .control(control)
            .build(k)
            .grow(1.)
            .min_w(0.)
    };
    let mut card = col()
        .w_full()
        .gap(12.)
        .padding(16.)
        .child(
            row()
                .w_full()
                .gap(12.)
                .child(field("Active model", model))
                .child(field("Voice", voice)),
        )
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(
                    btn(
                        "manage-models",
                        if p.expanded {
                            "Done"
                        } else {
                            "Select models…"
                        },
                        k,
                        |s, _| s.chat.local.eleven.expanded ^= true,
                    )
                    .disabled(a.speech.models.is_empty()),
                )
                .child(
                    label(format!("{} selected", selected.len()), k)
                        .grow(1.)
                        .min_w(0.),
                )
                .child(btn(
                    "manual-voice",
                    if p.manual {
                        "Hide ID"
                    } else {
                        "Enter voice ID"
                    },
                    k,
                    |s, _| s.chat.local.eleven.manual ^= true,
                )),
        );
    if p.manual {
        let id = l.voice.text.trim();
        card = card.child(
            rune_kit::Field::new()
                .label("Voice ID")
                .control(
                    row()
                        .center_y()
                        .w_full()
                        .gap(8.)
                        .child(
                            rune_kit::TextInput::new(&l.voice)
                                .width(None)
                                .large()
                                .label("Voice ID")
                                .invalid(!id.is_empty() && !services::eleven::valid_id(id))
                                .placeholder("Voice ID")
                                .on_edit(|s: &mut Studio| &mut s.chat.local.voice)
                                .build(k)
                                .key("voice-id")
                                .grow(1.)
                                .min_w(0.),
                        )
                        .child(
                            btn("save-voice", "Use voice", k, |s, _| {
                                let id = s.chat.local.voice.text.trim().to_owned();
                                if services::eleven::valid_id(&id) {
                                    s.chat.local.eleven.stop_preview();
                                    s.set_access(|a| {
                                        a.voice = id;
                                        a.speech.voice_name.clear()
                                    });
                                    s.chat.local.eleven.manual = false;
                                }
                            })
                            .disabled(locked || !services::eleven::valid_id(id)),
                        ),
                )
                .build(k),
        );
    }
    if p.expanded {
        card = card.child(label(
            "Select models for quick switching in Chat. Each request uses only the active model.",
            k,
        ));
        for m in &a.speech.models {
            let id = m.id.clone();
            let on = selected.contains(&id);
            let active = id == a.voice_model();
            let meta = if m.languages == 0 {
                id.clone()
            } else {
                format!(
                    "{} languages{}",
                    m.languages,
                    if m.vietnamese { " · Vietnamese" } else { "" }
                )
            };
            let choose = id.clone();
            let mut item = row()
                .key(format!("speech-{id}"))
                .w_full()
                .center_y()
                .gap(10.)
                .padding(10.)
                .radius(8.)
                .child(
                    rune_kit::Checkbox::new(on)
                        .label(m.name.clone())
                        .description(meta)
                        .wrap_anywhere()
                        .disabled(locked || on && selected.len() == 1)
                        .on_toggle(move |s: &mut Studio| {
                            s.chat.local.eleven.stop_preview();
                            s.set_access(|a| a.speech.select(&choose, false))
                        })
                        .build(k)
                        .key(format!("speech-toggle-{id}"))
                        .grow(1.)
                        .min_w(0.),
                );
            if active {
                item = item
                    .fill(k.c.icon_accent.alpha(0.10))
                    .child(small("Active", k).color(k.c.icon_accent))
            } else {
                item = item.child(
                    btn(&format!("use-{id}"), "Use", k, move |s, _| {
                        s.chat.local.eleven.stop_preview();
                        s.set_access(|a| a.speech.select(&id, true))
                    })
                    .disabled(locked),
                )
            }
            card = card.child(item);
        }
    }
    anchor(s, "Models and voices", card, k)
}

fn preview(s: &Studio, k: &Kit) -> El {
    let l = &s.chat.local;
    let p = &l.eleven;
    let n = p.sample.text.trim().chars().count();
    let over = n > services::MAX_SAMPLE;
    let test = primary(
        "preview-voice",
        if p.busy() == Some(Preview) {
            "Generating…"
        } else {
            "Generate & play…"
        },
        k,
        s.access_locked()
            || l.needs_key
            || !l.key.text.is_empty()
            || !services::can_preview(&s.chat.choice.access, &p.sample.text),
        |s, _| s.settings.confirm = Some(Confirm::Speech),
    );
    let input = rune_kit::TextInput::new(&p.sample)
        .width(None)
        .large()
        .label("Preview text")
        .disabled(p.busy() == Some(Preview))
        .invalid(over)
        .placeholder("Type a short sentence to hear this voice")
        .on_edit(|s: &mut Studio| &mut s.chat.local.eleven.sample)
        .build(k)
        .key("voice-sample");
    let mut actions = row().w_full().gap(8.).center_y().child(
        label(
            if l.needs_key {
                "Reconnect your key first.".into()
            } else if !l.key.text.is_empty() {
                "Save or clear the new key first.".into()
            } else if s.chat.choice.access.voice.is_empty() {
                "Choose a voice first.".into()
            } else {
                format!("{n}/{} · Uses ElevenLabs credits", services::MAX_SAMPLE)
            },
            k,
        )
        .grow(1.)
        .min_w(0.)
        .color(if over { k.c.danger.fg } else { k.c.text_muted }),
    );
    if let Some(audio) = &p.audio {
        actions = actions.child(
            btn(
                "replay-voice",
                if audio.playing() { "Stop" } else { "Replay" },
                k,
                |s, _| s.chat.local.eleven.toggle_playback(),
            )
            .help("Play the last sample locally"),
        );
    }
    let box_ = col()
        .w_full()
        .gap(10.)
        .padding(16.)
        .child(
            rune_kit::Field::new()
                .label("Voice preview")
                .control(input)
                .build(k),
        )
        .child(actions.child(test))
        .children(
            p.preview_error
                .as_ref()
                .map(|e| label(e, k).color(k.c.danger.fg)),
        );
    anchor(s, "Voice preview", box_, k)
}

pub(super) fn content(s: &Studio, k: &Kit, over: &mut Vec<El>) -> Vec<El> {
    let a = &s.chat.choice.access;
    let mut rows = vec![connection(s, k)];
    if a.eleven {
        rows.push(group(
            "Models and voices",
            vec![choices(s, k, over), preview(s, k)],
            k,
        ));
    } else {
        rows.push(group("Getting started",vec![col().w_full().padding(16.).gap(9.)
            .child(label("1    Use an API key with Models read, Voices read and Text to Speech access.",k))
            .child(label("2    Select multiple models, then choose one model and voice to use.",k))
            .child(label("3    Generate a sample or use ElevenLabs voice in Chat.",k))],k));
    }
    rows.push(group(
        "On this Mac",
        vec![setting(
            s,
            "System voice",
            label(
                "Use Voiceover in Chat with a macOS voice. No API key required.",
                k,
            ),
            small("Local", k).color(k.c.icon_accent),
            k,
        )],
        k,
    ));
    rows
}

#[cfg(test)]
mod tests {
    use super::{services::eleven::Voice, voice_options};

    #[test]
    fn voice_picker_distinguishes_duplicate_names_and_keeps_provider_ids() {
        let voices = [
            ("a1", Some("Bella")),
            ("a2", Some("Alice")),
            ("a3", Some("Bella")),
            ("a4", None),
        ]
        .map(|(id, name)| Voice {
            voice_id: id.to_owned(),
            name: name.map(str::to_owned),
        });
        let options = voice_options(&voices);
        let labels: Vec<_> = options
            .iter()
            .map(|v| (v.id.as_str(), v.label.as_str()))
            .collect();
        assert_eq!(
            labels,
            [
                ("a1", "Bella · a1"),
                ("a2", "Alice"),
                ("a3", "Bella · a3"),
                ("a4", "a4"),
            ]
        );
    }
}
