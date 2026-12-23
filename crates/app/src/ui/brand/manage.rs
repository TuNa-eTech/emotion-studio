use super::*;
use crate::brand::Manage;
use emotion_library::brand::Pin;

pub(super) fn import(k: &Kit) -> El {
    action("brand-import", "Import kit", k, |_, t| {
        t.open_files(
            FileDialogOptions {
                title: "Choose a trusted kit with licensed assets".into(),
                ..Default::default()
            }
            .filter("Brand kit", &["json"]),
            |s: &mut Studio, files, _| {
                s.brand_run(|s| {
                    if let Some(paths) = files.map_err(|e| e.to_string())? {
                        let [path] = paths.as_slice() else {
                            return Err("Choose one package.".into());
                        };
                        let kit = s.brand_store().import(path)?;
                        s.brand_loaded(kit);
                    }
                    Ok(())
                })
            },
        )
    })
}

pub(super) fn asset(i: &Item, k: &Kit) -> El {
    let logo = !i.logo.is_empty();
    let has = !i.font.is_empty();
    let name = if logo {
        "Replace logo"
    } else if has {
        "Replace font"
    } else {
        "Attach font"
    };
    let id = i.id.clone();
    let mut row = line().child(action("brand-asset", name, k, move |_, t| {
        let opts = FileDialogOptions {
            title: "Choose an asset you have permission to use".into(),
            ..Default::default()
        };
        let opts = if logo {
            opts.filter("Logo", &["png"])
        } else {
            opts.filter("Font", &["ttf", "otf"])
        };
        let id = id.clone();
        t.open_files(opts, move |s: &mut Studio, files, _| {
            s.brand_run(|s| {
                let Some(files) = files.map_err(|e| e.to_string())? else {
                    return Ok(());
                };
                let [path] = files.as_slice() else {
                    return Err("Choose one file.".into());
                };
                let store = s.brand_store();
                let kit = s.brand.kit.as_ref().ok_or("Choose a kit.")?;
                let item = s
                    .brand
                    .editing
                    .as_mut()
                    .filter(|i| i.id == id)
                    .ok_or("Reopen the item.")?;
                if logo {
                    item.logo = store.import_logo(&kit.id, path)?
                } else {
                    item.font = store.import_font(&kit.id, path)?
                }
                s.brand.notice = Some("Asset ready. Save draft to keep the change.".into());
                Ok(())
            })
        })
    }));
    if has {
        row = row.child(action("brand-detach", "Remove font", k, |s, _| {
            if let Some(i) = &mut s.brand.editing {
                i.font.clear()
            }
        }))
    }
    row.child(
        small(
            if logo {
                "PNG"
            } else {
                "TTF or OTF / Use licensed fonts only"
            },
            k,
        )
        .wrap()
        .grow(1.)
        .min_w(0.),
    )
}

pub(super) fn toolbar(p: &Profile, k: &Kit) -> El {
    let mut bar = col()
        .w(196.)
        .gap(3.)
        .padding(12.)
        .fill(k.c.page)
        .radius(12.);
    bar = bar.child(heading("Manage kit", k).pb(4.));
    let nav = |key: &str, name: &str, glyph: &'static rune::Icon, cmd: &'static str| {
        let name = name.to_string();
        Button::new(name.clone())
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .label_with(move |font, color| {
                line()
                    .gap(10.)
                    .child(icon(glyph, 17.).color(color))
                    .child(text(name).font(font).color(color))
            })
            .on_press(move |s: &mut Studio, _: &mut Tx| {
                if cmd.is_empty() {
                    s.brand.edit(None)
                } else {
                    s.brand_run(|s| s.brand_manage(cmd))
                }
            })
            .build(k)
            .w_full()
            .key(key.to_string())
    };
    bar = bar.child(nav("brand-details", "Edit details", &icons::PENCIL, ""));
    if let Some(base) = &p.base {
        bar = bar
            .child(small(format!("Variant from v{}", base.revision), k).wrap())
            .child(nav("brand-sync", "Review updates", &icons::UNDO, "/sync"));
    }
    for (cmd, name, glyph) in [
        ("/history", "Version history", &icons::HISTORY),
        ("/variant", "New variant", &icons::PROJECTS),
        ("/copy", "Make a copy", &icons::COPY),
        ("/share", "Share kit", &icons::EXPORT),
        ("/delete", "Delete kit", &icons::TRASH),
    ] {
        if cmd == "/delete" {
            bar = bar.child(rule(k))
        }
        let locked = p.revision == 0 && matches!(cmd, "/copy" | "/variant" | "/share");
        let button = nav(&format!("brand-{}", &cmd[1..]), name, glyph, cmd);
        bar = bar.child(if locked {
            button.disabled(true).help("Save a version first")
        } else {
            button
        });
    }
    bar
}

