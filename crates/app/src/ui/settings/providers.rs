use super::*;
use crate::{ai::providers::ALL, services::vault::PRIMARY};
use emotion_ai_core::{Binding, SpeechSource, Target, Task};
use emotion_ai_runtime::Data;
use rune_kit::TextInput;
mod usage;

fn card_body() -> El {
    col().w_full().min_w(0.).gap(10.).padding(16.)
}
fn buttons() -> El {
    row().w_full().gap(8.).center_y()
}
fn primary(id: &str, title: &str, k: &Kit, f: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    Button::new(title.to_owned())
        .variant(ButtonVariant::Contrast)
        .on_press(f)
        .build(k)
        .key(id.to_string())
}
fn select(
    id: &'static str,
    title: &str,
    items: Vec<(String, String)>,
    value: &str,
    k: &Kit,
    change: fn(&mut Studio, &str),
) -> El {
    let caption = items
        .iter()
        .find(|(v, _)| v == value)
        .map_or("Choose…", |(_, v)| v.as_str());
    let short = if caption.chars().count() > 29 {
        format!("{}…", caption.chars().take(27).collect::<String>())
    } else {
        caption.into()
    };
    let current = value.to_owned();
    let empty = items.is_empty();
    buttons().child(label(title, k).min_w(0.).grow(1.)).child(
        btn(id, &format!("{short}  ▾"), k, move |_, tx| {
            let menu =
                PopupMenu::new().items(items.iter().map(|(v, name)| {
                    PopupItem::new(v.clone(), name.clone()).checked(v == &current)
                }));
            tx.popup_menu(menu, id, move |s: &mut Studio, v, _| {
                if let Some(v) = v {
                    change(s, v)
                }
            });
        })
        .disabled(empty),
    )
}
fn accounts(s: &Studio, d: &Data, k: &Kit, auto: bool) -> El {
    let mut list = vec![];
    if auto {
        list.push((String::new(), "Auto · follow defaults".into()))
    }
    for a in &d.config.accounts {
        list.push((
            a.id.clone(),
            format!(
                "{} · {} · {}",
                a.label,
                a.provider,
                a.id.chars().take(6).collect::<String>()
            ),
        ));
    }
    select(
        if auto {
            "ai-default-account"
        } else {
            "ai-account"
        },
        "Account",
        list,
        &s.ai.account,
        k,
        |s, v| s.ai.select(v.into()),
    )
}
fn tabs(s: &Studio, k: &Kit) -> El {
    let mut bar = buttons();
    for (i, title) in ["Accounts", "Usage"].into_iter().enumerate() {
        let b = Button::new(title)
            .variant(if s.ai.tab == i {
                ButtonVariant::Contrast
            } else {
                ButtonVariant::Ghost
            })
            .on_press(move |s: &mut Studio, t: &mut Tx| {
                s.wipe_secret();
                s.ai.tab = i;
                s.ai.message.clear();
                t.scroll_to_y("settings-Voice", 0.);
            })
            .build(k)
            .key(format!("ai-tab-{i}"));
        bar = bar.child(b)
    }
    bar
}
fn voice_source(s: &Studio, source: SpeechSource, k: &Kit) -> El {
    use SpeechSource::*;
    let (id, hint) = match source {
        Auto => (
            "auto",
            "Automatic follows your defaults, then uses Emotion credits or an enabled personal key. Voiceover runs immediately and may incur charges.",
        ),
        Emotion => (
            "emotion",
            "Voiceover uses Emotion credits. Studio stops if the service is unavailable.",
        ),
        Personal => (
            "personal",
            "Voiceover uses an enabled personal API key. Your provider may charge you directly.",
        ),
        Off => (
            "off",
            "New voiceovers are off. Requests already sent may still finish and incur charges.",
        ),
    };
    let items = [
        ("auto", "Automatic"),
        ("emotion", "Emotion credits"),
        ("personal", "Personal API keys"),
        ("off", "Off"),
    ]
    .map(|(key, name)| (key.into(), name.into()))
    .into();
    let picker = select("voice-source", "Voice source", items, id, k, |s, id| {
        let source = match id {
            "auto" => Auto,
            "emotion" => Emotion,
            "personal" => Personal,
            "off" => Off,
            _ => return,
        };
        s.ai.config(|c| {
            c.speech_source = source;
            Ok(())
        });
        if matches!(source, Emotion | Auto) {
            s.account.wallet.refresh();
        }
    });
    let wallet = &s.account.wallet;
    let status = if wallet.speech_enabled() {
        "Emotion speech is available."
    } else {
        "Emotion speech is unavailable for this account."
    };
    let refresh = btn("refresh-speech", "Refresh", k, |s, _| {
        s.account.wallet.refresh()
    })
    .disabled(wallet.busy() || wallet.session.is_none());
    let card = card_body().child(picker).child(label(hint, k)).child(
        buttons()
            .child(label(status, k).min_w(0.).grow(1.))
            .child(refresh),
    );
    anchor(s, "Voice source", tile(k).w_full().child(card), k)
}

