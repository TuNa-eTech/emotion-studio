//! Creative DNA workspace. Tabs share the same state as the split view.
mod form;
mod inspect;
mod library;
mod review;

use super::{
    brand::accent,
    card, dna_chat, icons,
    page::{heading, muted, small, tile, title},
};
use crate::{
    dna::{Form, Tab, condition_text},
    studio::Studio,
};
use emotion_library::dna::{Pin, Profile, Rule, resolve};
use rune::{El, PopupItem, PopupMenu, ScrollSpec, TextEdit, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextArea, TextInput};

fn bar() -> El {
    row().w_full().center_y().gap(7.)
}
fn section(k: &Kit) -> El {
    tile(k).w_full().padding(14.).gap(10.)
}
fn action(
    key: impl Into<String>,
    name: impl Into<String>,
    k: &Kit,
    f: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let glyph = match key.as_str() {
        "dna-list" => Some(&icons::LEFT),
        "dna-start" => Some(&icons::CHAT),
        "dna-capture" => Some(&icons::DEMO),
        "dna-details" => Some(&icons::PENCIL),
        "dna-add-group" | "dna-add-source" => Some(&icons::PLUS),
        "dna-copy" => Some(&icons::COPY),
        "dna-toggle-archive" => Some(&icons::ARCHIVE),
        "dna-delete" => Some(&icons::TRASH),
        _ => None,
    };
    let mut btn = Button::new(name.into()).control_size(ControlSize::Large);
    if let Some(g) = glyph {
        btn = btn.icon(g)
    }
    let variant = if key == "dna-do-delete" {
        ButtonVariant::Danger
    } else if key.starts_with("delete-")
        || key.starts_with("dna-drop-")
        || key.starts_with("lock-")
        || key.starts_with("enable-")
        || key.starts_with("dna-collapse")
        || key.starts_with("dna-case-remove-")
        || matches!(key.as_str(), "dna-list" | "dna-delete" | "dna-cancel")
    {
        ButtonVariant::GhostMuted
    } else {
        ButtonVariant::Outline
    };
    btn.variant(variant).on_press(f).build(k).key(key)
}
fn primary(key: &str, name: &str, k: &Kit, f: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    let mut btn = Button::new(name.to_owned()).control_size(ControlSize::Large);
    if key == "new-dna" {
        btn = btn.icon(&icons::PLUS)
    }
    accent(btn, k).on_press(f).build(k).key(key.to_string())
}
fn separator(k: &Kit) -> El {
    el().w_full().h(1.).fill(k.c.border_muted).a11y_hidden()
}
fn column() -> El {
    col().min_w(0.).grow(1.).gap(5.)
}
fn label(name: impl Into<String>, k: &Kit) -> El {
    text(name.into())
        .color(k.c.text_base)
        .font(k.ty.ui_medium)
        .wrap()
}
fn lines() -> El {
    col().w_full().gap(12.)
}
fn scroll(key: impl Into<String>) -> El {
    lines()
        .key(key.into())
        .grow(1.)
        .min_h(0.)
        .pb(20.)
        .scroll(ScrollSpec::default())
}
fn message(s: &Studio, k: &Kit) -> Option<El> {
    s.dna.error.as_ref().map(|e| {
        bar()
            .role("alert")
            .child(muted(e, k).grow(1.).min_w(0.).color(k.c.danger.fg))
            .child(action("dna-dismiss", "Dismiss", k, |s, _| {
                s.dna.error = None
            }))
    })
}

