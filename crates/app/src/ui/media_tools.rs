//! Source switcher, per-source tools, folder tree and actions on the selection.
use super::icons;
use crate::browser::{MediaSource, MediaSource::*, Order, Usage};
use crate::catalog::GROUPS;
use crate::importer::Then;
use crate::media::Filter;
use crate::projects::count;
use crate::studio::Studio;
use emotion_project::MediaFolders;
use rune::{
    DragPayload, El, Icon, Key, PayloadHoverPhase, PopupItem, PopupMenu, Tx, col, icon, row, text,
};
use rune_kit::{IconButton, IconButtonVariant, Kit, SegmentedControl, TextInput};

pub fn action(
    key: impl Into<String>,
    label: &'static str,
    glyph: &'static Icon,
    k: &Kit,
    f: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    IconButton::new(glyph)
        .variant(IconButtonVariant::Ghost)
        .side(26.)
        .help(label)
        .on_press(f)
        .build(k)
        .key(key.into())
        .label(label)
}
fn link(name: impl Into<String>, k: &Kit, f: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    let name = name.into();
    rune_kit::Button::new(name.clone())
        .variant(rune_kit::ButtonVariant::Ghost)
        .on_press(f)
        .build(k)
        .key(name)
}

pub fn sources(s: &Studio, wide: bool, k: &Kit) -> El {
    let source = s.media.browser.source;
    if !wide {
        return row().w_full().px(10.).pb(6.).child(
            SegmentedControl::new(
                &MediaSource::ALL.map(MediaSource::name),
                Some(source as usize),
            )
            .label("Media source")
            .key("media-source")
            .width(None)
            .on_pick(|s: &mut Studio, i, tx| s.media.browser.switch(MediaSource::ALL[i], tx))
            .build(k)
            .grow(1.)
            .min_w(0.),
        );
    }
    let font = k.ty.small;
    let entries = MediaSource::ALL.map(|item| {
        let glyph = match item {
            Project => &icons::MEDIA,
            Library => &icons::PROJECTS,
            Catalog => &icons::LOGO,
        };
        rune_kit::Button::new(item.name())
            .variant(rune_kit::ButtonVariant::Ghost)
            .pressed(item == source)
            .label_with(move |_, color| {
                col()
                    .center()
                    .gap(4.)
                    .child(icon(glyph, 19.).color(color))
                    .child(text(item.name()).font(font).color(color))
            })
            .on_press(move |s: &mut Studio, tx: &mut Tx| s.media.browser.switch(item, tx))
            .build(k)
            .key(format!("source-{}", item.name()))
            .w_full()
            .h(56.)
    });
    col()
        .key("sources")
        .w(88.)
        .h_full()
        .px(6.)
        .pt(3.)
        .gap(4.)
        .children(entries)
}

pub fn add_button(k: &Kit) -> El {
    const ADD: &str = "import";
    IconButton::new(&icons::PLUS)
        .variant(IconButtonVariant::Ghost)
        .side(28.)
        .help("Import files or folders, add fonts, or create a folder")
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            let new_folder = if s.media.browser.source == Project {
                "New folder"
            } else {
                "New folder in Project"
            };
            let menu = PopupMenu::new()
                .item(PopupItem::new("import-files", "Import files…"))
                .item(PopupItem::new("import-folder", "Import folder…"))
                .item(PopupItem::new("add-fonts", "Add fonts…"))
                .separator()
                .item(PopupItem::new("new-media-folder", new_folder));
            tx.popup_menu(menu, ADD, |s: &mut Studio, picked, tx| match picked {
                Some("import-files") => s.choose_media(Then::Nothing, tx),
                Some("import-folder") => s.choose_media_folder(tx),
                Some("add-fonts") => s.pick_font(crate::fonts::picker::Target::Media, tx),
                Some("new-media-folder") => {
                    if s.media.browser.source != Project {
                        s.media.browser.switch(Project, tx);
                    }
                    s.start_folder(None);
                }
                _ => {}
            });
        })
        .build(k)
        .key(ADD)
        .label("Add media or create a folder")
}

