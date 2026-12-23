//! Creative DNA workspace. Tabs share the same state as the split view.
mod inspect;
mod review;

use super::{
    card, dna_chat, icons,
    page::{grid, heading, muted, small, tile, title},
};
use crate::{
    dna::{Form, Tab, condition_text},
    studio::Studio,
};
use emotion_library::dna::{Pin, Profile, Rule, resolve};
use rune::{El, ScrollSpec, TextEdit, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextArea, TextInput};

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
    Button::new(name.into())
        .variant(ButtonVariant::Outline)
        .on_press(f)
        .build(k)
        .key(key.into())
}
fn primary(key: &str, name: &str, k: &Kit, f: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    Button::new(name.to_owned())
        .variant(ButtonVariant::Contrast)
        .on_press(f)
        .build(k)
        .key(key.to_owned())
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
    let page = card("page", k)
        .label("Creative DNA")
        .w(width)
        .h_full()
        .padding(20.)
        .gap(14.);
    let d = &s.dna;
    let Some(p) = &d.current else {
        return page.child(library(s, width - 40., k));
    };
    let wide = width >= 970. && matches!(d.tab, Tab::Rules | Tab::Chat);
    let head = bar()
        .child(action("dna-list", "Library", k, |s, _| s.dna_list()))
        .child(
            text(&p.name)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate()
                .grow(1.)
                .min_w(0.)
                .help(&p.name),
        )
        .child(small(
            if p.revision == 0 {
                "Draft".into()
            } else {
                format!("v{}", p.revision)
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
            .disabled(p.revision == 0 || p.archived || d.form.is_some())
            .help("Attach the last saved version, excluding draft changes"),
        )
        .child(
            primary("dna-publish", "Save version", k, |s, _| s.dna_publish())
                .disabled(d.form.is_some() || d.proposal.is_some() || p.archived),
        );
    let page = page.child(head).children(message(s, k));
    if let Some(form) = &d.form {
        return page.child(edit(s, form, k));
    }
    let tabs = [
        (Tab::Rules, "Rules"),
        (Tab::Chat, "Chat"),
        (Tab::Try, "Try a brief"),
        (Tab::References, "Sources"),
        (Tab::History, "History"),
        (Tab::Review, "Review"),
    ];
    let mut tabbar = bar();
    for (tab, title) in tabs {
        let active = d.tab == tab;
        let mut name = title.to_owned();
        if tab == Tab::Review && d.proposal.is_some() {
            name.push_str(" •")
        }
        tabbar = tabbar.child(
            Button::new(name)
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
    let page = page.child(tabbar);
    if wide {
        let chat_width = (width * 0.40).clamp(382., 520.);
        let chat = scroll("dna-conversation").child(
            section(k)
                .child(heading("Chat", k))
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
                        .w(width - chat_width - 56.)
                        .child(rules(s, p, k)),
                )
                .child(chat.w(chat_width)),
        );
    }
    let content = match d.tab {
        Tab::Rules => rules(s, p, k),
        Tab::Chat => dna_chat::view(s, width - 40., k),
        Tab::Try => trials(s, p, k),
        Tab::References => inspect::view(s, p, k),
        Tab::History => review::history(s, p, k),
        Tab::Review => review::view(s, k),
    };
    page.child(scroll(format!("dna-content-{:?}", d.tab)).child(content))
}

fn library(s: &Studio, width: f32, k: &Kit) -> El {
    let d = &s.dna;
    let profiles = d
        .results
        .as_ref()
        .unwrap_or(&d.profiles)
        .iter()
        .filter(|p| p.archived == d.archived)
        .collect::<Vec<_>>();
    let list = lines()
        .h_full()
        .child(
            bar()
                .child(icon(&icons::DNA, 25.).color(k.c.icon_accent))
                .child(
                    text("Creative DNA")
                        .font(title(k))
                        .color(k.c.text_base)
                        .grow(1.),
                )
                .child(action("dna-capture", "From project", k, |s, _| {
                    s.dna_from_project()
                }))
                .child(primary("new-dna", "New Creative DNA", k, |s, _| {
                    s.dna_new()
                })),
        )
        .child(muted(
            "Describe your style, try it on different briefs and bring it to any project.",
            k,
        ))
        .children(message(s, k))
        .child(
            bar()
                .child(
                    TextInput::new(&d.search)
                        .label("Search Creative DNA")
                        .placeholder("Search styles, rules, languages or tags")
                        .leading_icon(&icons::SEARCH)
                        .width(None)
                        .on_edit(|s: &mut Studio| &mut s.dna.search)
                        .build(k)
                        .key("dna-search")
                        .grow(1.)
                        .min_w(0.),
                )
                .child(action(
                    "dna-archive",
                    if d.archived { "Active" } else { "Archived" },
                    k,
                    |s, _| s.dna.archived = !s.dna.archived,
                )),
        );
    let content = if profiles.is_empty() {
        if d.archived || !d.search.text.is_empty() {
            muted("No matching styles.", k)
        } else {
            section(k).child(heading("Start with a conversation",k))
             .child(muted("Try “Keep the sound of the kitchen. Show the sauce coating the spoon before the heat goes off.”",k))
             .child(bar().child(action("dna-start","Start with chat",k,|s,tx|{s.dna_new();s.dna.tab=Tab::Chat;tx.focus("dna-message",false)})))
             .child(muted("You can also build your own groups and rules offline. Only saved versions appear in project Chat.",k))
        }
    } else {
        grid(width, 250., profiles.len(), |i, w| {
            let p = profiles[i];
            let id = p.id.clone();
            section(k)
                .w(w)
                .key(format!("profile-{id}"))
                .child(label(&p.name, k))
                .child(muted(
                    [
                        p.language.clone(),
                        p.description.clone(),
                        p.tags.join(" · "),
                    ]
                    .into_iter()
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
                    k,
                ))
                .child(
                    bar()
                        .child(
                            small(
                                format!(
                                    "{} · {}",
                                    if p.base.is_some() {
                                        "Variant"
                                    } else {
                                        "Original"
                                    },
                                    if p.revision == 0 {
                                        "Draft".into()
                                    } else {
                                        format!("v{}", p.revision)
                                    }
                                ),
                                k,
                            )
                            .grow(1.),
                        )
                        .child(action(format!("open-{id}"), "Open", k, move |s, _| {
                            s.open_dna(&id)
                        })),
                )
        })
    };
    list.child(scroll("dna-library").child(content))
}

fn edit(s: &Studio, form: &Form, k: &Kit) -> El {
    let (name, labels): (&str, &[(&str, &str, bool)]) = match form {
        Form::Details => (
            "Style details",
            &[
                ("Name", "Name your DNA", false),
                ("Description", "When should this be used?", true),
                ("Language", "Optional, e.g. ja-JP", false),
                ("Tags", "Travel, Product", false),
            ],
        ),
        Form::Group(_) => ("Group", &[("Name", "For example, Cooking cues", false)]),
        Form::Rule(..) => (
            "Rule",
            &[
                ("Instruction", "Describe what to do or avoid", true),
                (
                    "Apply when · one per line",
                    "dish=sauce\naspect=in:9:16,4:5\nduration=range:10..45",
                    true,
                ),
                ("Priority", "must, prefer or avoid", false),
                ("Example", "What does this look like?", true),
                (
                    "Property",
                    "Optional, e.g. font_size, color or volume",
                    false,
                ),
                ("Value", "For example 48, #FFCC00 or 0.75", false),
                ("Source", "Where the idea came from", false),
            ],
        ),
    };
    let mut list = scroll("dna-form").child(label(name, k));
    for (i, (name, hint, multi)) in labels.iter().enumerate() {
        let field = &s.dna.fields[i];

        let input = if *multi {
            TextArea::new(field)
                .auto_grow(2, 6)
                .width(None)
                .label(*name)
                .placeholder(*hint)
                .on_edit(move |s: &mut Studio| &mut s.dna.fields[i])
                .build(k)
        } else {
            TextInput::new(field)
                .width(None)
                .label(*name)
                .placeholder(*hint)
                .on_edit(move |s: &mut Studio| &mut s.dna.fields[i])
                .on_submit(|s: &mut Studio, _: &mut Tx| s.dna_submit())
                .build(k)
        };
        list = list.child(
            col()
                .w_full()
                .gap(5.)
                .child(small(*name, k))
                .child(input.key(format!("dna-field-{i}"))),
        );
    }
    lines().grow(1.).min_h(0.).child(list).child(
        bar()
            .child(primary("dna-submit", "Save draft", k, |s, _| {
                s.dna_submit()
            }))
            .child(action("dna-cancel", "Cancel", k, |s, _| {
                s.dna.form = None;
                s.dna.error = None
            })),
    )
}

fn rules(s: &Studio, p: &Profile, k: &Kit) -> El {
    let mut out = lines().child(
        bar()
            .child(action("dna-details", "Edit details", k, |s, _| {
                s.dna_form(Form::Details)
            }))
            .child(action("dna-add-group", "+ Add group", k, |s, _| {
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
        let mut group = section(k).key(format!("dna-group-{i}")).child(
            bar()
                .child(label(&g.name, k).grow(1.).min_w(0.))
                .child(action(
                    format!("dna-collapse-{i}"),
                    if s.dna.collapsed.contains(&g.id) {
                        "Show"
                    } else {
                        "Hide"
                    },
                    k,
                    move |s, _| {
                        let Some(group) = s.dna.current.as_ref().and_then(|p| p.groups.get(i))
                        else {
                            return;
                        };
                        if !s.dna.collapsed.remove(&group.id) {
                            s.dna.collapsed.insert(group.id.clone());
                        }
                    },
                )),
        );
        if s.dna.collapsed.contains(&g.id) {
            out = out.child(group);
            continue;
        }
        group = group.child(
            bar()
                .child(action(format!("dna-add-{i}"), "+ Rule", k, move |s, _| {
                    s.dna_form(Form::Rule(i, None))
                }))
                .child(action(
                    format!("dna-rename-{i}"),
                    "Rename",
                    k,
                    move |s, _| s.dna_form(Form::Group(Some(i))),
                ))
                .children((i > 0).then(|| {
                    action(format!("dna-up-{i}"), "Move up", k, move |s, _| {
                        s.dna_update(|p| p.groups.swap(i, i - 1))
                    })
                }))
                .child(action(
                    format!("dna-remove-group-{i}"),
                    "Remove",
                    k,
                    move |s, _| {
                        let before = s.dna.current.clone().unwrap();
                        let mut after = before.clone();
                        after.groups.remove(i);
                        s.dna_propose(crate::dna::Proposal {
                            before,
                            after,
                            variant: false,
                            reason: "Remove group and its rules?".into(),
                        })
                    },
                )),
        );
        if i > 0 {
            group = group.child(bar().child(action(
                format!("merge-{i}"),
                "Merge into previous group",
                k,
                move |s, _| {
                    let Some(before) = s.dna.current.clone() else {
                        return;
                    };
                    let mut after = before.clone();
                    let source = after.groups.remove(i);
                    after.groups[i - 1].rules.extend(source.rules);
                    s.dna_propose(crate::dna::Proposal {
                        before,
                        after,
                        variant: false,
                        reason: "Merge both groups and keep all their rules?".into(),
                    });
                },
            )));
        }
        for (j, r) in g.rules.iter().enumerate() {
            if j > 0 {
                group = group.child(
                    bar()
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
                                    reason:
                                        "Move this rule and the following rules into a new group?"
                                            .into(),
                                });
                            },
                        ))
                        .child(action(
                            format!("up-{i}-{j}"),
                            "Move rule up",
                            k,
                            move |s, _| s.dna_update(|p| p.groups[i].rules.swap(j, j - 1)),
                        )),
                );
            }
            group = group.child(rule(r, k)).child(
                bar()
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
                    ),
            );
        }
        out = out.child(group)
    }
    out
}
fn rule(r: &Rule, k: &Kit) -> El {
    let mut details = vec![r.priority.clone()];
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
        .child(muted(details.join(" · "), k))
        .children((!r.example.is_empty()).then(|| muted(format!("Example · {}", r.example), k)))
        .children((!r.source.is_empty()).then(|| small(&r.source, k).wrap()))
}

fn trials(s: &Studio, p: &Profile, k: &Kit) -> El {
    let mut out=lines().child(heading("Try a brief",k))
        .child(muted("One case per line. Separate labels with commas. The first case supplies context for Chat and project checks.",k))
        .child(TextArea::new(&s.dna.trial).auto_grow(2,6).width(None).label("Trial context").placeholder("dish=sauce, aspect=9:16\ndish=bread, aspect=16:9")
              .on_edit(|s:&mut Studio|&mut s.dna.trial).build(k).key("dna-trials"))
        .child(bar().child(primary("dna-test","Try",k,|s,_|s.dna_try(false)))
              .child(action("dna-save-test","Save cases",k,|s,_|s.dna_try(true)))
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
    out
}
