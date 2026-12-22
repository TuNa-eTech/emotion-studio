use super::*;
use crate::{ai::providers::ALL, services::vault::PRIMARY};
use emotion_ai_core::{Binding, Target, Task};
use emotion_ai_runtime::{Data, Job, State};
use rune_kit::{TextArea, TextInput};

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
    select("ai-account", "Account", list, &s.ai.account, k, |s, v| {
        s.ai.select(v.into())
    })
}
fn tabs(s: &Studio, k: &Kit) -> El {
    let mut bar = buttons();
    for (i, title) in ["Connections", "Generate", "Plans"].into_iter().enumerate() {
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
                t.scroll_to_y("settings-Providers", 0.);
            })
            .build(k)
            .key(format!("ai-tab-{i}"));
        bar = bar.child(b)
    }
    bar
}
pub fn content(s: &Studio, k: &Kit) -> Vec<El> {
    let mut rows = vec![tabs(s, k)];
    if !s.ai.message.is_empty() {
        rows.push(
            label(&s.ai.message, k)
                .key("ai-status")
                .color(k.c.icon_accent),
        )
    }
    let Some(d) = s.ai.data() else { return rows };
    let project = s.projects.trust_key.as_deref().unwrap_or("");
    match s.ai.tab {
        1 => rows.extend(generate(s, d, project, k)),
        2 => rows.extend(plans(s, d, project, k)),
        _ => rows.extend(connections(s, d, project, k)),
    }
    rows
}
fn connections(s: &Studio, d: &Data, project: &str, k: &Kit) -> Vec<El> {
    let ai = &s.ai;
    let providers = ALL
        .iter()
        .map(|a| (a.id().into(), a.title().into()))
        .collect();
    let form = card_body()
        .child(select(
            "ai-provider",
            "Provider",
            providers,
            &ai.provider,
            k,
            |s, v| {
                s.ai.provider = v.into();
                s.wipe_secret()
            },
        ))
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
                        "Encrypted on this Mac. Connect checks the model catalog.",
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
    let mut rows = vec![anchor(
        s,
        "Connections",
        group("Add account", vec![form], k),
        k,
    )];
    if d.config.accounts.is_empty() {
        rows.push(note(
            "Your existing ElevenLabs key appears here when connected in Voice & API keys.",
            k,
        ));
    } else {
        let mut controls = card_body().child(accounts(s, d, k, false));
        if let Some(a) = ai.account() {
            let mut actions = buttons();
            if a.id == PRIMARY {
                actions = actions.child(btn("ai-primary", "Voice settings…", k, |s, t| {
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
            let (count, used) = d.counts(&a.id, project);
            controls = controls.child(label(
                format!(
                    "{} · {} voices · {count} requests on this account · {used} in this project",
                    if a.enabled { "Enabled" } else { "Disabled" },
                    a.catalog.voices.len()
                ),
                k,
            ));
            let mut totals = std::collections::BTreeMap::<&str, u64>::new();
            for output in d
                .jobs
                .iter()
                .filter(|j| j.connection() == a.id && j.reused.is_none())
                .filter_map(|j| j.output.as_ref())
            {
                for (unit, n) in &output.usage {
                    *totals.entry(unit).or_default() += n
                }
            }
            for (unit, n) in totals {
                controls = controls.child(label(format!("{n} {unit} reported"), k))
            }
            controls=controls.child(label("Request caps include queued and uncertain submissions. Zero means unlimited. These caps apply to AI plans only.",k));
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
        rows.push(group("Access and usage", vec![controls], k))
    }
    rows
}
fn generate(s: &Studio, d: &Data, project: &str, k: &Kit) -> Vec<El> {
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
                    s.ai.timing = false
                }
            },
        ))
        .child(accounts(s, d, k, true));
    if d.config.accounts.is_empty() {
        body = body.child(btn(
            "ai-connect-first",
            "Connect an account…",
            k,
            |s, t| s.ai_settings(0, t),
        ));
    }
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
        body = body.child(
            buttons()
                .child(label("Require timed captions", k).min_w(0.).grow(1.))
                .child(workspace::toggle(
                    "ai-timing",
                    "Require timing",
                    ai.timing,
                    k,
                    |s| s.ai.timing = !s.ai.timing,
                )),
        );
    }
    if task.input_audio() {
        let assets = s
            .history
            .project()
            .assets
            .iter()
            .filter(|a| matches!(a.media, emotion_project::Media::Audio { .. }))
            .map(|a| (a.id.clone(), a.name.clone()))
            .collect();
        body = body.child(select(
            "ai-source",
            "Upload audio · up to 12 MB",
            assets,
            &ai.asset,
            k,
            |s, v| s.ai.asset = v.into(),
        ));
    }
    if matches!(task, Task::Sound | Task::Music) {
        body = body.child(
            buttons()
                .child(label("Duration (ms)", k).min_w(0.).grow(1.))
                .child(
                    TextInput::new(&ai.duration)
                        .width(Some(120.))
                        .label("Milliseconds")
                        .on_edit(|s: &mut Studio| &mut s.ai.duration)
                        .build(k)
                        .key("ai-duration"),
                ),
        );
    }
    if task != Task::Transcribe {
        body = body
            .child(label(
                match task {
                    Task::Dialogue => {
                        "One turn per line, e.g. @Lan: Hello! Use voice IDs or pinned names."
                    }
                    Task::Align => "Exact transcript",
                    Task::Speech => "Exact words to speak",
                    _ => "Prompt",
                },
                k,
            ))
            .child(
                TextArea::new(&ai.text)
                    .auto_grow(3, 10)
                    .on_edit(|s: &mut Studio| &mut s.ai.text)
                    .build(k)
                    .key("ai-text")
                    .w_full(),
            );
    }
    body = body.child(
        buttons()
            .child(label("Always generate a new result", k).min_w(0.).grow(1.))
            .child(workspace::toggle(
                "ai-fresh",
                "Generate new",
                ai.fresh,
                k,
                |s| s.ai.fresh = !s.ai.fresh,
            )),
    );
    body = body.child(
        buttons()
            .child(
                label("Start at playhead · review before sending", k)
                    .min_w(0.)
                    .grow(1.),
            )
            .child(primary("ai-draft", "Review plan", k, Studio::draft_ai)),
    );
    vec![anchor(
        s,
        "Generate",
        group("Create media", vec![body], k),
        k,
    )]
}