fn filter(s: &mut Studio, tx: &mut Tx) {
    let b = &s.media.browser;
    let q = b.query();
    let mut menu = PopupMenu::new()
        .items(Filter::ALL.map(|f| PopupItem::new(f.name(), f.name()).checked(f == q.filter)))
        .separator();
    for (usage, name) in [
        (Usage::Any, "Any use"),
        (Usage::Used, "Used"),
        (Usage::Unused, "Not used"),
        (Usage::Missing, "Missing"),
    ] {
        if usage != Usage::Missing || b.source == Project {
            menu = menu.item(PopupItem::new(name, name).checked(q.usage == usage));
        }
    }
    if b.source == Library {
        menu = menu
            .separator()
            .item(PopupItem::new("every", "All projects").checked(q.scope.is_none()));
        for p in &s.projects.entries {
            if let Some(title) = &p.title {
                menu = menu.item(
                    PopupItem::new(format!("project-{}", p.id), title.clone())
                        .checked(q.scope.as_ref() == Some(&p.id)),
                );
            }
        }
    }
    tx.popup_menu(menu, "filter-media", |s: &mut Studio, result, _| {
        let Some(key) = result else { return };
        let b = &mut s.media.browser;
        b.reset_selection();
        let q = b.query_mut();
        if let Some(f) = Filter::ALL.into_iter().find(|f| f.name() == key) {
            q.filter = f;
        } else if key == "every" || key.starts_with("project-") {
            q.scope = key.strip_prefix("project-").map(str::to_owned);
        } else {
            q.usage = match key {
                "Used" => Usage::Used,
                "Not used" => Usage::Unused,
                "Missing" => Usage::Missing,
                _ => Usage::Any,
            };
        }
    });
}
fn order(s: &mut Studio, tx: &mut Tx) {
    let choices = [
        (Order::Used, "Most used first"),
        (Order::Name, "Name A–Z"),
        (Order::Newest, "Newest first"),
    ];
    let menu = PopupMenu::new().items(
        choices.map(|(o, n)| PopupItem::new(n, n).checked(s.media.browser.query().order == o)),
    );
    tx.popup_menu(menu, "order-media", move |s: &mut Studio, key, _| {
        if let Some((order, _)) = choices.into_iter().find(|(_, n)| Some(*n) == key) {
            s.media.browser.query_mut().order = order;
        }
    });
}
pub fn toolbar(s: &Studio, n: usize, k: &Kit) -> El {
    let b = &s.media.browser;
    let q = b.query();
    let search = TextInput::new(&q.search)
        .label("Search media")
        .placeholder(match b.source {
            Project => "Search this project",
            Library => "Search library",
            Catalog => "Search catalog",
        })
        .leading_icon(&icons::SEARCH)
        .width(None)
        .on_edit(|s: &mut Studio| {
            s.media.browser.reset_selection();
            &mut s.media.browser.query_mut().search
        });
    let search = if q.search.text.is_empty() {
        search
    } else {
        search.clear_button()
    };
    let active = q.scope.is_some() || q.usage != Usage::Any || q.filter != Filter::All;
    let tools = row()
        .w_full()
        .center_y()
        .gap(2.)
        .child(search.build(k).key("search-media").grow(1.).min_w(0.));
    let tools = if b.source == Catalog {
        tools
    } else {
        let f = action("filter-media", "Filter files", &icons::RULES, k, filter);
        tools
            .child(if active { f.fill(k.c.pressed) } else { f })
            .child(action("order-media", "Sort files", &icons::DOWN, k, order))
    };
    let mut sub = row().w_full().center_y().h(28.);
    if b.source == Catalog {
        let category = rune_kit::Button::new(GROUPS[q.group])
            .variant(rune_kit::ButtonVariant::Outline)
            .trailing(icon(&icons::DOWN, 12.).color(k.c.text_muted))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                let menu = PopupMenu::new().items(GROUPS.map(|g| {
                    PopupItem::new(g, g).checked(g == GROUPS[s.media.browser.query().group])
                }));
                tx.popup_menu(menu, "catalog-group", |s: &mut Studio, p, tx| {
                    if let Some(i) = GROUPS.iter().position(|g| Some(*g) == p) {
                        s.media.browser.reset_selection();
                        s.media.browser.query_mut().group = i;
                        tx.scroll_to("media-list", 0., 0.);
                    }
                });
            })
            .build(k)
            .key("catalog-group")
            .label("Category");
        sub = sub.gap(8.).child(category);
    }
    let label = match b.source {
        Catalog => count(n as u64, "design"),
        Library if b.index.skipped > 0 => {
            format!("{} · {} skipped", count(n as u64, "file"), b.index.skipped)
        }
        Library | Project => count(n as u64, "file"),
    };
    sub = sub.child(
        text(label)
            .font(k.ty.small)
            .color(k.c.text_muted)
            .grow(1.)
            .min_w(0.)
            .truncate(),
    );
    if b.source == Project {
        sub = sub.child(
            SegmentedControl::new(
                &["Folders", "All media"],
                Some(usize::from(b.directory.is_none())),
            )
            .label("Show files as")
            .key("media-view")
            .width(Some(168.))
            .on_pick(|s: &mut Studio, i, _| s.in_folder((i == 0).then(String::new)))
            .build(k),
        );
    }
    if b.source == Library {
        sub = sub.child(action(
            "refresh-library",
            "Refresh library",
            &icons::HISTORY,
            k,
            |s, tx| s.media.browser.switch(Library, tx),
        ));
    }
    let mut all = col()
        .key("media-tools")
        .w_full()
        .gap(5.)
        .child(tools)
        .child(sub);
    if active {
        let scope = q
            .scope
            .as_ref()
            .and_then(|id| s.projects.title(id))
            .unwrap_or_default();
        let usage = match q.usage {
            Usage::Any => "",
            Usage::Used => "Used",
            Usage::Unused => "Unused",
            Usage::Missing => "Missing",
        };
        all = all.child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(format!("{}  {usage}  {scope}", q.filter.name()))
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate()
                        .min_w(0.)
                        .grow(1.),
                )
                .child(link("Reset", k, |s, _| {
                    let b = &mut s.media.browser;
                    b.reset_selection();
                    let q = b.query_mut();
                    q.scope = None;
                    q.filter = Filter::All;
                    q.usage = Usage::Any;
                })),
        );
    }
    if b.source == Project {
        let missing = s
            .history
            .project()
            .assets
            .iter()
            .filter(|a| s.media.is_missing(&a.id))
            .count();
        if missing > 0 && q.usage != Usage::Missing {
            all = all.child(link(format!("{missing} missing · Show"), k, |s, _| {
                s.in_folder(None);
                let q = s.media.browser.query_mut();
                q.search = Default::default();
                q.filter = Filter::All;
                q.usage = Usage::Missing;
            }));
        }
        if let Some(n) = &b.naming {
            let field = rune_kit::TextInput::new(&n.edit)
                .width(None)
                .height(28.)
                .label("Folder name")
                .placeholder("Folder name")
                .on_edit_opt(|s: &mut Studio| s.media.browser.naming.as_mut().map(|n| &mut n.edit))
                .on_submit(|s: &mut Studio, _: &mut Tx| s.finish_folder())
                .on_key(|s: &mut Studio, event, _: &mut Tx| {
                    if event.key == Key::Escape {
                        s.media.browser.naming = None;
                        true
                    } else {
                        false
                    }
                })
                .build(k)
                .key("media-folder-name")
                .grow(1.)
                .min_w(0.);
            all = all.child(
                row()
                    .w_full()
                    .h(30.)
                    .center_y()
                    .child(field)
                    .child(action(
                        "save-folder",
                        "Save folder",
                        &icons::CHECK,
                        k,
                        |s, _| s.finish_folder(),
                    ))
                    .child(action(
                        "cancel-folder",
                        "Cancel",
                        &icons::CLOSE,
                        k,
                        |s, _| s.media.browser.naming = None,
                    )),
            );
        }
    }
    all
}