pub fn view(s: &Studio, width: f32, k: &Kit) -> El {
    let room = (width - 44.).min(1140.);
    let page = card("page", k)
        .label("Creative DNA")
        .w(width)
        .h_full()
        .px((width - room) / 2.)
        .py(18.)
        .gap(12.);
    let d = &s.dna;
    if let Some(form) = &d.form {
        return page.children(message(s, k)).child(form::edit(s, form, k));
    }
    let Some(p) = &d.current else {
        return page.child(library::library(s, k));
    };
    let wide = room >= 990. && d.tab == Tab::Rules;
    let head = bar()
        .child(action("dna-list", "Library", k, |s, _| s.dna_list()))
        .child(
            text(&p.name)
                .font(title(k))
                .color(k.c.text_base)
                .truncate()
                .grow(1.)
                .min_w(0.)
                .help(&p.name),
        )
        .child(small(
            if p.archived {
                "Archived".into()
            } else if p.revision == 0 {
                "Draft".into()
            } else {
                format!("Draft from v{}", p.revision)
            },
            k,
        ))
        .child(
            action("dna-use", "Use in project", k, |s, _| {
                if let Some(p) = &s.dna.current {
                    s.use_dna_in_editor(Pin {
                        id: p.id.clone(),
                        revision: p.revision,
                    });
                }
            })
            .disabled(p.revision == 0 || p.archived || d.confirm.is_some())
            .help("Attach the last saved version, excluding draft changes"),
        )
        .child(
            primary("dna-publish", "Save version", k, |s, _| s.dna_publish())
                .disabled(d.confirm.is_some() || d.proposal.is_some() || p.archived),
        );
    let page = page.child(head).children(message(s, k));

    let tabs = [
        (Tab::Rules, "Rules"),
        (Tab::Chat, "Chat"),
        (Tab::Try, "Try a brief"),
        (Tab::References, "Sources"),
        (Tab::History, "Manage & history"),
        (Tab::Review, "Review"),
    ];
    let mut tabbar = bar();
    for (tab, title) in tabs {
        let active = d.tab == tab;
        let mut name = title.to_owned();
        if tab == Tab::Review && d.proposal.is_some() {
            name.push_str(" (1)")
        }
        tabbar = tabbar.child(
            Button::new(name)
                .pressed(active)
                .control_size(ControlSize::Large)
                .variant(if active {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Ghost
                })
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.dna.tab = tab;
                    s.dna.confirm = None;
                    s.dna.notice = None;
                    if tab == Tab::Chat {
                        tx.focus("dna-message", false)
                    }
                })
                .build(k)
                .key(format!("dna-tab-{tab:?}")),
        );
    }
    let page = page.child(tabbar).child(separator(k)).children(
        d.notice
            .as_ref()
            .filter(|_| d.tab != Tab::Rules)
            .map(|note| muted(note, k).role("status")),
    );

    if wide {
        let chat_width = (room * 0.40).clamp(390., 490.);
        let chat = scroll("dna-conversation").child(
            section(k)
                .child(heading("Style assistant", k))
                .child(dna_chat::view(s, chat_width - 30., k)),
        );
        return page.child(
            row()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .gap(16.)
                .child(
                    scroll("dna-rules")
                        .w(room - chat_width - 16.)
                        .child(rules(s, p, k)),
                )
                .child(chat.w(chat_width)),
        );
    }
    let content = match d.tab {
        Tab::Rules => rules(s, p, k),
        Tab::Chat => dna_chat::view(s, room, k),
        Tab::Try => trials(s, p, k),
        Tab::References => inspect::view(s, p, k),
        Tab::History => review::history(s, p, k),
        Tab::Review => review::view(s, k),
    };
    page.child(scroll(format!("dna-content-{:?}", d.tab)).child(content))
}

fn group_menu(i: usize, k: &Kit) -> El {
    let anchor = format!("dna-manage-group-{i}");
    action(anchor.clone(), "Manage", k, move |_, tx| {
        let mut items = vec![PopupItem::new("rename", "Rename group")];
        if i > 0 {
            items.push(PopupItem::new("up", "Move group up"));
            items.push(PopupItem::new("merge", "Merge into previous group"));
        }
        items.push(PopupItem::new("remove", "Remove group…"));
        tx.popup_menu(
            PopupMenu::new().items(items),
            anchor.as_str(),
            move |s: &mut Studio, choice, tx| {
                let Some(p) = &s.dna.current else { return };
                if i >= p.groups.len() {
                    return;
                }
                match choice {
                    Some("rename") => {
                        s.dna_form(Form::Group(Some(i)));
                        tx.focus("dna-field-0", false)
                    }
                    Some("up") if i > 0 => s.dna_update(|p| p.groups.swap(i, i - 1)),
                    Some(operation @ ("merge" | "remove")) => {
                        let before = p.clone();
                        let mut after = before.clone();
                        let source = after.groups.remove(i);
                        let reason = if operation == "merge" && i > 0 {
                            after.groups[i - 1].rules.extend(source.rules);
                            "Merge both groups and keep all their rules?"
                        } else {
                            "Remove group and its rules?"
                        };
                        s.dna_propose(crate::dna::Proposal {
                            before,
                            after,
                            variant: false,
                            reason: reason.into(),
                        })
                    }
                    _ => (),
                }
            },
        )
    })
    .help("Rename, move, merge or remove this group")
}

