use std::time::SystemTime;

use emotion_library::Entry;
use rune::{
    El, Key, PopupAnchor, PopupItem, PopupMenu, ScrollSpec, SurfaceFit, Tx, col, el, row, text,
    text_input,
};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, TextInput, glyphs,
};

use super::{fold_button, icons};
use crate::layout::{PANEL_HEAD, Panel, Zone};
use crate::projects::age;
use crate::studio::Studio;
use crate::theme::{STAGE, Theme};

/// Sits on the page itself, without a card.
pub fn view(s: &Studio, zone: Zone, k: &Kit) -> El {
    let side = col()
        .key("sidebar")
        .role("navigation")
        .label("Projects")
        .w(zone.size)
        .h_full();
    let fold = fold_button(Panel::Sidebar, "projects", &icons::SIDEBAR, zone.open, k);
    if !zone.open {
        let new = IconButton::new(&glyphs::PLUS)
            .variant(IconButtonVariant::Ghost)
            .side(28.0)
            .help("New project")
            .on_press(|s: &mut Studio| {
                // The new project's name is typed in its row.
                s.set_open(Panel::Sidebar, true);
                s.new_project();
            })
            .build(k)
            .key("new-project");
        return side
            .items_center()
            .child(row().h(PANEL_HEAD).center_y().child(fold))
            .child(new)
            .child(el().grow(1.0))
            .child(settings(k));
    }
    let head = row()
        .w_full()
        .h(PANEL_HEAD)
        .pl(8.0)
        .center_y()
        .child(
            text("Projects")
                .grow(1.0)
                .font(k.ty.ui_medium)
                .color(k.c.text_muted),
        )
        .child(fold);
    let new = Button::new("New project")
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Large)
        .icon(&glyphs::PLUS)
        .on_press(Studio::new_project)
        .build(k)
        .key("new-project")
        .w_full();
    let search = TextInput::new(&s.projects.search)
        .label("Search projects")
        .placeholder("Search projects")
        .leading_icon(k.glyph.search)
        .width(None)
        .on_edit(|s: &mut Studio| &mut s.projects.search);
    let search = if s.projects.search.text.is_empty() {
        search
    } else {
        search.clear_button()
    };
    let search = search.build(k).key("search-projects");
    side.gap(8.0)
        .child(head)
        .child(new)
        .child(search)
        .child(list(s, k))
        .child(settings(k))
}

