//! The home page: say what to make, or go on with something.

use std::time::SystemTime;

use emotion_library::Entry;
use rune::{El, Icon, Tx, col, el, icon, row, text, text_input};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use super::page::{GAP, grid, heading, muted, room, sheet, small, tile, title};
use super::{icons, sidebar};
use crate::pages::Page;
use crate::projects::age;
use crate::shelf::name;
use crate::studio::Studio;

/// Projects the page shows.
const RECENT: usize = 8;

pub fn view(s: &Studio, width: f32, k: &Kit) -> El {
    let room = room(width);
    let top = col()
        .w_full()
        .pt(24.0)
        .gap(6.0)
        .items_center()
        .child(
            text("What do you want to make?")
                .font(title(k))
                .color(k.c.text_base),
        )
        .child(muted(
            "Describe your video. The agent makes a first version you can edit.",
            k,
        ));
    let ways = [
        start(
            &icons::PLUS,
            "Blank project",
            "Start from an empty timeline",
            "blank",
            k,
            |s, _| s.new_project(),
        ),
        start(
            &icons::IMPORT,
            "Import projects",
            "Copy projects from another folder",
            "home-import",
            k,
            |s, _| s.go(Page::Import),
        ),
        start(
            &icons::PROJECTS,
            "All projects",
            "Search, sort and organize",
            "home-all",
            k,
            |s, _| s.go(Page::Projects),
        ),
    ];
    let side = ((room - 2.0 * GAP) / 3.0).floor();
    let ways = row().gap(GAP).children(ways.map(|way| way.w(side)));
    let shelf = &s.projects.shelf;
    let mut recent = shelf.sorted(&s.projects.entries);
    recent.retain(|e| !shelf.is_archived(&e.id));
    recent.truncate(RECENT);
    let recent = col()
        .w_full()
        .gap(12.0)
        .child(heading("Recent projects", k))
        .child(projects(s, &recent, room, k));
    sheet(
        Page::Home,
        vec![top],
        vec![idea(s, k), ways, recent],
        width,
        k,
    )
}

/// The field for a new video.
fn idea(s: &Studio, k: &Kit) -> El {
    let empty = s.pages.idea.text.trim().is_empty();
    let field = text_input(&s.pages.idea, k.ty.ui)
        .key("idea")
        .label("What to make")
        .placeholder(
            "A 15 second intro for my coffee shop, warm colors",
            k.c.text_muted,
        )
        .w_full()
        .min_h(64.0)
        .max_h(160.0)
        .px(16.0)
        .pt(14.0)
        .pb(4.0)
        .color(k.c.text_base)
        .caret(k.c.text_base, k.selection())
        .on_edit(|s: &mut Studio| &mut s.pages.idea)
        .on_submit(|s: &mut Studio, _: &mut Tx| s.start_idea());
    let go = Button::new("Make it")
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Large)
        .disabled(empty || s.chat.is_working())
        .on_press(Studio::start_idea)
        .build(k)
        .key("start-idea");
    col()
        .w_full()
        .radius(16.0)
        .border(1.0, k.c.border_base)
        .child(field)
        .child(
            row()
                .w_full()
                .px(12.0)
                .pb(12.0)
                .center_y()
                .child(small(format!("{} makes it", s.chat.choice.agent.name()), k).px(4.0))
                .child(el().grow(1.0))
                .child(go),
        )
}

fn start(
    glyph: &'static Icon,
    title: &'static str,
    hint: &'static str,
    key: &'static str,
    k: &Kit,
    press: fn(&mut Studio, &mut Tx),
) -> El {
    k.interactive(tile(k))
        .key(key)
        .role("button")
        .label(title)
        .px(16.0)
        .py(14.0)
        .gap(4.0)
        .on_press(press)
        .child(icon(glyph, 18.0).color(k.c.icon_accent).a11y_hidden())
        .child(heading(title, k).mt(4.0))
        .child(small(hint, k).wrap())
}

/// Projects as pictures.
pub fn projects(s: &Studio, entries: &[&Entry], room: f32, k: &Kit) -> El {
    let now = SystemTime::now();
    grid(room, 200.0, entries.len(), |i, width| {
        let entry = entries[i];
        let id = entry.id.clone();
        let title = name(entry).to_owned();
        let when = match entry.title.is_some() {
            true => age(entry.modified, now),
            false => "Can't be read".into(),
        };
        let folder = s.projects.shelf.folder_of(&id);
        let facts = match folder {
            Some(folder) => format!("{when} · {}", folder.name),
            None => when,
        };
        let picture = sidebar::picture(s, &id, [width, (width * 9.0 / 16.0).round()], 10.0);
        k.interactive(col())
            .key(format!("tile-{id}"))
            .role("button")
            .label(title.clone())
            .w(width)
            .radius(12.0)
            .gap(8.0)
            .pb(6.0)
            .on_press({
                let id = id.clone();
                move |s: &mut Studio| s.visit(&id)
            })
            .on_secondary_press(move |s: &mut Studio, press, tx: &mut Tx| {
                sidebar::project_menu(&id, s, press.into(), tx);
            })
            .child(picture)
            .child(
                col()
                    .w_full()
                    .px(4.0)
                    .gap(1.0)
                    .child(
                        text(title)
                            .w_full()
                            .truncate()
                            .font(k.ty.ui_compact)
                            .color(k.c.text_base),
                    )
                    .child(small(facts, k).w_full().truncate()),
            )
    })
    .key("project-tiles")
}