struct FolderDrag(String);
fn folder(s: &Studio, path: &str, k: &Kit) -> El {
    let b = &s.media.browser;
    let current = b.directory.as_deref() == Some(path);
    let name = if path.is_empty() {
        "This project"
    } else {
        path.rsplit('/').next().unwrap()
    };
    let depth = if path.is_empty() {
        0
    } else {
        path.split('/').count().min(7)
    };
    let key = path.to_owned();
    let mut line = k
        .interactive(row())
        .key(format!("directory-{path}"))
        .label(name.to_string())
        .role("treeitem")
        .w_full()
        .h(28.)
        .radius(6.)
        .gap(5.)
        .center_y()
        .pl(5. + depth as f32 * 12.)
        .child(
            icon(
                if current {
                    &icons::FOLDER_OPEN
                } else {
                    &icons::FOLDER
                },
                15.,
            )
            .color(k.c.text_muted),
        )
        .child(
            text(name.to_owned())
                .truncate()
                .min_w(0.)
                .grow(1.)
                .font(k.ty.small)
                .color(k.c.text_base),
        )
        .on_press({
            let key = key.clone();
            move |s: &mut Studio| s.in_folder(Some(key.clone()))
        })
        .on_drawn_layout({
            let key = key.clone();
            move |s: &mut Studio, r| {
                s.media.browser.folder_rects.insert(key.clone(), r);
            }
        })
        .accepts_payload(|_: &Studio, p| p.is::<FolderDrag>())
        .on_payload_hover({
            let key = key.clone();
            move |s: &mut Studio, h, _| {
                if h.phase() == PayloadHoverPhase::Leave {
                    s.media.browser.target = None;
                } else {
                    s.media.browser.target = Some(key.clone());
                }
            }
        })
        .on_payload_drop({
            let key = key.clone();
            move |s: &mut Studio, h, _, _| {
                if let Some(FolderDrag(from)) = h.downcast_ref::<FolderDrag>() {
                    s.change_folder(Some(from), &key, from.rsplit('/').next());
                }
                s.media.browser.target = None;
            }
        });
    if !path.is_empty() {
        let menu = key.clone();
        line = line
            .draggable(move |_: &Studio| Some(DragPayload::new(FolderDrag(key.clone()))))
            .child(action(
                format!("manage-{path}"),
                "Folder actions",
                &icons::MORE,
                k,
                move |_, tx| {
                    let menu = menu.clone();
                    tx.popup_menu(
                        PopupMenu::new()
                            .item(PopupItem::new("rename", "Rename folder"))
                            .item(PopupItem::new("remove", "Remove folder, keep contents")),
                        format!("manage-{menu}"),
                        move |s: &mut Studio, item, _| match item {
                            Some("rename") => s.start_folder(Some(menu)),
                            Some("remove") => {
                                s.change_folder(Some(&menu), MediaFolders::parent(&menu), None)
                            }
                            _ => {}
                        },
                    );
                },
            ));
    }
    if current {
        line = line.fill(k.c.pressed);
    }
    if b.target.as_deref() == Some(path)
        || s.media
            .held
            .as_ref()
            .and_then(|h| b.folder_at(h.at))
            .as_deref()
            == Some(path)
    {
        line = line.border(1., k.c.icon_accent);
    }
    line
}
pub fn tree(s: &Studio, k: &Kit) -> Option<El> {
    let b = &s.media.browser;
    if b.source != Project || b.directory.is_none() {
        return None;
    }
    let rows = s
        .history
        .project()
        .folders
        .paths
        .iter()
        .map(|p| folder(s, p, k));
    Some(
        col()
            .key("folder-tree")
            .w_full()
            .child(folder(s, "", k))
            .children(rows),
    )
}
pub fn move_menu(s: &mut Studio, tx: &mut Tx) {
    let items = s
        .history
        .project()
        .folders
        .paths
        .iter()
        .map(|p| PopupItem::new(p.clone(), p.clone()));
    let menu = PopupMenu::new()
        .item(PopupItem::new("/", "This project"))
        .items(items);
    let ids: Vec<_> = s.media.browser.selected.iter().cloned().collect();
    tx.popup_menu(menu, "move-files", move |s: &mut Studio, item, _| {
        if let Some(to) = item {
            s.move_files(&ids, to.trim_start_matches('/'));
        }
    });
}
/// Says what goes with the files: their clips and the pictures of the cover.
fn delete_label(files: usize, clips: usize, layers: usize) -> String {
    let mut label = format!("Delete {}", count(files as u64, "file"));
    for (n, what) in [(clips, "clip"), (layers, "cover layer")] {
        if n > 0 {
            label += &format!(" + {}", count(n as u64, what));
        }
    }
    label
}