pub fn content(s: &Studio, k: &Kit, over: &mut Vec<El>) -> Vec<El> {
    let mut rows = vec![tabs(s, k)];
    if s.ai.tab == 0 && !s.ai.message.is_empty() {
        rows.push(
            label(&s.ai.message, k)
                .key("ai-status")
                .color(k.c.icon_accent),
        )
    }
    let project = s.projects.trust_key.as_deref().unwrap_or("");
    match (s.ai.tab, s.ai.data()) {
        (1, Some(d)) => rows.extend(usage::view(s, d, project, k)),
        (1, None) => rows.push(label("Audio usage is unavailable.", k)),
        (_, data) => {
            if let Some(d) = data {
                rows.push(voice_source(s, d.config.speech_source, k));
            }
            rows.push(label("Personal connections use your own account. Your provider may charge separately. No Emotion credits or trial requests are used.",k));
            rows.push(voice::connection(s, k));
            if let Some(d) = data {
                rows.extend(connections(s, d, k));
                if !d.config.accounts.is_empty() {
                    rows.push(defaults(s, d, project, k));
                }
            }
            rows.extend(voice::content(s, k, over));
        }
    }
    rows
}
fn connections(s: &Studio, d: &Data, k: &Kit) -> Vec<El> {
    let ai = &s.ai;
    let primary_connected = d.config.account(PRIMARY).is_some();
    let providers = ALL
        .iter()
        .map(|a| (a.id().into(), a.title().into()))
        .collect();
    let form = card_body()
        .children(primary_connected.then(|| {
            select(
                "ai-provider",
                "Service",
                providers,
                &ai.provider,
                k,
                |s, v| {
                    s.ai.provider = v.into();
                    s.wipe_secret()
                },
            )
        }))
        .child(
            TextInput::new(&ai.label)
                .width(None)
                .label("Account name")
                .placeholder("Account name, e.g. Production")
                .on_edit(|s: &mut Studio| &mut s.ai.label)
                .build(k)
                .key("ai-name"),
        )
        .child(
            TextInput::new(&ai.secret)
                .width(None)
                .secure()
                .label("API key")
                .placeholder("Paste API key")
                .on_edit(|s: &mut Studio| &mut s.ai.secret)
                .build(k)
                .key("ai-key"),
        )
        .child(
            buttons()
                .child(
                    label(
                        "Encrypted on this device. Connect checks the model catalog.",
                        k,
                    )
                    .min_w(0.)
                    .grow(1.),
                )
                .child(
                    primary("ai-connect", "Connect", k, |s, _| s.ai.connect(false))
                        .disabled(ai.loading),
                ),
        );
    let title = if primary_connected {
        "Add another account"
    } else {
        "Google Gemini"
    };
    let mut rows = vec![anchor(s, "Google Gemini", group(title, vec![form], k), k)];
    if !d.config.accounts.is_empty() {
        let mut controls = card_body().child(accounts(s, d, k, false));
        if let Some(a) = ai.account() {
            let mut actions = buttons();
            if a.id == PRIMARY {
                actions = actions.child(btn("ai-primary", "Manage ElevenLabs…", k, |s, t| {
                    s.visit_settings(Section::Voice, Some("ElevenLabs"), t)
                }));
            } else {
                actions = actions
                    .child(
                        btn("ai-refresh", "Refresh", k, |s, _| s.ai.connect(true))
                            .disabled(ai.loading),
                    )
                    .child(btn(
                        "ai-enable",
                        if a.enabled { "Disable" } else { "Enable" },
                        k,
                        |s, _| {
                            let id = s.ai.account.clone();
                            s.ai.config(|c| {
                                if let Some(a) = c.accounts.iter_mut().find(|a| a.id == id) {
                                    a.enabled = !a.enabled
                                }
                                Ok(())
                            })
                        },
                    ))
                    .child(
                        btn(
                            "ai-delete",
                            if ai.confirm_delete {
                                "Confirm removal"
                            } else {
                                "Remove…"
                            },
                            k,
                            |s, _| {
                                if s.ai.confirm_delete {
                                    s.ai.forget()
                                } else {
                                    s.ai.confirm_delete = true
                                }
                            },
                        )
                        .disabled(ai.loading),
                    );
            }
            controls = controls.child(actions);
            if ai.confirm_delete {
                controls = controls
                    .child(label(
                        "Delete this account and its local API key? Existing media stays on disk.",
                        k,
                    ))
                    .child(btn("ai-keep", "Cancel", k, |s, _| {
                        s.ai.confirm_delete = false
                    }))
            }
            controls = controls.child(label(
                format!(
                    "{} · {} voices",
                    if a.enabled { "Enabled" } else { "Disabled" },
                    a.catalog.voices.len()
                ),
                k,
            ));
            controls = controls.child(label(
                "Request caps include queued and uncertain submissions. Zero means unlimited.",
                k,
            ));
            controls = controls.child(
                buttons()
                    .child(label("Account cap", k).grow(1.).min_w(0.))
                    .child(
                        TextInput::new(&ai.limit)
                            .width(Some(100.))
                            .label("Account cap")
                            .on_edit(|s: &mut Studio| &mut s.ai.limit)
                            .build(k)
                            .key("ai-limit"),
                    ),
            );
            controls = controls.child(
                buttons()
                    .child(label("Cap per project", k).grow(1.).min_w(0.))
                    .child(
                        TextInput::new(&ai.project_limit)
                            .width(Some(100.))
                            .label("Cap per project")
                            .on_edit(|s: &mut Studio| &mut s.ai.project_limit)
                            .build(k)
                            .key("ai-project-limit"),
                    )
                    .child(btn("ai-save-limit", "Save", k, |s, _| {
                        let id = s.ai.account.clone();
                        let values = (
                            s.ai.limit.text.trim().parse::<u32>(),
                            s.ai.project_limit.text.trim().parse::<u32>(),
                        );
                        s.ai.config(|c| {
                            let (Ok(account), Ok(project)) = values else {
                                return Err("Use whole numbers for both caps.".into());
                            };
                            c.accounts
                                .iter_mut()
                                .find(|a| a.id == id)
                                .ok_or("Unknown account")?
                                .request_limit = account;
                            c.project_limit = project;
                            Ok(())
                        })
                    })),
            );
            for task in Task::ALL {
                let count = a.catalog.offers.iter().filter(|o| o.task == task).count();
                if count == 0 {
                    continue;
                }
                controls = controls.child(
                    buttons()
                        .child(
                            label(format!("{} · {count} models", task.title()), k)
                                .grow(1.)
                                .min_w(0.),
                        )
                        .child(workspace::toggle(
                            format!("ai-task-{task:?}"),
                            task.title(),
                            !a.disabled.contains(&task),
                            k,
                            move |s| {
                                let id = s.ai.account.clone();
                                s.ai.config(|c| {
                                    let a = c
                                        .accounts
                                        .iter_mut()
                                        .find(|a| a.id == id)
                                        .ok_or("Select an account")?;
                                    if !a.disabled.remove(&task) {
                                        a.disabled.insert(task);
                                    }
                                    Ok(())
                                })
                            },
                        )),
                )
            }
        }
        rows.push(group("Access and limits", vec![controls], k))
    }
    rows
}
fn defaults(s: &Studio, d: &Data, project: &str, k: &Kit) -> El {
    let ai = &s.ai;
    let task = ai.task;
    let options = Task::ALL
        .iter()
        .map(|t| (t.title().into(), t.title().into()))
        .collect();
    let mut body = card_body()
        .child(select(
            "ai-type",
            "Task",
            options,
            task.title(),
            k,
            |s, v| {
                if let Some(task) = Task::ALL.into_iter().find(|t| t.title() == v) {
                    s.ai.task = task;
                    s.ai.model.clear();
                    s.ai.voice.clear()
                }
            },
        ))
        .child(accounts(s, d, k, true));
    if let Some(a) = ai.account() {
        let mut models = vec![(String::new(), "Auto".into())];
        models.extend(
            a.catalog
                .offers
                .iter()
                .filter(|o| o.task == task)
                .map(|o| (o.model.clone(), o.model.clone())),
        );
        if models.len() == 1 || !a.enabled || a.disabled.contains(&task) {
            body = body.child(
                label("This task is unavailable on the selected account.", k).color(k.c.danger.fg),
            );
        } else {
            body = body.child(select("ai-model", "Model", models, &ai.model, k, |s, v| {
                s.ai.model = v.to_owned()
            }));
        }
    }
    let mut defaults = buttons();
    for (scope, title) in [(false, "Set app default"), (true, "Set project default")] {
        defaults = defaults.child(btn(
            if scope {
                "ai-local-default"
            } else {
                "ai-default"
            },
            title,
            k,
            move |s, _| {
                let Ok(project) = s.ai_project() else { return };
                let target = Target {
                    provider: String::new(),
                    connection: s.ai.account.clone(),
                    model: s.ai.model.clone(),
                };
                s.ai.config(move |c| {
                    if !target.connection.is_empty()
                        && !c.account(&target.connection).is_some_and(|a| {
                            a.enabled
                                && !a.disabled.contains(&task)
                                && a.catalog.offers.iter().any(|o| {
                                    o.task == task
                                        && (target.model.is_empty() || o.model == target.model)
                                })
                        })
                    {
                        return Err("Choose a compatible account.".into());
                    }
                    let map = if scope {
                        c.projects.entry(project).or_default()
                    } else {
                        &mut c.defaults
                    };
                    if target.connection.is_empty() {
                        map.remove(&task);
                    } else {
                        map.insert(task, target);
                    }
                    Ok(())
                })
            },
        ))
    }
    body = body.child(defaults);
    let pref = d
        .config
        .projects
        .get(project)
        .and_then(|m| m.get(&task))
        .or_else(|| d.config.defaults.get(&task));
    let desc = if let Some(t) = pref {
        format!(
            "Default · {} / {}",
            d.config
                .account(&t.connection)
                .map_or("Unavailable", |a| a.label.as_str()),
            if t.model.is_empty() { "Auto" } else { &t.model }
        )
    } else {
        "Auto uses the first compatible model. Set Auto as default to clear a preference.".into()
    };
    body = body.child(label(desc, k));
    if matches!(task, Task::Speech | Task::Dialogue) {
        let mut voices: Vec<_> = d
            .config
            .characters
            .iter()
            .filter(|(_, b)| ai.account.is_empty() || b.connection == ai.account)
            .map(|(alias, _)| (format!("@{alias}"), format!("@{alias}")))
            .collect();
        if let Some(a) = ai.account() {
            voices.extend(
                a.catalog
                    .voices
                    .iter()
                    .map(|(id, name)| (id.clone(), format!("{name} · {id}"))),
            );
        }
        body = body.child(select(
            "ai-voice",
            "Voice or character",
            voices,
            &ai.voice,
            k,
            |s, v| s.ai.voice = v.into(),
        ));
        if ai.account.is_empty() {
            body = body.child(label(
                "Choose an account to see its voices, or select a pinned character.",
                k,
            ))
        }
        if !ai.voice.is_empty() {
            body = body.child(label(format!("Voice ID · {}", ai.voice), k));
            if !ai.voice.starts_with('@') {
                body = body.child(
                    buttons()
                        .child(
                            TextInput::new(&ai.alias)
                                .width(None)
                                .label("Character")
                                .placeholder("Character name")
                                .on_edit(|s: &mut Studio| &mut s.ai.alias)
                                .build(k)
                                .key("ai-alias")
                                .grow(1.)
                                .min_w(0.),
                        )
                        .child(btn("ai-pin", "Pin voice", k, |s, _| {
                            let name = s.ai.alias.text.trim().to_owned();
                            let binding = Binding {
                                connection: s.ai.account.clone(),
                                voice: s.ai.voice.clone(),
                            };
                            s.ai.config(|c| {
                                if name.is_empty()
                                    || name.contains(['@', ':', '\n'])
                                    || name.len() > 64
                                {
                                    return Err("Choose a short character name.".into());
                                }
                                if c.characters.contains_key(&name) {
                                    return Err("Name already pinned. Unpin it first.".into());
                                }
                                c.characters.insert(name, binding);
                                Ok(())
                            })
                        })),
                );
            } else {
                body = body.child(btn("ai-unpin", "Unpin character", k, |s, _| {
                    let name = s.ai.voice.trim_start_matches('@').to_owned();
                    s.ai.config(|c| {
                        c.characters.remove(&name);
                        Ok(())
                    });
                    s.ai.voice.clear();
                }));
            }
        }
    }
    anchor(
        s,
        "Agent defaults",
        group("Agent defaults", vec![body], k),
        k,
    )
}