fn rules(s: &Studio, p: &Profile, k: &Kit) -> El {
    let mut out = lines().child(
        bar()
            .child(action("dna-details", "Edit details", k, |s, _| {
                s.dna_form(Form::Details)
            }))
            .child(action("dna-add-group", "Add group", k, |s, _| {
                s.dna_form(Form::Group(None))
            }))
            .children(
                s.dna
                    .notice
                    .as_ref()
                    .map(|msg| small(msg, k).wrap().grow(1.).min_w(0.)),
            ),
    );
    if !p.description.is_empty() || !p.language.is_empty() || !p.tags.is_empty() {
        out = out.child(muted(
            format!("{}  {}  {}", p.description, p.language, p.tags.join(" · ")),
            k,
        ));
    }
    if p.groups.is_empty() {
        return out.child(section(k).child(heading("What makes this style yours?",k))
           .child(muted("Add a group for anything you care about, from camera movement to a signature sign-off. Or ask Chat to suggest rules.",k))
           .child(bar().child(action("dna-reference-start","Learn from a project or video",k,|s,_|s.dna.tab=Tab::References))));
    }
    for (i, g) in p.groups.iter().enumerate() {
        let collapsed = s.dna.collapsed.contains(&g.id);
        let mut group = section(k).key(format!("dna-group-{i}")).child(
            bar()
                .child(action(
                    format!("dna-collapse-{i}"),
                    if collapsed { "Show" } else { "Hide" },
                    k,
                    move |s, _| {
                        let Some(g) = s.dna.current.as_ref().and_then(|p| p.groups.get(i)) else {
                            return;
                        };
                        if !s.dna.collapsed.remove(&g.id) {
                            s.dna.collapsed.insert(g.id.clone());
                        }
                    },
                ))
                .child(label(&g.name, k).grow(1.).min_w(0.))
                .child(small(
                    format!(
                        "{} enabled / {}",
                        g.rules.iter().filter(|r| r.enabled).count(),
                        g.rules.len()
                    ),
                    k,
                ))
                .child(action(
                    format!("dna-add-{i}"),
                    "Add rule",
                    k,
                    move |s, t| {
                        if let Some(g) = s.dna.current.as_ref().and_then(|p| p.groups.get(i)) {
                            s.dna.collapsed.remove(&g.id);
                            s.dna_form(Form::Rule(i, None));
                            t.focus("dna-field-0", false)
                        }
                    },
                ))
                .child(group_menu(i, k)),
        );
        if collapsed {
            out = out.child(group);
            continue;
        }
        if g.rules.is_empty() {
            group = group.child(muted(
                "Add a rule or ask Chat to suggest one for this group.",
                k,
            ));
        }
        for (j, r) in g.rules.iter().enumerate() {
            group = group.child(separator(k));
            group = group.child(rule(r, k));
            let mut controls = bar()
                .child(
                    action(format!("edit-{i}-{j}"), "Edit", k, move |s, _| {
                        s.dna_form(Form::Rule(i, Some(j)))
                    })
                    .disabled(r.locked),
                )
                .child(
                    action(
                        format!("enable-{i}-{j}"),
                        if r.enabled { "Disable" } else { "Enable" },
                        k,
                        move |s, _| {
                            s.dna_update(|p| {
                                let r = &mut p.groups[i].rules[j];
                                r.enabled = !r.enabled
                            })
                        },
                    )
                    .disabled(r.locked),
                )
                .child(action(
                    format!("lock-{i}-{j}"),
                    if r.locked { "Unlock" } else { "Lock" },
                    k,
                    move |s, _| {
                        s.dna_update(|p| {
                            let r = &mut p.groups[i].rules[j];
                            r.locked = !r.locked
                        })
                    },
                ))
                .child(
                    action(format!("delete-{i}-{j}"), "Remove", k, move |s, _| {
                        let before = s.dna.current.clone().unwrap();
                        let mut after = before.clone();
                        after.groups[i].rules.remove(j);
                        s.dna_propose(crate::dna::Proposal {
                            before,
                            after,
                            variant: false,
                            reason: "Remove rule?".into(),
                        })
                    })
                    .disabled(r.locked),
                );
            if j > 0 {
                controls = controls
                    .child(action(
                        format!("split-{i}-{j}"),
                        "Split here",
                        k,
                        move |s, _| {
                            let Some(before) = s.dna.current.clone() else {
                                return;
                            };
                            let mut after = before.clone();
                            let rules = after.groups[i].rules.split_off(j);
                            after.groups.insert(
                                i + 1,
                                emotion_library::dna::Group {
                                    id: emotion_library::dna::uid(),
                                    name: "New group".into(),
                                    rules,
                                },
                            );
                            s.dna_propose(crate::dna::Proposal {
                                before,
                                after,
                                variant: false,
                                reason: "Move this rule and the following rules into a new group?"
                                    .into(),
                            });
                        },
                    ))
                    .child(action(format!("up-{i}-{j}"), "Move up", k, move |s, _| {
                        s.dna_update(|p| p.groups[i].rules.swap(j, j - 1))
                    }));
            }
            group = group.child(controls);
        }
        out = out.child(group)
    }
    out
}
fn rule(r: &Rule, k: &Kit) -> El {
    let priority = match r.priority.as_str() {
        "must" => "Must",
        "avoid" => "Avoid",
        _ => "Prefer",
    };
    let mut details = vec![];
    if !r.enabled {
        details.push("Disabled".into())
    }
    if r.locked {
        details.push("Locked".into())
    }
    details.extend(r.when.iter().map(condition_text));
    if !r.key.is_empty() {
        details.push(format!("{}={}", r.key, r.value))
    }
    col()
        .w_full()
        .gap(4.)
        .child(label(&r.instruction, k))
        .child(
            bar()
                .child(small(priority, k).color(if r.priority == "avoid" {
                    k.c.danger.fg
                } else {
                    k.c.icon_accent
                }))
                .children(
                    (!details.is_empty()).then(|| muted(details.join(" · "), k).grow(1.).min_w(0.)),
                ),
        )
        .children((!r.example.is_empty()).then(|| muted(format!("Example · {}", r.example), k)))
        .children((!r.source.is_empty()).then(|| small(&r.source, k).wrap()))
}

