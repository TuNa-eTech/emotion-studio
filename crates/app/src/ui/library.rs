//! The pages with every project, and with projects that are somewhere else.

use std::time::SystemTime;

use rune::{El, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, SegmentedControl, Spinner, TextInput};

use super::home::projects as tiles;
use super::page::{muted, nothing, page, room, small, tile};
use super::{icons, sidebar};
use crate::finder::State;
use crate::pages::Page;
use crate::projects::age;
use crate::shelf::name;
use crate::studio::Studio;

pub fn projects(s: &Studio, width: f32, k: &Kit) -> El {
    let shelf = &s.projects.shelf;
    let wanted = s.pages.search.text.trim().to_lowercase();
    let mut found = shelf.sorted(&s.projects.entries);
    found.retain(|e| {
        shelf.is_archived(&e.id) == s.pages.archived && name(e).to_lowercase().contains(&wanted)
    });
    let search = TextInput::new(&s.pages.search)
        .label("Search projects")
        .placeholder("Search projects")
        .leading_icon(&icons::SEARCH)
        .width(Some(200.0))
        .on_edit(|s: &mut Studio| &mut s.pages.search);
    let search = match s.pages.search.text.is_empty() {
        true => search,
        false => search.clear_button(),
    };
    let which = SegmentedControl::new(&["Active", "Archived"], Some(s.pages.archived.into()))
        .key("which")
        .label("Which projects")
        .width(Some(160.0))
        .on_pick(|s: &mut Studio, i, _| s.pages.archived = i == 1)
        .build(k);
    let sort = Button::new(format!("Sort: {}", shelf.sort.name()))
        .variant(ButtonVariant::Ghost)
        .on_press(|s: &mut Studio, tx: &mut Tx| sidebar::sort_menu(s, "sort", tx))
        .build(k)
        .key("sort");
    let tools = row()
        .key("tools")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(search.build(k).key("search-projects"))
        .child(which)
        .child(rune::el().grow(1.0))
        .child(sort);
    let content = match found.is_empty() {
        false => tiles(s, &found, room(width), k),
        true if !wanted.is_empty() => nothing(
            &icons::SEARCH,
            "No matching projects",
            "Try fewer or other words.",
            k,
        ),
        true => nothing(
            &icons::ARCHIVE,
            "No archived projects",
            "Archive a project from its menu to keep it out of the way.",
            k,
        ),
    };
    let new = Button::new("New project")
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Large)
        .on_press(Studio::new_project)
        .build(k)
        .key("page-new");
    page(
        Page::Projects,
        "Everything you made on this device.",
        vec![new],
        vec![tools, content],
        width,
        k,
    )
}

/// Projects in another folder, such as one from an old computer.
pub fn import(s: &Studio, width: f32, k: &Kit) -> El {
    let finder = &s.pages.finder;
    let choose = |variant| {
        Button::new("Choose folder…")
            .variant(variant)
            .control_size(ControlSize::Large)
            .disabled(finder.looking)
            .on_press(|s: &mut Studio, tx: &mut Tx| s.choose_folder(tx))
            .build(k)
            .key("choose-folder")
    };
    let waiting: Vec<_> = finder
        .found
        .iter()
        .map(|f| f.path.clone())
        .filter(|p| !matches!(finder.state(p), Some(State::Copying | State::Here(_))))
        .collect();
    let about =
        "Copies Emotion Studio projects from another folder. The originals stay as they are.";
    let Some(folder) = &finder.folder else {
        let start = nothing(
            &icons::IMPORT,
            "Choose where to look",
            "The app looks through the folder you choose and the folders inside it, nowhere else.",
            k,
        )
        .child(choose(ButtonVariant::Contrast).mt(10.0));
        return page(Page::Import, about, Vec::new(), vec![start], width, k);
    };
    let place = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            icon(&icons::FOLDER, 16.0)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(
            muted(folder.display().to_string(), k)
                .key("folder")
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    let content = if finder.looking {
        row()
            .key("looking")
            .role("status")
            .gap(10.0)
            .center_y()
            .child(Spinner::new().size(14.0).color(k.c.icon_accent).build(k))
            .child(muted("Looking for projects…", k))
    } else if finder.found.is_empty() {
        nothing(
            &icons::FOLDER_OPEN,
            "No projects found",
            "There is no Emotion Studio project in this folder that is not here already.",
            k,
        )
    } else {
        let now = SystemTime::now();
        let last = finder.found.len() - 1;
        let rows = finder.found.iter().enumerate().map(|(i, found)| {
            let path = found.path.clone();
            let end = match finder.state(&path) {
                Some(State::Copying) => Spinner::new().size(14.0).color(k.c.icon_accent).build(k),
                Some(State::Here(id)) => {
                    let id = id.clone();
                    Button::new("Open")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut Studio| s.visit(&id))
                        .build(k)
                        .key("open")
                }
                _ => Button::new("Import")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| s.adopt(vec![path.clone()]))
                    .build(k)
                    .key("import-one"),
            };
            let facts = match finder.state(&found.path) {
                Some(State::Failed(why)) => {
                    small(format!("Couldn't import: {why}"), k).color(k.c.danger.fg)
                }
                _ => small(
                    format!("{} · {}", age(found.modified, now), found.path.display()),
                    k,
                ),
            };
            let row = row()
                .key(format!("found-{i}"))
                .role("listitem")
                .w_full()
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(found.title.clone())
                                .w_full()
                                .truncate()
                                .font(k.ty.ui)
                                .color(k.c.text_base),
                        )
                        .child(facts.w_full().truncate()),
                )
                .child(end);
            let line = (i < last).then(|| rune::el().w_full().h(1.0).fill(k.c.border_muted));
            col().w_full().child(row).children(line)
        });
        tile(k).key("found").role("list").w_full().children(rows)
    };
    let many = waiting.len() > 1;
    let all = many.then(|| {
        Button::new(format!("Import all {}", waiting.len()))
            .variant(ButtonVariant::Contrast)
            .control_size(ControlSize::Large)
            .on_press(move |s: &mut Studio| s.adopt(waiting.clone()))
            .build(k)
            .key("import-all")
    });
    let mut buttons = vec![choose(ButtonVariant::Outline)];
    buttons.extend(all);
    page(Page::Import, about, buttons, vec![place, content], width, k)
}