fn list(s: &Studio, k: &Kit) -> El {
    let (pinned, others) = s.projects.found();
    let list = col()
        .key("projects")
        .role("list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .scroll(ScrollSpec::default());
    if pinned.is_empty() && others.is_empty() {
        return list.child(
            text("No matching projects.")
                .px(8.0)
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    }
    let label = |title: &'static str| {
        text(title)
            .px(8.0)
            .pt(6.0)
            .pb(2.0)
            .font(k.ty.small)
            .color(k.c.text_muted)
    };
    let titled = !pinned.is_empty();
    list.children(titled.then(|| label("Pinned")))
        .children(pinned.into_iter().map(|e| project(s, e, true, k)))
        .children((titled && !others.is_empty()).then(|| label("Others")))
        .children(others.into_iter().map(|e| project(s, e, false, k)))
}

fn project(s: &Studio, entry: &Entry, pinned: bool, k: &Kit) -> El {
    let id = entry.id.clone();
    let open = s.projects.open == id;
    let thumbnail = el()
        .size(44.0, 25.0)
        .radius(5.0)
        .clip_rounded(5.0)
        .fill(STAGE)
        .a11y_hidden();
    let thumbnail = match s.projects.thumbnail(&id) {
        Some(pixels) => thumbnail.child(el().w_full().h_full().pixels_fit(pixels, SurfaceFit::Fit)),
        None => thumbnail,
    };
    let more = format!("more-{id}");
    let base = row()
        .key(format!("project-{id}"))
        .w_full()
        .h(44.0)
        .px(8.0)
        .gap(8.0)
        .radius(10.0)
        .center_y()
        .hover_group()
        .child(thumbnail);
    let base = if open { base.fill(k.c.pressed) } else { base };

    if let Some((_, edit)) = s.projects.renaming.as_ref().filter(|(r, _)| *r == id) {
        return base.child(
            text_input(edit, k.ty.ui)
                .single_line()
                .key("rename")
                .label("Project name")
                .grow(1.0)
                .min_w(0.0)
                .color(k.c.text_base)
                .caret(k.c.text_base, k.selection())
                .on_edit_opt(|s: &mut Studio| s.projects.renaming.as_mut().map(|(_, e)| e))
                .on_submit(|s: &mut Studio, _: &mut Tx| s.finish_renaming())
                .on_focus_change(|s: &mut Studio, focused, _: &mut Tx| {
                    if !focused {
                        s.finish_renaming();
                    }
                })
                .on_input_key(|s: &mut Studio, event, _: &mut Tx| {
                    let cancel = event.key == Key::Escape;
                    if cancel {
                        s.projects.renaming = None;
                    }
                    cancel
                }),
        );
    }

    let readable = entry.title.is_some();
    let title = entry.title.clone().unwrap_or_else(|| id.clone());
    let when = if readable {
        age(entry.modified, SystemTime::now())
    } else {
        "Can't be read".into()
    };
    let names = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(title.clone())
                .w_full()
                .truncate()
                .font(k.ty.ui_compact)
                .color(k.c.text_base),
        )
        .child(text(when).font(k.ty.small).color(k.c.text_muted));
    let menu_button = IconButton::new(&icons::MORE)
        .variant(IconButtonVariant::Ghost)
        .side(24.0)
        .label(format!("Actions for {title}"))
        .on_press({
            let (id, anchor) = (id.clone(), more.clone());
            move |_: &mut Studio, tx: &mut Tx| menu(&id, pinned, readable, anchor.as_str(), tx)
        })
        .build(k)
        .key(more)
        .group_opacity(0.0, 1.0);
    k.interactive(base)
        .role("listitem")
        .label(title)
        .on_press({
            let id = id.clone();
            move |s: &mut Studio| s.open_project(&id)
        })
        .on_secondary_press(move |_: &mut Studio, press, tx: &mut Tx| {
            menu(&id, pinned, readable, press, tx)
        })
        .child(names)
        .child(menu_button)
}

/// Opens a project's menu. A project that cannot be read can only be thrown away.
fn menu(id: &str, pinned: bool, readable: bool, at: impl Into<PopupAnchor>, tx: &mut Tx) {
    let pin = if pinned { "Unpin" } else { "Pin" };
    let menu = PopupMenu::new()
        .item(PopupItem::new("pin", pin).enabled(readable))
        .item(PopupItem::new("rename", "Rename").enabled(readable))
        .item(PopupItem::new("duplicate", "Duplicate").enabled(readable))
        .separator()
        .item(PopupItem::new("trash", "Move to Trash"));
    let id = id.to_owned();
    tx.popup_menu(menu, at, move |s: &mut Studio, picked, _| match picked {
        Some("pin") => s.toggle_pin(&id),
        Some("rename") => s.start_renaming(&id),
        Some("duplicate") => s.duplicate_project(&id),
        Some("trash") => s.trash_project(&id),
        _ => {}
    });
}

fn settings(k: &Kit) -> El {
    row().key("settings-row").h(PANEL_HEAD).center_y().child(
        IconButton::new(&icons::SETTINGS)
            .variant(IconButtonVariant::Ghost)
            .side(28.0)
            .help("Settings")
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                let menu = PopupMenu::new().items(Theme::ALL.map(|theme| {
                    PopupItem::new(theme.title(), theme.title()).checked(theme == s.theme)
                }));
                tx.popup_menu(menu, "settings", |s: &mut Studio, picked, _| {
                    let theme = Theme::ALL.into_iter().find(|t| Some(t.title()) == picked);
                    if let Some(theme) = theme {
                        s.set_theme(theme);
                    }
                });
            })
            .build(k)
            .key("settings"),
    )
}
