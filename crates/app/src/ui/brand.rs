//! Shared workspace for local drafts and reviewed uses of approved versions.
mod manage;
use super::{
    card, icons,
    page::{heading, muted, small, title},
};
use crate::{brand_edit::Scope, chat_picker::normalized, studio::Studio};
use emotion_library::brand::{Item, Kit as Profile, uid};
use rune::{Color, El, FileDialogOptions, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextArea, TextInput};

fn line() -> El {
    row().w_full().center_y().gap(7.)
}
fn stack() -> El {
    col().w_full().gap(9.)
}
fn section(_k: &Kit) -> El {
    stack().gap(12.)
}
fn rule(k: &Kit) -> El {
    el().w_full().h(1.).fill(k.c.border_muted).a11y_hidden()
}
fn flex() -> El {
    col().grow(1.).min_w(0.).gap(6.)
}
fn palette(p: &Profile, k: &Kit) -> El {
    let colors: Vec<_> = p
        .items
        .iter()
        .filter_map(|i| u32::from_str_radix(i.color.trim_start_matches('#'), 16).ok())
        .take(6)
        .collect();
    if colors.is_empty() {
        return icon(&icons::BRAND, 26.).color(k.c.icon_muted);
    }
    row().w(90.).h(44.).clip_rounded(8.).children(
        colors
            .into_iter()
            .map(|rgb| el().grow(1.).h_full().fill(Color::srgb(rgb)).a11y_hidden()),
    )
}
fn label(t: impl Into<String>, k: &Kit) -> El {
    text(t.into())
        .color(k.c.text_base)
        .font(k.ty.ui_medium)
        .wrap()
}
fn action(
    key: impl Into<String>,
    name: impl Into<String>,
    k: &Kit,
    f: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let mut btn = Button::new(name.into()).control_size(ControlSize::Large);
    let glyph = match key.as_str() {
        "brand-back" => Some(&icons::LEFT),
        "brand-chat" | "brand-start-chat" => Some(&icons::CHAT),
        "brand-capture" | "brand-selection" => Some(&icons::SELECT),
        "brand-sources" => Some(&icons::GLOBE),
        "brand-logo" => Some(&icons::MEDIA),
        "brand-import" => Some(&icons::IMPORT),
        "brand-trash" => Some(&icons::TRASH),
        "brand-add" => Some(&icons::PLUS),
        "brand-preview" => Some(&icons::EYE),
        "brand-check" | "brand-check-default" => Some(&icons::RULES),
        _ => None,
    };
    if let Some(g) = glyph {
        btn = btn.icon(g)
    }
    let subtle = matches!(
        key.as_str(),
        "brand-back" | "brand-trash" | "brand-dismiss" | "brand-cancel"
    ) || key.starts_with("brand-remove-");
    btn.variant(if subtle {
        ButtonVariant::GhostMuted
    } else {
        ButtonVariant::Outline
    })
    .on_press(f)
    .build(k)
    .key(key)
}
pub(crate) fn accent(button: Button, k: &Kit) -> Button {
    let (fill, ink) = (k.c.bg_accent, k.c.bg_base);
    button
        .variant(ButtonVariant::Contrast)
        .skin_with(move |skin| skin.fill(fill).ink(ink).icon(ink))
}
fn primary(key: &str, name: &str, k: &Kit, f: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    let mut btn = Button::new(name.to_owned()).control_size(ControlSize::Large);
    if key == "new-kit" {
        btn = btn.icon(&icons::PLUS)
    }
    accent(btn, k).on_press(f).build(k).key(key.to_owned())
}
fn toggle(
    key: impl Into<String>,
    name: impl Into<String>,
    on: bool,
    k: &Kit,
    f: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    Button::new(name.into())
        .control_size(ControlSize::Large)
        .pressed(on)
        .variant(if on {
            ButtonVariant::Neutral
        } else {
            ButtonVariant::Ghost
        })
        .on_press(f)
        .build(k)
        .key(key.into())
}
fn matches(p: &Profile, q: &str) -> bool {
    let has = |v: &str| normalized(v).contains(q);
    q.is_empty()
        || has(&p.name)
        || has(&p.tags)
        || p.items.iter().any(|i| {
            [&i.name, &i.role, &i.group, &i.when, &i.note, &i.term]
                .iter()
                .any(|s| has(s))
        })
}
pub fn view(s: &Studio, width: f32, k: &Kit) -> El {
    let b = &s.brand;
    let room = (width - 44.).min(1056.);
    let mut page = card("page", k)
        .label("Brand kits")
        .w(width)
        .h_full()
        .px((width - room) / 2.)
        .py(18.)
        .gap(14.);
    let mut header = line();
    if let Some(p) = &b.kit {
        header = header
            .child(action("brand-back", "Back", k, |s, _| s.brand_back()))
            .child(
                text(if p.name.is_empty() {
                    "New brand kit"
                } else {
                    &p.name
                })
                .font(title(k))
                .color(k.c.text_base)
                .truncate()
                .min_w(0.)
                .grow(1.)
                .help(&p.name),
            )
            .child(small(
                if b.editor {
                    format!("v{}", p.revision)
                } else if p.revision == 0 {
                    "Draft".to_owned()
                } else {
                    format!("Draft from v{}", p.revision)
                },
                k,
            ));
        if !b.fields.is_empty() {
            header = header
                .child(action("brand-cancel", "Cancel", k, |s, _| s.brand_back()))
                .child(primary("brand-save", "Save draft", k, |s, _| {
                    s.brand_run(Studio::brand_save_form)
                }));
        }
        if b.manage.is_none() && b.fields.is_empty() && !b.show_chat && b.review.is_none() {
            header = header.child(action("brand-chat", "Chat", k, |s, t| {
                s.brand.show_chat = true;
                s.open_brand_chat();
                t.focus("brand-message", false)
            }));
            if !b.editor {
                let pin = p.pin();
                header = header
                    .child(
                        action("brand-use", "Use in project", k, move |s, _| {
                            s.brand_use(pin.clone(), false)
                        })
                        .disabled(p.revision == 0)
                        .help("Use the saved version, excluding draft changes"),
                    )
                    .child(
                        primary("brand-publish", "Save version", k, |s, _| {
                            s.brand_run(Studio::brand_publish)
                        })
                        .disabled(p.items.is_empty()),
                    );
            }
        }
    } else {
        header = header
            .child(icon(&icons::BRAND, 28.).color(k.c.icon_accent))
            .child(
                text("Brand kits")
                    .font(title(k))
                    .color(k.c.text_base)
                    .grow(1.),
            )
            .child(action(
                "brand-close",
                if b.manage.is_some() { "Back" } else { "Editor" },
                k,
                |s, _| s.brand_back(),
            ));
    }
    page = page.child(header).child(rule(k));
    if let Some(e) = b.error.as_ref().or(b.notice.as_ref()) {
        let mut note = muted(e, k).min_w(0.).grow(1.).wrap();
        if b.error.is_some() {
            note = note.color(k.c.danger.fg)
        }
        page = page.child(line().child(note).child(action(
            "brand-dismiss",
            "Dismiss",
            k,
            |s, _| {
                s.brand.error = None;
                s.brand.notice = None
            },
        )));
    }
    let (key, content) = match &b.kit {
        _ if b.manage.is_some() => ("manage", manage::panel(s, room - 4., k)),
        None => ("library", library(s, k)),
        Some(_) if !b.fields.is_empty() => ("form", form(s, k)),
        Some(_) if b.review.is_some() => ("review", review(s, room - 4., k)),
        Some(_) if b.show_chat => ("chat", crate::brand_chat::panel(s, room - 4., k)),
        Some(p) => ("items", contents(s, p, k)),
    };
    page.child(
        stack()
            .key(format!("brand-scroll-{key}"))
            .min_h(0.)
            .grow(1.)
            .pb(18.)
            .scroll(ScrollSpec::default())
            .child(content),
    )
}
fn search(s: &Studio, k: &Kit) -> El {
    TextInput::new(&s.brand.search)
        .label("Search brand kits")
        .placeholder("Search names, tags, roles or conditions")
        .leading_icon(&icons::SEARCH)
        .width(None)
        .on_edit(|s: &mut Studio| &mut s.brand.search)
        .build(k)
        .key("brand-search")
}
fn library(s: &Studio, k: &Kit) -> El {
    let b = &s.brand;
    let mut list = stack();
    if b.capturing {
        list = list.child(
            line()
                .child(heading("Save selection to", k))
                .child(primary("brand-new-selection", "New kit", k, |s, _| {
                    s.brand_run(|s| s.brand_capture(None))
                }))
                .child(action("brand-cancel-capture", "Cancel", k, |s, _| {
                    s.brand.capturing = false
                })),
        );
    } else {
        let create = primary("new-kit", "New brand kit", k, |s, t| {
            s.brand_run(|s| s.brand_new(false));
            t.focus("brand-field-0", false)
        });
        let chat = action("brand-start-chat", "Start with chat", k, |s, t| {
            s.brand_run(|s| s.brand_new(true));
            t.focus("brand-message", false)
        });
        let capture = action("brand-capture", "From selection", k, |s, _| {
            s.brand_capture_start()
        });
        let trash = action("brand-trash", "Trash", k, |s, _| {
            s.brand_run(|s| {
                s.brand.manage = Some(crate::brand::Manage::Trash(s.brand_store().trashed()?));
                Ok(())
            })
        });
        let search = search(s, k)
            .fill(k.c.page)
            .radius(7.)
            .border(1., k.c.border_base);
        let empty = b.kits.is_empty() && b.pinned.is_none();
        list = list.child(
            line()
                .child(flex().child(search))
                .child(manage::import(k))
                .child(trash),
        );
        if empty {
            let path = |name: &str, hint: &str, button: El| {
                line()
                    .py(9.)
                    .gap(24.)
                    .child(flex().child(label(name, k)).child(muted(hint, k)))
                    .child(button.w(176.))
            };
            return list
                .child(
                    stack()
                        .pt(16.)
                        .gap(8.)
                        .child(
                            text("Create your first kit")
                                .font(title(k))
                                .color(k.c.text_base),
                        )
                        .child(muted(
                            "Save a version to reuse your brand in any project.",
                            k,
                        )),
                )
                .child(path(
                    "Build it yourself",
                    "Choose your colors, fonts, PNG logos and rules.",
                    create,
                ))
                .child(rule(k))
                .child(path(
                    "Describe your brand",
                    "Review suggestions from your AI assistant before saving.",
                    chat,
                ))
                .child(rule(k))
                .child(path(
                    "Reuse a style",
                    "Copy a look from selected text, shapes or logos on the timeline.",
                    capture,
                ));
        }
        list = list.child(line().child(create).child(chat).child(capture));
        if let Some(pin) = &b.pinned {
            let name = b.pinned_name.as_deref().unwrap_or("Unavailable");
            list = list.child(
                section(k)
                    .child(label(
                        format!("Project default / {name} / v{}", pin.revision),
                        k,
                    ))
                    .child(
                        line()
                            .child(primary("brand-default", "Apply brand", k, |s, _| {
                                s.brand_use_default(false)
                            }))
                            .child(action("brand-check-default", "Check brand", k, |s, _| {
                                s.brand_use_default(true)
                            }))
                            .child(action("brand-unpin", "Unpin", k, |s, _| {
                                s.brand_run(|s| s.brand_pin(None))
                            })),
                    ),
            );
        }
    }
    if b.capturing {
        list = list.child(search(s, k))
    }
    list = list.child(rule(k));
    let q = normalized(b.search.text.trim());
    let mut count = 0;
    for p in b.kits.iter().filter(|p| matches(p, &q)) {
        count += 1;
        let id = p.id.clone();
        let mut actions = row().center_y().gap(8.).child(action(
            format!("brand-open-{id}"),
            if b.capturing {
                "Add selection"
            } else {
                "Edit draft"
            },
            k,
            move |s, _| {
                s.brand_run(|s| {
                    let p = s.brand_store().draft(&id)?;
                    if s.brand.capturing {
                        s.brand_capture(Some(p))
                    } else {
                        s.brand_open(p, false);
                        Ok(())
                    }
                })
            },
        ));
        if !b.capturing && p.revision > 0 {
            let pin = p.pin();
            actions = actions.child(action(
                format!("brand-once-{}", p.id),
                format!("Use v{}", p.revision),
                k,
                move |s, _| s.brand_use(pin.clone(), s.brand.check),
            ));
        }
        let mut info = format!(
            "{} {}   {}",
            p.items.len(),
            if p.items.len() == 1 { "item" } else { "items" },
            p.tags
        );
        if p.revision > 0 {
            if let Some(saved) = b.published.iter().find(|v| v.id == p.id) {
                if saved != p {
                    info.push_str(&format!(
                        "   Saved v{} as {} (unpublished changes)",
                        p.revision, saved.name
                    ));
                }
            } else {
                info.push_str("   /   Saved version unavailable")
            }
        }
        list = list
            .child(
                line()
                    .py(6.)
                    .gap(18.)
                    .child(palette(p, k))
                    .child(flex().child(label(&p.name, k)).child(muted(info, k)))
                    .child(actions),
            )
            .child(rule(k));
    }
    if count == 0 {
        list = list
            .child(heading("No matching kits", k))
            .child(muted("Try a different name, tag or role.", k));
    }
    list
}
fn form(s: &Studio, k: &Kit) -> El {
    let b = &s.brand;
    let mut body = section(k);
    let logo = b.editing.as_ref().is_some_and(|i| !i.logo.is_empty());
    let fields = &[
        ("Name", "Name this item"),
        ("Group", "Any group"),
        ("Role", "For example, speaker name"),
        ("Color", "#FFAA22"),
        ("Size (% of short edge)", "5"),
        ("Center X (%)", "50"),
        ("Center Y (%)", "86"),
        ("Apply when (one condition per line)", "aspect=9:16"),
        ("Notes", "When and how to use this item"),
        ("Logo width (%)", "15"),
        ("Protected spelling", "Check capitalization, e.g. iPhone"),
    ];
    let input = |i: usize| {
        let field = &b.fields[i];
        let (name, hint) = if b.editing.is_some() {
            fields[i]
        } else {
            [
                ("Kit name", "Your channel or client"),
                ("Tags", "Campaign, language, series"),
            ][i]
        };
        let control = if matches!(i, 7 | 8) {
            TextArea::new(field)
                .auto_grow(2, 5)
                .width(None)
                .label(name)
                .placeholder(hint)
                .on_edit(move |s: &mut Studio| &mut s.brand.fields[i])
                .build(k)
        } else {
            TextInput::new(field)
                .width(None)
                .label(name)
                .placeholder(hint)
                .on_edit(move |s: &mut Studio| &mut s.brand.fields[i])
                .on_submit(|s: &mut Studio, _: &mut Tx| s.brand_run(Studio::brand_save_form))
                .build(k)
        };
        flex().child(muted(name, k)).child(
            control
                .key(format!("brand-field-{i}"))
                .fill(k.c.page)
                .radius(7.)
                .border(1., k.c.border_base),
        )
    };
    if let Some(item) = &b.editing {
        let exists = b
            .kit
            .as_ref()
            .is_some_and(|p| p.items.iter().any(|x| x.id == item.id));
        body = body
            .child(heading(if exists { "Edit item" } else { "New item" }, k))
            .child(
                line()
                    .gap(16.)
                    .child(input(0))
                    .child(input(1))
                    .child(input(2)),
            )
            .child(rule(k))
            .child(manage::asset(item, k));
        let mut style = line().gap(16.);
        if logo {
            style = style.child(input(9))
        } else {
            style = style.child(input(3)).child(input(4))
        }
        body = body.child(style.child(input(5)).child(input(6)));
        if !logo {
            body = body.child(line().child(input(10)))
        }
        body = body.child(line().gap(16.).child(input(7)).child(input(8)));
    } else {
        body = body
            .child(heading("Kit details", k))
            .child(line().child(input(0)))
            .child(line().child(input(1)))
            .child(muted(
                "Tags help you find this kit by client, language or campaign.",
                k,
            ));
    }
    body
}
fn contents(s: &Studio, p: &Profile, k: &Kit) -> El {
    let b = &s.brand;
    let mut body = stack().gap(6.);
    if b.editor {
        body = body.child(target(s, p, k))
    } else {
        let id = p.id.clone();
        body = body.child(
            line()
                .child(action("brand-add", "Add item", k, |s, t| {
                    s.brand.edit(Some(Item {
                        id: uid(),
                        ..Default::default()
                    }));
                    t.focus("brand-field-0", false)
                }))
                .child(action("brand-logo", "Add PNG logo", k, move |_, t| {
                    let id = id.clone();
                    t.open_files(
                        FileDialogOptions {
                            title: "Choose logos".into(),
                            ..Default::default()
                        }
                        .filter("PNG logos", &["png"]),
                        move |s: &mut Studio, files, _| {
                            s.brand_run(|s| {
                                let Some(mut kit) = s
                                    .brand
                                    .kit
                                    .clone()
                                    .filter(|p| p.id == id && !s.brand.editor)
                                else {
                                    return Ok(());
                                };
                                let Some(files) = files.map_err(|e| e.to_string())? else {
                                    return Ok(());
                                };
                                for path in files {
                                    let hash = s.brand_store().import_logo(&id, &path)?;
                                    if !kit.items.iter().any(|i| i.logo == hash) {
                                        kit.items.push(Item {
                                            id: uid(),
                                            name: path
                                                .file_stem()
                                                .unwrap_or_default()
                                                .to_string_lossy()
                                                .into_owned(),
                                            role: "Logo".into(),
                                            group: "Logos".into(),
                                            logo: hash,
                                            width: Some(0.15),
                                            source: "PNG import".into(),
                                            ..Default::default()
                                        });
                                    }
                                }
                                s.accept_brand_draft(kit)
                            })
                        },
                    )
                }))
                .child(action("brand-selection", "From selection", k, |s, _| {
                    s.brand_run(|s| s.brand_capture(s.brand.kit.clone()))
                })),
        );
        body = body
            .child(
                line()
                    .child(action("brand-sources", "Sample colors", k, |s, _| {
                        s.brand_run(|s| s.brand_manage("/sources"))
                    }))
                    .child(muted("From a website, PDF or video", k).grow(1.).min_w(0.)),
            )
            .child(rule(k));
        if p.items.is_empty() {
            let hint = "Add a color, text style or custom rule. Use your own groups and roles, or ask Chat to organize them.";
            body = body.child(
                section(k)
                    .child(heading("Build your kit", k))
                    .child(muted(hint, k)),
            );
        }
    }
    if !p.items.is_empty() {
        body = body.child(
            line()
                .child(heading(
                    if b.editor {
                        "Items to use"
                    } else {
                        "Brand items"
                    },
                    k,
                ))
                .child(small(p.items.len().to_string(), k)),
        );
    }
    let ctx = b.context_for(s.history.project().size.name());
    for (n, item) in p.items.iter().enumerate() {
        let mut head = line().gap(14.);
        if let Some(pic) = b.logos.get(&item.id) {
            head = head.child(el().size(64., 42.).pixels_fit(pic, SurfaceFit::Fit))
        } else if !item.logo.is_empty() {
            head = head.child(small("Missing PNG", k).color(k.c.danger.fg))
        }
        if let Ok(hex) = u32::from_str_radix(item.color.trim_start_matches('#'), 16) {
            head = head.child(
                el().size(48., 48.)
                    .radius(6.)
                    .fill(Color::srgb(hex))
                    .a11y_hidden(),
            )
        } else if item.logo.is_empty() {
            let glyph = if item.font.is_empty() && item.size.is_none() && item.term.is_empty() {
                &icons::RULES
            } else {
                &icons::TEXT
            };
            head = head.child(
                el().size(48., 48.)
                    .radius(8.)
                    .fill(k.c.page)
                    .center()
                    .child(icon(glyph, 22.).color(k.c.text_muted)),
            );
        }
        let mut detail = vec![
            item.group.clone(),
            item.role.clone(),
            item.color.clone(),
            item.source.clone(),
        ];
        if !item.term.is_empty() {
            detail.push(format!("Protected / {}", item.term))
        }
        if !item.font.is_empty() {
            detail.push(format!(
                "Font / {}",
                b.families
                    .get(&item.font)
                    .map_or("Unavailable", String::as_str)
            ))
        }
        let mut layout = vec![];
        if let Some(v) = item.size {
            layout.push(format!("Size {:.1}%", 100. * v))
        }
        if let Some(v) = item.width {
            layout.push(format!("Width {:.1}%", 100. * v))
        }
        if let Some([x, y]) = item.position {
            layout.push(format!("Center ({:.1}%, {:.1}%)", 100. * x, 100. * y))
        }
        detail.retain(|v| !v.is_empty());
        let mut info = flex().gap(3.).child(label(&item.name, k));
        if !detail.is_empty() {
            info = info.child(muted(detail.join("   "), k))
        }
        if !layout.is_empty() {
            info = info.child(small(layout.join("    "), k).wrap())
        }
        if !item.note.is_empty() {
            info = info.child(muted(&item.note, k))
        }
        if !item.when.is_empty() {
            let result = match ctx.clone().and_then(|c| item.matches(&c)) {
                Ok(true) => "Matches".into(),
                Ok(false) => "Skipped".into(),
                Err(e) => e,
            };
            info = info.child(muted(format!("{result}   {}", item.when), k));
        }
        head = head.child(info);
        if b.editor {
            let id = item.id.clone();
            let on = !b.excluded.contains(&id);
            head = head.child(toggle(
                format!("brand-include-{n}"),
                if on { "Included" } else { "Excluded" },
                on,
                k,
                move |s, _| {
                    if !s.brand.excluded.remove(&id) {
                        s.brand.excluded.insert(id.clone());
                    }
                },
            ));
        } else {
            let i = item.clone();
            let id = i.id.clone();
            head = head
                .child(action(format!("brand-edit-{n}"), "Edit", k, move |s, _| {
                    s.brand.edit(Some(i.clone()))
                }))
                .child(action(
                    format!("brand-remove-{n}"),
                    "Remove",
                    k,
                    move |s, _| {
                        s.brand.manage = Some(crate::brand::Manage::Remove(id.clone()));
                        s.brand.notice = None;
                    },
                ));
        }
        body = body
            .child(head.key(format!("brand-item-{}", item.id)).py(3.))
            .child(rule(k).key(format!("brand-divider-{}", item.id)));
    }
    if b.editor {
        body
    } else {
        row()
            .w_full()
            .items_start()
            .gap(22.)
            .child(flex().child(body))
            .child(manage::toolbar(p, k))
    }
}
fn target(s: &Studio, p: &Profile, k: &Kit) -> El {
    let b = &s.brand;
    let pin = p.pin();
    let pinned = b.pinned.as_ref() == Some(&pin);
    let mut pane = section(k).child(
        line()
            .child(label(&s.history.project().title, k).grow(1.).min_w(0.))
            .child(small(if pinned { "Pinned" } else { "Use once" }, k))
            .child(action(
                "brand-pin",
                if pinned {
                    "Unpin"
                } else {
                    "Use for this project"
                },
                k,
                move |s, _| s.brand_run(|s| s.brand_pin((!pinned).then(|| pin.clone()))),
            )),
    );
    if let Some(next) = b
        .published
        .iter()
        .find(|v| v.id == p.id && v.revision > p.revision)
    {
        let pin = next.pin();
        pane = pane.child(action(
            "brand-upgrade",
            format!("Review v{} before switching", pin.revision),
            k,
            move |s, _| s.brand_use(pin.clone(), s.brand.check),
        ));
    }
    let mut scopes = line()
        .child(toggle(
            "brand-selection",
            "Selection",
            b.scope == Scope::Selection,
            k,
            |s, _| s.brand.scope = Scope::Selection,
        ))
        .child(toggle(
            "brand-range",
            "In / out",
            b.scope == Scope::Range,
            k,
            |s, _| s.brand.scope = Scope::Range,
        ))
        .child(toggle(
            "brand-project",
            "Whole project",
            b.scope == Scope::Project,
            k,
            |s, _| s.brand.scope = Scope::Project,
        ));
    let tracks = &s.history.project().tracks;
    if !tracks.is_empty() {
        let current = tracks
            .iter()
            .position(|t| b.scope == Scope::Track(t.id.clone()));
        let next = tracks[current.map_or(0, |n| (n + 1) % tracks.len())]
            .id
            .clone();
        scopes = scopes.child(toggle(
            "brand-track",
            "Cycle tracks",
            current.is_some(),
            k,
            move |s, _| s.brand.scope = Scope::Track(next.clone()),
        ));
        if let Some(i) = current {
            pane = pane.child(small(format!("Track / {}", tracks[i].name), k).wrap())
        }
    }
    let mut fields = line();
    for (i, (caption, on)) in [
        ("Color", b.options.color),
        ("Size", b.options.size),
        ("Text position", b.options.position),
        ("Logo", b.options.logo),
        ("Font", b.options.font),
        ("Terms", b.options.term),
    ]
    .into_iter()
    .enumerate()
    {
        fields = fields.child(toggle(
            format!("brand-option-{i}"),
            format!("{} {caption}", if on { "✓" } else { "○" }),
            on,
            k,
            move |s, _| {
                let o = &mut s.brand.options;
                let target = match i {
                    0 => &mut o.color,
                    1 => &mut o.size,
                    2 => &mut o.position,
                    3 => &mut o.logo,
                    4 => &mut o.font,
                    _ => &mut o.term,
                };
                *target = !*target;
            },
        ));
    }
    let prepare = |check| {
        move |s: &mut Studio, _: &mut Tx| {
            s.brand_run(|s| {
                let o = s.brand.options;
                let ids = s
                    .brand
                    .kit
                    .as_ref()
                    .ok_or("Choose a kit.")?
                    .items
                    .iter()
                    .map(|i| i.id.clone())
                    .collect();
                s.propose_brand_edit(ids, o, check)
            })
        }
    };
    pane.child(small("Apply to",k)).child(scopes).child(small("Properties",k)).child(fields)
 .child(TextInput::new(&b.context).width(None).label("Brand context").placeholder("Optional context, e.g. language=vi, background=dark").on_edit(|s:&mut Studio|&mut s.brand.context).build(k).key("brand-context"))
 .child(line().child(primary("brand-review","Review changes",k,prepare(false))).child(action("brand-check","Check brand",k,prepare(true))))
 .child(small("Styles affect all eligible text in scope. Exclude alternate styles below. Position is independent of color and size.",k).wrap()).child(rule(k))
}
fn review(s: &Studio, width: f32, k: &Kit) -> El {
    let b = &s.brand;
    let r = b.review.as_ref().unwrap();
    let count = r.rows.iter().filter(|r| r.selected).count();
    let mut body = stack().child(
        line()
            .child(heading(
                if b.check {
                    "Brand check"
                } else {
                    "Review changes"
                },
                k,
            ))
            .child(small(format!("{count} / {} selected", r.rows.len()), k).grow(1.))
            .child(
                action("brand-preview", "Preview", k, |s, _| {
                    s.brand_run(|s| {
                        let r = s.brand.review.as_ref().unwrap();
                        s.brand_preview(
                            r.rows
                                .iter()
                                .find(|r| r.selected)
                                .map_or(r.frame, |r| r.frame),
                        )
                    })
                })
                .disabled(count == 0),
            )
            .child(
                primary(
                    "brand-apply",
                    if b.check { "Fix selected" } else { "Apply" },
                    k,
                    |s, _| s.brand_run(Studio::brand_apply),
                )
                .disabled(count == 0),
            ),
    );
    if let Some((a, z)) = &b.frames {
        let w = (width - 10.) / 2.;
        body = body.child(line().key("brand-comparison").children(
            [("Before", a), ("After", z)].map(|(t, p)| {
                stack().w(w).child(small(t, k)).child(
                    el().size(w, (w * 0.6).min(240.))
                        .pixels_fit(p, SurfaceFit::Fit),
                )
            }),
        ));
    }
    if r.rows.is_empty() {
        body = body.child(muted(
            "No changes proposed. Check the scope and any notes below.",
            k,
        ))
    }
    for note in &r.notes {
        body = body.child(small(note, k).wrap())
    }
    for (n, change) in r.rows.iter().enumerate() {
        let frame = change.frame;
        body = body.child(
            section(k).key(format!("brand-change-row-{n}")).child(
                line()
                    .child(
                        toggle(
                            format!("brand-row-{n}"),
                            if change.kept {
                                "Kept"
                            } else if change.selected {
                                "Selected"
                            } else {
                                "Skipped"
                            },
                            change.selected,
                            k,
                            move |s, _| {
                                if let Some(row) =
                                    s.brand.review.as_mut().and_then(|r| r.rows.get_mut(n))
                                {
                                    if !row.kept {
                                        row.selected = !row.selected;
                                    }
                                    s.brand.frames = None
                                }
                            },
                        )
                        .disabled(change.kept),
                    )
                    .child(label(&change.label, k).min_w(0.).grow(1.))
                    .child(action(
                        format!("brand-keep-{n}"),
                        if change.kept {
                            "Restore"
                        } else {
                            "Keep for project"
                        },
                        k,
                        move |s, _| {
                            s.brand_run(|s| {
                                if !s.projects.verify_trust_folder() {
                                    return Err(
                                        "Reopen this project before saving exceptions.".into()
                                    );
                                }
                                let store = s.brand_store();
                                s.brand
                                    .review
                                    .as_mut()
                                    .ok_or("Review changes first.")?
                                    .toggle_exception(&store, n)?;
                                s.brand.frames = None;
                                Ok(())
                            })
                        },
                    ))
                    .child(action(
                        format!("brand-frame-{n}"),
                        format!("Frame {frame}"),
                        k,
                        move |s, _| s.brand_run(|s| s.brand_preview(frame)),
                    )),
            ),
        );
    }
    body
}