pub fn footer(s: &Studio, k: &Kit) -> El {
    let b = &s.media.browser;
    let n = b.selected.len();
    let row = row()
        .key("media-actions")
        .w_full()
        .gap(3.)
        .h(32.)
        .center_y();
    if !b.confirm.is_empty() {
        let p = s.history.project();
        // Text stays when its font goes.
        let is_font = |id: &str| p.asset(id).is_some_and(|a| a.font().is_some());
        let gone = b.confirm.iter().filter(|id| !is_font(id));
        let clips = gone.map(|id| p.uses(id).count()).sum::<usize>();
        let gone = |a: &&str| !is_font(a) && b.confirm.iter().any(|id| id == a);
        let all = p.used_assets().filter(gone).count();
        let mut label = delete_label(n, clips, all - clips);
        if p.used_assets()
            .any(|a| is_font(a) && b.confirm.iter().any(|id| id == a))
        {
            label += ", text uses Inter";
        }
        return row
            .child(link(label, k, |s, _| s.confirm_delete()))
            .child(link("Cancel", k, |s, _| s.media.browser.confirm.clear()));
    }
    if n == 0 {
        return match b.source {
            Project => row
                .center()
                .child(link("Drop files here or import", k, |s, tx| {
                    s.choose_media(Then::Nothing, tx)
                })),
            Library => row.center().child(
                text("Select a file to reuse it")
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            ),
            Catalog => row.center().child(
                text("Select a design to preview")
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            ),
        };
    }
    let mut row = row.child(
        text(if b.source == Catalog {
            b.selected
                .first()
                .and_then(|id| b.variant(id))
                .map(|v| v.name())
                .unwrap_or_default()
        } else {
            format!("{n} selected")
        })
        .font(k.ty.small)
        .color(k.c.text_muted)
        .grow(1.)
        .min_w(0.)
        .truncate(),
    );
    if n == 1 {
        row = row.child(action(
            "show-media",
            "Preview · Space",
            &icons::EYE,
            k,
            |s, _| {
                if let Some(id) = s.media.browser.selected.last().cloned() {
                    s.open_viewer(&id);
                }
            },
        ));
    }
    row = row
        .child(action(
            "into-timeline",
            "Add to timeline",
            &icons::PLUS,
            k,
            |s, _| {
                s.use_selection(Then::Add {
                    track: None,
                    at: s.timeline.playhead(),
                })
            },
        ))
        .child(action(
            "into-chat",
            "Add to chat",
            &icons::CHAT,
            k,
            |s, _| s.use_selection(Then::Mention),
        ));
    match b.source {
        Project => {
            row = row
                .child(action(
                    "move-files",
                    "Move to folder",
                    &icons::FOLDER,
                    k,
                    move_menu,
                ))
                .child(action(
                    "delete-files",
                    "Delete media",
                    &icons::TRASH,
                    k,
                    |s, _| s.request_delete(),
                ))
        }
        Library => {
            row = row.child(action(
                "into-project",
                "Import into project",
                &icons::IMPORT,
                k,
                |s, _| s.use_selection(Then::Nothing),
            ))
        }
        _ => {}
    }
    row.child(action(
        "clear-media",
        "Clear selection",
        &icons::CLOSE,
        k,
        |s, _| s.media.browser.reset_selection(),
    ))
}

#[cfg(test)]
mod tests {
    use super::delete_label;

    #[test]
    fn deleting_files_says_what_goes_with_them() {
        assert_eq!(delete_label(1, 0, 0), "Delete 1 file");
        assert_eq!(delete_label(2, 3, 0), "Delete 2 files + 3 clips");
        assert_eq!(delete_label(1, 0, 1), "Delete 1 file + 1 cover layer");
        assert_eq!(
            delete_label(1, 1, 2),
            "Delete 1 file + 1 clip + 2 cover layers"
        );
    }
}