fn trials(s: &Studio, p: &Profile, k: &Kit) -> El {
    let mut out=lines().child(heading("Try a brief",k))
        .child(muted("One case per line. Separate labels with commas. The first case supplies context for Chat and project checks.",k))
        .child(TextArea::new(&s.dna.trial).auto_grow(2,6).width(None).label("Trial context").placeholder("dish=sauce, aspect=9:16\ndish=bread, aspect=16:9")
              .on_edit(|s:&mut Studio|&mut s.dna.trial).build(k).key("dna-trials"))
        .child(bar().child(primary("dna-test","Try",k,|s,_|s.dna_try(false)))
              .child(action("dna-save-test","Save cases",k,|s,_|s.dna_try(true)).disabled(s.dna.trial.text.trim().is_empty()))
              .children((!p.briefs.is_empty()).then(||action("dna-retest","Run saved cases",k,|s,_|{
                  s.dna.trial=TextEdit::new(s.dna.current.as_ref().unwrap().briefs.join("\n"));s.dna_try(false);
              }))));
    if s.dna
        .profiles
        .iter()
        .any(|v| !v.archived && v.base.as_ref().is_some_and(|b| b.id == p.id))
    {
        out = out.child(
            bar()
                .child(action(
                    "dna-compare-variants",
                    "Compare variant drafts",
                    k,
                    |s, _| s.compare_dna_variants(),
                ))
                .children((!s.dna.comparisons.is_empty()).then(|| {
                    action("dna-stop-comparing", "Only this DNA", k, |s, _| {
                        s.dna.comparisons.clear()
                    })
                })),
        );
    }
    if !s.dna.trials.is_empty() && s.dna.trial.text.trim() != s.dna.last_trial {
        out = out.child(
            muted(
                "Showing the last run. Choose Try to update the results and Chat context.",
                k,
            )
            .key("dna-last-run")
            .role("status"),
        );
    }
    for ctx in &s.dna.trials {
        for style in std::iter::once(p).chain(&s.dna.comparisons) {
            let result = resolve(style, ctx);
            let name = ctx
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(" · ");
            out = out.child(
                section(k)
                    .child(label(
                        format!("{} · {} matched · {name}", style.name, result.matched.len()),
                        k,
                    ))
                    .children(
                        result
                            .conflicts
                            .into_iter()
                            .map(|e| muted(e, k).color(k.c.danger.fg)),
                    )
                    .children(
                        result
                            .matched
                            .iter()
                            .map(|r| muted(format!("Applies · {}", r.instruction), k)),
                    )
                    .children(result.missing.into_iter().map(|e| muted(e, k)))
                    .children(
                        result
                            .skipped
                            .into_iter()
                            .map(|e| muted(format!("Skipped · {e}"), k)),
                    ),
            );
        }
    }
    let mut saved = section(k).child(label(format!("Saved cases ({})", p.briefs.len()), k));
    if p.briefs.is_empty() {
        saved = saved.child(muted(
            "Save a brief to run it again after changing your rules.",
            k,
        ))
    }
    for (i, b) in p.briefs.iter().enumerate() {
        saved = saved.child(separator(k)).child(label(b, k)).child(
            bar()
                .child(action(
                    format!("dna-case-run-{i}"),
                    "Run",
                    k,
                    move |s, _| {
                        s.dna.trial =
                            TextEdit::new(s.dna.current.as_ref().unwrap().briefs[i].clone());
                        s.dna_try(false);
                    },
                ))
                .child(action(
                    format!("dna-case-edit-{i}"),
                    "Edit",
                    k,
                    move |s, t| {
                        s.dna_form(Form::Case(i));
                        t.focus("dna-field-0", false)
                    },
                ))
                .child(action(
                    format!("dna-case-remove-{i}"),
                    "Remove",
                    k,
                    move |s, _| s.dna_form(Form::RemoveCase(i)),
                )),
        );
    }
    row()
        .w_full()
        .gap(18.)
        .child(column().child(out))
        .child(saved.w(272.))
}