fn approve(s: &mut Studio, plan: u64, one: Option<u64>) {
    let result = s
        .ai_project()
        .and_then(|project| s.ai.change(|d| d.approve(&project, plan, one)));
    s.ai.message = result
        .err()
        .unwrap_or("Approved · sending only the listed requests.".into())
}
fn job_card(s: &Studio, d: &Data, j: &Job, k: &Kit) -> El {
    let req = &j.request;
    let id = j.id;
    let plan = j.plan;
    let target = &req.target;
    let a = d.config.account(j.connection());
    let mut body = card_body()
        .key(format!("ai-step-{id}"))
        .child(
            text(format!("{}  ·  {:?}", req.capability.title(), j.state))
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(label(
            format!(
                "#{id} · {} · {} · {}",
                target.provider,
                a.map_or("Disconnected", |a| a.label.as_str()),
                target.model
            ),
            k,
        ))
        .child(label(
            format!(
                "{} · {} ms{}",
                req.estimate(),
                req.at_ms,
                req.after.map_or(String::new(), |n| format!(
                    " after step #{}",
                    plan + n as u64
                ))
            ),
            k,
        ));
    if !j.source.is_empty() {
        body = body
            .child(label(format!("Upload full recording · {}", j.source), k).color(k.c.icon_accent))
    }
    let voice = |v: &str| {
        format!(
            "{} ({v})",
            a.and_then(|a| a.catalog.voices.get(v))
                .map_or("Voice", String::as_str)
        )
    };
    if !req.input.voice.is_empty() {
        body = body.child(label(voice(&req.input.voice), k))
    }
    for turn in &req.input.turns {
        body = body.child(label(format!("{} · {}", voice(&turn.voice), turn.text), k));
    }
    if !req.input.text.is_empty() {
        body = body.child(label(&req.input.text, k).color(k.c.text_base))
    }
    if req.input.timing {
        body = body.child(label("Timed captions requested", k))
    }
    if !j.reason.is_empty() {
        body = body.child(label(&j.reason, k).color(k.c.danger.fg))
    }
    if j.state == State::Review {
        if !req.fresh
            && let Some(prev) = d.jobs.iter().rev().find(|job| {
                job.project == j.project
                    && job.fingerprint == j.fingerprint
                    && job.state == State::Ready
                    && job
                        .output
                        .as_ref()
                        .is_some_and(|o| o.file.is_empty() || s.ai.output_path(o).is_ok())
            })
        {
            let old = prev.id;
            body = body.child(btn(
                &format!("ai-reuse-{id}"),
                &format!("Reuse result #{old} · no request"),
                k,
                move |s, _| {
                    let r = s.ai_project().and_then(|p| s.ai.reuse(&p, id, old));
                    s.ai.message = r.err().unwrap_or("Reused local result.".into());
                },
            ))
        }
        body = body.child(label("1 request · exact cost unknown. May use credits.", k));
    }
    if matches!(j.state, State::Review | State::Queued) {
        body = body.child(
            buttons()
                .child(btn(&format!("ai-cancel-{id}"), "Cancel", k, move |s, _| {
                    let result = s
                        .ai_project()
                        .and_then(|project| s.ai.change(|d| d.cancel(&project, id)));
                    s.ai.message = result
                        .err()
                        .unwrap_or("Cancelled before submission.".into());
                }))
                .children((j.state == State::Review).then(|| {
                    primary(&format!("ai-approve-{id}"), "Allow once", k, move |s, _| {
                        approve(s, plan, Some(id))
                    })
                    .disabled(rune::is_headless())
                })),
        );
    }
    if let Some(out) = &j.output {
        if let Some(old) = j.reused {
            body = body.child(label(format!("Reused #{old}"), k))
        }
        if !out.text.is_empty() {
            body = body.child(label(&out.text, k))
        }
        if !out.request_id.is_empty() {
            body = body.child(label(format!("Request {}", out.request_id), k))
        }
        for (unit, n) in &out.usage {
            body = body.child(label(format!("{n} {unit}"), k))
        }
        if !out.captions.is_empty() {
            body = body.child(label("Timed captions available", k))
        }
        if !out.file.is_empty() && s.ai.output_path(out).is_err() {
            body = body.child(label("The local result file is missing.", k).color(k.c.danger.fg));
        } else if let Ok(path) = s.ai.output_path(out) {
            body = body.child(
                buttons()
                    .child(
                        label(
                            format!("{} · {:.2} s", out.file, out.duration_ms as f64 / 1000.),
                            k,
                        )
                        .grow(1.)
                        .min_w(0.),
                    )
                    .child(btn(
                        &format!("ai-open-{id}"),
                        "Open result",
                        k,
                        move |s, tx| s.show_export(&path, false, tx),
                    )),
            );
        }
    }
    body
}
fn plans(s: &Studio, d: &Data, project: &str, k: &Kit) -> Vec<El> {
    let mut choices = vec![];
    for j in d
        .jobs
        .iter()
        .rev()
        .filter(|j| j.project == project && j.plan == j.id)
    {
        choices.push((
            j.plan.to_string(),
            format!("Plan {} · {}", j.plan, j.request.capability.title()),
        ));
    }
    let Some(first) = choices.first() else {
        return vec![note(
            "Your agent’s proposals and generated media will appear here.",
            k,
        )];
    };
    let plan =
        s.ai.focus_plan
            .filter(|p| d.job(*p).is_some_and(|j| j.project == project))
            .unwrap_or_else(|| first.0.parse().unwrap());
    let picker = select(
        "ai-plan",
        "Project history",
        choices,
        &plan.to_string(),
        k,
        |s, v| {
            s.ai.focus_plan = v.parse().ok();
            s.ai.message.clear()
        },
    );
    let jobs: Vec<_> = d
        .jobs
        .iter()
        .filter(|j| j.project == project && j.plan == plan)
        .collect();
    let waiting = jobs.iter().filter(|j| j.state == State::Review).count();
    let mut rows = vec![
        anchor(s, "Plans", picker, k),
        group(
            "Generation plan",
            jobs.iter().map(|j| job_card(s, d, j, k)).collect(),
            k,
        ),
    ];
    if waiting > 1 {
        rows.push(note(
            "Approve only the pending steps shown above. Charges may apply even if interrupted.",
            k,
        ));
        rows.push(
            primary(
                "ai-batch",
                &format!("Approve {waiting} requests"),
                k,
                move |s, _| approve(s, plan, None),
            )
            .disabled(rune::is_headless()),
        );
    }
    if waiting == 0
        && !jobs.iter().any(|j| j.active())
        && jobs.iter().any(|j| {
            j.output
                .as_ref()
                .is_some_and(|o| !o.file.is_empty() || !o.captions.is_empty())
        })
    {
        let media = jobs
            .iter()
            .any(|j| j.output.as_ref().is_some_and(|o| !o.file.is_empty()));
        let locked = s.chat.is_working() || s.media.importer.waiting > 0;
        let mut ends = std::collections::BTreeMap::new();
        let mut preview = Vec::new();
        for j in &jobs {
            let Some(out) = &j.output else { continue };
            let base = j
                .request
                .after
                .and_then(|i| ends.get(&(plan + i as u64)).copied())
                .unwrap_or(0u32);
            let start = base.saturating_add(j.request.at_ms);
            let end = start.saturating_add(out.duration_ms);
            ends.insert(j.id, end);
            if !out.file.is_empty() || !out.captions.is_empty() {
                let name = if out.file.is_empty() {
                    "Captions"
                } else {
                    &out.file
                };
                preview.push(label(
                    format!("{} · start {:.3} s", name, f64::from(start) / 1000.),
                    k,
                ));
            }
        }
        rows.push(group(
            "Timeline preview",
            vec![card_body().children(preview)],
            k,
        ));
        let message = if locked {
            "Wait for the agent or import to finish."
        } else {
            "Use completed steps only. Timeline placement includes timed captions and can be undone."
        };
        rows.push(label(message, k));
        rows.push(
            buttons()
                .children(media.then(|| {
                    btn("ai-add", "Add to Media", k, move |s, _| {
                        let result = s.use_ai(plan, false);
                        s.ai.message = result.err().unwrap_or("Sent to Media importer.".into())
                    })
                    .disabled(locked)
                }))
                .child(
                    primary("ai-apply", "Apply to Timeline", k, move |s, _| {
                        let result = s.use_ai(plan, true);
                        s.ai.message = result.err().unwrap_or("Timeline import requested.".into())
                    })
                    .disabled(locked),
                ),
        );
    }
    rows
}
