use super::*;

pub(super) fn library(s: &Studio, k: &Kit) -> El {
    let d = &s.dna;
    let profiles = d
        .results
        .as_ref()
        .unwrap_or(&d.profiles)
        .iter()
        .filter(|p| p.archived == d.archived)
        .collect::<Vec<_>>();
    let new = primary("new-dna", "New Creative DNA", k, |s, t| {
        s.begin_dna(false, t)
    });
    let chat = action("dna-start", "Start with chat", k, |s, t| {
        s.begin_dna(true, t)
    });
    let capture = action("dna-capture", "From project", k, |s, _| {
        s.dna_from_project()
    });
    let blank = d.profiles.is_empty() && !d.archived;
    let mut head = bar()
        .child(icon(&icons::DNA, 28.).color(k.c.icon_accent))
        .child(
            text("Creative DNA")
                .font(title(k))
                .color(k.c.text_base)
                .grow(1.),
        );
    if blank {
        let choice = |name: &str, hint: &str, button: El| {
            bar()
                .gap(24.)
                .py(10.)
                .child(column().child(label(name, k)).child(muted(hint, k)))
                .child(button.w(196.))
        };
        return lines().h_full().child(head).child(separator(k)).children(message(s,k))
            .child(scroll("dna-library").child(text("Define your editing style").font(title(k)).color(k.c.text_base))
            .child(muted("Save the rules you use often, test them on a brief and reuse them across projects.",k))
            .child(choice("Build a style","Group rules for pacing, sound or anything you care about.",new))
            .child(separator(k)).child(choice("Describe it to an agent","Review suggestions before adding them to your draft.",chat))
            .child(separator(k)).child(choice("Learn from this project","Choose timing, color and layout observations to keep.",capture)));
    }
    head = head.child(capture).child(chat).child(new);
    let search = TextInput::new(&d.search)
        .label("Search Creative DNA")
        .placeholder("Search by name, rule, language or tag")
        .leading_icon(&icons::SEARCH)
        .width(None)
        .on_edit(|s: &mut Studio| &mut s.dna.search)
        .build(k)
        .key("dna-search")
        .fill(k.c.page)
        .radius(7.)
        .border(1., k.c.border_base);
    let mut tabs = bar();
    for (archived, key, name) in [
        (false, "dna-active", "Active"),
        (true, "dna-archive", "Archived"),
    ] {
        let active = d.archived == archived;
        let count = d.profiles.iter().filter(|p| p.archived == archived).count();
        tabs = tabs.child(
            Button::new(format!("{name} ({count})"))
                .variant(if active {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Ghost
                })
                .pressed(active)
                .control_size(ControlSize::Large)
                .on_press(move |s: &mut Studio| s.dna.archived = archived)
                .build(k)
                .key(key),
        );
    }
    let mut rows = scroll("dna-library");
    if profiles.is_empty() {
        rows = rows.child(muted(
            if d.search.text.trim().is_empty() {
                "No styles here yet."
            } else {
                "No matches. Try another name or tag."
            },
            k,
        ))
    }
    for p in profiles {
        let id = p.id.clone();
        let menu_id = id.clone();
        let pin = Pin {
            id: id.clone(),
            revision: p.revision,
        };
        let secondary = [p.language.clone(), p.tags.join(", ")]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join("   ");
        let mut label_col = column().child(label(&p.name, k));
        if !p.description.is_empty() {
            label_col = label_col.child(
                text(&p.description)
                    .font(k.ty.ui_compact)
                    .color(k.c.text_muted)
                    .truncate()
                    .help(&p.description),
            )
        }
        if !secondary.is_empty() {
            label_col = label_col.child(muted(secondary, k))
        }
        let kind = if p.base.is_some() {
            "Variant"
        } else {
            "Original"
        };
        let mut line = bar()
            .key(format!("profile-{id}"))
            .gap(12.)
            .py(6.)
            .child(
                icon(
                    if p.base.is_some() {
                        &icons::PROJECTS
                    } else {
                        &icons::DNA
                    },
                    24.,
                )
                .color(k.c.icon_muted),
            )
            .child(label_col)
            .child(small(kind, k))
            .child(action(format!("open-{id}"), "Open", k, move |s, _| {
                s.open_dna(&id)
            }));
        if p.archived {
            line = line.child(action(
                format!("unarchive-{}", p.id),
                "Restore",
                k,
                move |s, _| {
                    s.open_dna(&pin.id);
                    if s.dna.current.is_some() {
                        s.dna_update(|p| p.archived = false)
                    }
                },
            ))
        } else if p.revision > 0 {
            line = line.child(action(
                format!("use-{}", p.id),
                format!("Use v{}", p.revision),
                k,
                move |s, _| s.use_dna_in_editor(pin.clone()),
            ))
        } else {
            line = line.child(small("Draft", k).w(62.))
        }
        let archived = p.archived;
        let anchor = format!("manage-{menu_id}");
        rows = rows
            .child(
                line.child(action(anchor.clone(), "Manage", k, move |_, tx| {
                    let id = menu_id.clone();
                    let menu = PopupMenu::new().items(
                        [
                            ("edit", "Edit details"),
                            ("copy", "Duplicate"),
                            ("history", "Version history"),
                            ("archive", if archived { "Restore" } else { "Archive" }),
                            ("delete", "Delete…"),
                        ]
                        .map(|(key, name)| PopupItem::new(key, name)),
                    );
                    tx.popup_menu(menu, anchor.as_str(), move |s: &mut Studio, choice, tx| {
                        let Some(choice) = choice else { return };
                        s.open_dna(&id);
                        if s.dna.current.as_ref().is_none_or(|p| p.id != id) {
                            return;
                        }
                        match choice {
                            "edit" => {
                                s.dna_form(Form::Details);
                                tx.focus("dna-field-0", false)
                            }
                            "copy" => s.dna_copy(false),
                            "archive" => {
                                s.dna_update(|p| p.archived = !archived);
                                if s.dna.error.is_none() {
                                    s.dna_list()
                                }
                            }
                            "delete" => {
                                s.dna.tab = Tab::History;
                                review::confirm_delete(s)
                            }
                            _ => s.dna.tab = Tab::History,
                        }
                    })
                })),
            )
            .child(separator(k));
    }
    lines()
        .h_full()
        .child(head)
        .child(separator(k))
        .children(message(s, k))
        .child(tabs.child(column().child(search)))
        .child(rows)
}
