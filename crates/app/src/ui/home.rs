//! The home page: say what to make, or go on with something.

use std::time::SystemTime;

use emotion_library::Entry;
use rune::{El, Icon, Tx, col, el, icon, row, text};
use rune::{PopupItem, PopupMenu};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use super::page::{grid, heading, muted, room, sheet, small, title};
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
        .child(super::logo(68.))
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
            &icons::TEMPLATE,
            "New from template",
            "Put new footage into a video you made before",
            "home-template",
            k,
            |s, _| s.go(Page::Templates),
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
    let ways = grid(room, 240.0, ways.len(), |i, width| ways[i].clone().w(width));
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
    let field = rune_kit::TextArea::new(&s.pages.idea)
        .width(None)
        .plain()
        .auto_grow(3, 7)
        .label("What to make")
        .placeholder("A 15 second intro for my coffee shop, warm colors")
        .on_edit(|s: &mut Studio| &mut s.pages.idea)
        .on_submit(|s: &mut Studio, _: &mut Tx| s.start_idea())
        .build(k)
        .key("idea")
        .max_h(160.);
    let go = Button::new("Make it")
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Large)
        .disabled(empty)
        .on_press(Studio::start_idea)
        .build(k)
        .key("start-idea");
    let name = s
        .dna_editor
        .home
        .as_ref()
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| "Creative DNA".into());
    let style = Button::new(name.clone())
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .icon(&icons::DNA)
        .trailing(icon(&icons::SMALL_DOWN, 10.).color(k.c.text_muted))
        .label_with(move |font, color| {
            text(name)
                .font(font)
                .color(color)
                .min_w(0.)
                .shrink()
                .truncate_middle()
        })
        .on_press(choose_style)
        .build(k)
        .key("home-dna")
        .max_w(205.)
        .min_w(0.)
        .shrink()
        .help("Pin a Creative DNA version to the new project");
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
                .child(style)
                .child(go),
        )
}

fn choose_style(s: &mut Studio, t: &mut Tx) {
    let choice = s.dna_editor.home.as_ref().map(|(p, _)| p);
    let mut menu =
        PopupMenu::new().item(PopupItem::new("none", "No Creative DNA").checked(choice.is_none()));
    let mut choices = Vec::new();
    for d in s
        .dna
        .published
        .iter()
        .filter(|d| !d.archived && d.revision > 0)
    {
        let pin = emotion_library::dna::Pin {
            id: d.id.clone(),
            revision: d.revision,
        };
        let name = format!("{} · v{}", d.name, d.revision);
        menu = menu.item(
            PopupItem::new(choices.len().to_string(), name.clone()).checked(Some(&pin) == choice),
        );
        choices.push((pin, name));
    }
    t.popup_menu(
        menu.separator()
            .item(PopupItem::new("manage", "Manage Creative DNA…")),
        "home-dna",
        move |s: &mut Studio, picked, t| {
            match picked {
                Some("manage") => return s.go(Page::CreativeDna),
                Some("none") => s.dna_editor.home = None,
                Some(v) => {
                    s.dna_editor.home = v
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| choices.get(i))
                        .cloned()
                }
                None => {}
            }
            t.focus("idea", false);
        },
    );
}

fn start(
    glyph: &'static Icon,
    title: &'static str,
    hint: &'static str,
    key: &'static str,
    k: &Kit,
    press: fn(&mut Studio, &mut Tx),
) -> El {
    rune_kit::ListRow::new(title)
        .key(key)
        .description(hint)
        .leading(icon(glyph, 18.).color(k.c.icon_accent))
        .on_press(press)
        .build(k)
        .border(1., k.c.border_base)
        .radius(10.)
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
        let goes_on = sidebar::status(s, &id, k);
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
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .center_y()
                            .child(small(facts, k).grow(1.0).min_w(0.0).truncate())
                            .children(goes_on),
                    ),
            )
    })
    .key("project-tiles")
}