pub(super) fn panel(s: &Studio, width: f32, k: &Kit) -> El {
    let b = &s.brand;
    let page = b.manage.as_ref().unwrap();
    let mut body = section(k);
    if let Manage::Trash(list) = page {
        body = body.child(heading("Deleted kits", k));
        if list.is_empty() {
            body = body.child(muted("Trash is empty.", k))
        }
        for (n, p) in list.iter().enumerate() {
            let id = p.id.clone();
            body = body.child(
                line()
                    .child(label(&p.name, k).min_w(0.).grow(1.))
                    .child(action(
                        format!("brand-restore-{n}"),
                        "Restore",
                        k,
                        move |s, _| {
                            s.brand_run(|s| {
                                let kit = s.brand_store().restore(&id)?;
                                s.brand_loaded(kit);
                                Ok(())
                            })
                        },
                    )),
            );
        }
        return body;
    }
    let p = b.kit.as_ref().unwrap();
    match page {
        Manage::Trash(_) => unreachable!(),
        Manage::Remove(id)=>{
            let Some(item)=p.items.iter().find(|i|&i.id==id) else{return muted("Item unavailable.",k)};
            let id=id.clone();
            body.child(heading("Remove this item from the draft?",k))
                .child(label(&item.name,k))
                .child(muted("Saved versions and timeline clips will stay unchanged.",k))
                .child(line().child(action("brand-remove-cancel","Cancel",k,|s,_|s.brand_back()))
                .child(Button::new("Remove item").variant(ButtonVariant::Danger).control_size(ControlSize::Large)
                    .on_press(move|s:&mut Studio|s.brand_run(|s|{
                        let mut kit=s.brand.kit.clone().ok_or("Kit unavailable.")?;
                        kit.items.retain(|i|i.id!=id);
                        s.accept_brand_draft(kit)?;
                        s.brand.manage=None;
                        Ok(())
                    })).build(k).key("brand-confirm-remove")))
        }
        Manage::Publish=>body.child(heading("Save this draft as a version?",k))
            .child(muted(format!("All {} items will become available in the editor. Project pins stay unchanged.",p.items.len()),k).wrap())
            .child(primary("brand-confirm-publish","Save version",k,|s,_|s.brand_run(|s|{
                s.brand_publish()?;
                s.brand.manage=None;
                Ok(())
            }))),
        Manage::Sources => crate::brand_sources::panel(s, width, k),
        Manage::Delete(n) => body
            .child(heading("Move this kit to trash?", k))
            .child(
                muted(
                    format!("{n} project pins and any linked variants lose access until you restore this kit. Existing timeline edits stay in place."),
                    k,
                )
                .wrap(),
            )
            .child(primary("brand-confirm-delete", "Move to trash", k, |s, _| {
                s.brand_run(|s| {
                    s.brand_store().trash(s.brand.kit.as_ref().ok_or("Choose a draft.")?)?;
                    s.refresh_brand_project();
                    s.brand.notice = Some("Kit moved to trash. Restore it from Trash.".into());
                    Ok(())
                })
            })),
        Manage::Fork(variant, name) => body
            .child(heading(if *variant { "Create a linked variant" } else { "Make an independent copy" }, k))
            .child(muted(format!("From saved v{} / Unpublished edits are excluded.", p.revision), k))
            .child(
                TextInput::new(name)
                    .label("Name")
                    .width(None)
                    .on_edit(|s: &mut Studio| {
                        let Some(Manage::Fork(_, name)) = &mut s.brand.manage else { unreachable!() };
                        name
                    })
                    .build(k)
                    .key("brand-fork-name"),
            )
            .child(primary("brand-fork", "Create draft", k, |s, _| {
                s.brand_run(|s| {
                    let Some(Manage::Fork(variant, name)) = &s.brand.manage else { return Ok(()) };
                    let kit = s.brand_store().fork(&s.brand.kit.as_ref().unwrap().pin(), &name.text, *variant)?;
                    s.brand_loaded(kit);
                    Ok(())
                })
            })),
        Manage::Share => {
            let pin = p.pin();
            body.child(label(format!("Share saved v{}", pin.revision), k))
                .child(
                    muted(
                        "Includes saved notes, rules, logos and fonts. Check for private text and confirm you may redistribute these assets. Chats and project pins stay here.",
                        k,
                    )
                    .wrap(),
                )
                .child(primary("brand-export", "Confirm rights and export", k, move |_, t| {
                    let pin = pin.clone();
                    t.save_file(
                        FileDialogOptions {
                            file_name: Some("brand-kit.json".into()),
                            ..Default::default()
                        },
                        move |s: &mut Studio, result, _| {
                            s.brand_run(|s| {
                                if let Some(path) = result.map_err(|e| e.to_string())? {
                                    s.brand_store().export(&pin, &path)?;
                                    s.brand_back();
                                    s.brand.notice = Some("Package saved.".into())
                                }
                                Ok(())
                            })
                        },
                    )
                }))
        }
        Manage::History(pins, latest) => {
            body = body.child(heading("Project defaults", k));
            if pins.is_empty() {
                body = body.child(muted("No project pins.", k))
            }
            for (name, pin) in pins {
                body = body.child(label(format!("{name} / v{}", pin.revision), k))
            }
            body = body.child(heading("Saved versions", k));
            if p.revision == 0 {
                body = body.child(muted("No saved versions yet.", k))
            }
            if *latest < p.revision {
                body = body.child(action("brand-newer", "Newer versions", k, |s, _| {
                    if let Some(Manage::History(_, n)) = &mut s.brand.manage {
                        *n = n.saturating_add(20)
                    }
                }))
            }
            if *latest > 20 {
                body = body.child(action("brand-older", "Older versions", k, |s, _| {
                    if let Some(Manage::History(_, n)) = &mut s.brand.manage {
                        *n = n.saturating_sub(20)
                    }
                }))
            }
            for revision in (1..=*latest).rev().take(20) {
                let pin = Pin { id: p.id.clone(), revision };
                let use_pin = pin.clone();
                body = body.child(
                    line()
                        .child(label(format!("v{revision}"), k).grow(1.))
                        .child(action(format!("brand-compare-{revision}"), "Compare with draft", k, move |s, _| {
                            s.brand_run(|s| {
                                s.brand.manage = Some(Manage::Compare(Box::new(s.brand_store().version(&pin)?)));
                                Ok(())
                            })
                        }))
                        .child(action(format!("brand-version-{revision}"), "Use", k, move |s, _| s.brand_use(use_pin.clone(), false))),
                );
            }
            body
        }
        Manage::Compare(v) => {
            let rev = v.revision;
            differences(body.child(label(format!("Draft → v{rev}"), k)), p, v, k)
                .child(muted("Replacing the draft discards unpublished changes. Project pins stay unchanged.", k).wrap())
                .child(primary("brand-revert", "Replace draft", k, move |s, _| {
                    s.brand_run(|s| {
                        let kit = s.brand_store().restore_version(s.brand.kit.as_ref().unwrap(), rev)?;
                        s.brand_loaded(kit);
                        Ok(())
                    })
                }))
        }
        Manage::Sync(sync, take) => {
            let rev = sync.next.base.as_ref().unwrap().revision;
            body = body.child(label(format!("Update from base v{rev}"), k));
            if p.base == sync.next.base {
                return body.child(muted("Already up to date.", k));
            }
            for (i, c) in sync.conflicts.iter().enumerate() {
                body = body.child(label(&c.field, k)).child(small(format!("Local / {}\nIncoming / {}", c.local, c.incoming), k).wrap()).child(toggle(
                    format!("brand-conflict-{i}"),
                    if take.contains(&i) { "Use incoming" } else { "Keep local" },
                    take.contains(&i),
                    k,
                    move |s, _| {
                        if let Some(Manage::Sync(_, set)) = &mut s.brand.manage
                            && !set.remove(&i)
                        {
                            set.insert(i);
                        }
                    },
                ))
            }
            let selected = take.iter().copied().collect::<Vec<_>>();
            match sync.as_ref().clone().resolve(&selected) {
                Err(e) => body.child(muted(e, k).wrap()),
                Ok(next) => differences(body, p, &next, k).child(primary("brand-update", "Update draft", k, move |s, _| {
                    s.brand_run(|s| {
                        s.accept_brand_draft(next.clone())?;
                        s.brand.manage = None;
                        Ok(())
                    })
                })),
            }
        }
    }
}

fn differences(mut body: El, p: &Profile, next: &Profile, k: &Kit) -> El {
    if p.name != next.name || p.tags != next.tags {
        body = body.child(label(
            format!("{} / {} → {} / {}", p.name, p.tags, next.name, next.tags),
            k,
        ))
    }
    let mut changes = 0;
    for item in &p.items {
        let other = next.items.iter().find(|i| i.id == item.id);
        if other == Some(item) {
            continue;
        }
        changes += 1;
        body = body
            .child(small(format!("Before / {}", crate::brand_chat::describe(item)), k).wrap())
            .child(label(
                other.map_or("Removed".into(), |i| {
                    format!("After / {}", crate::brand_chat::describe(i))
                }),
                k,
            ))
    }
    for item in next
        .items
        .iter()
        .filter(|i| !p.items.iter().any(|old| i.id == old.id))
    {
        changes += 1;
        body = body.child(label(
            format!("Added / {}", crate::brand_chat::describe(item)),
            k,
        ))
    }
    body.child(muted(format!("{changes} item changes"), k))
}
