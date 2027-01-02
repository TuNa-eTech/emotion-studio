//! The sidebar: where to go, and every project with what can be done to it.

use std::time::{Duration, SystemTime};

use emotion_library::Entry;
use rune::{
    Color, DragPayload, El, Icon, Key, PayloadHoverPhase, PopupAnchor, PopupItem, PopupMenu,
    ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text,
};
use rune_kit::{HoverCard, IconButton, IconButtonVariant, Kit, Placement, Spinner};

use super::{account, fold_button, icons};
use crate::desk::Activity;
use crate::export::End;
use crate::layout::{PANEL_HEAD, Panel, Zone};
use crate::pages::Page;
use crate::projects::{age, short_age};
use crate::shelf::{Folder, Sort, name};
use crate::studio::Studio;
use crate::theme::STAGE;

const ROW: f32 = 30.0;
const PAD: f32 = 8.0;
/// How far the projects in a folder are moved in.
const INSIDE: f32 = 16.0;
/// How many conversations the open project shows.
const CHATS: usize = 5;
/// How long the pointer rests on a project before its card shows.
const REST: Duration = Duration::from_millis(500);

/// A project or folder while it is dragged.
struct Held(String);

/// Sits on the page itself, without a card.
pub fn view(s: &Studio, zone: Zone, k: &Kit, over: &mut Vec<El>) -> El {
    let open = zone.open;
    let side = col()
        .key("sidebar")
        .role("navigation")
        .label("Projects")
        .w(zone.size)
        .h_full()
        .gap(2.0);
    // Folded, every place has to fit the smallest window.
    let side = if open {
        side
    } else {
        side.items_center().gap(0.0)
    };
    let places = Page::PLACES.map(|page| place(s, page, open, k));
    let side = side
        .child(head(s, open, k))
        .child(line(
            &icons::PLUS,
            "New project",
            "new-project",
            (false, open),
            k,
            |s, _| s.new_project(),
        ))
        .children(places);
    let side = match open {
        true => side
            .child(list_head(s, k))
            .child(list(s, k))
            .child(el().h(4.0)),
        false => side.child(el().grow(1.0)),
    };
    if open {
        peek(s, k, over);
    }
    let count = s.projects.entries.len() - s.projects.shelf.archived.len();
    let all = place_named(
        s,
        Page::Projects,
        format!("All projects ({count})"),
        open,
        k,
    );
    // The list has little or no room in a low window, so this row tells too.
    let all = match elsewhere(s, k).filter(|_| open) {
        Some(dot) => row()
            .w_full()
            .pr(PAD)
            .center_y()
            .child(all.grow(1.0).min_w(0.0))
            .child(dot),
        None => all,
    };
    side.child(all)
        .child(place(s, Page::Import, open, k))
        .child(archive(s, open, k))
        .child(line(
            &icons::WALLET,
            crate::settings::Section::Billing.title(),
            "plans-credits",
            (false, open),
            k,
            |s, tx| s.open_billing("plans-credits", tx),
        ))
        .child(line(
            &icons::ACCOUNT,
            account::name(s),
            "account",
            (false, open),
            k,
            account::press,
        ))
        .child(place(s, Page::Settings, open, k))
}

/// The workspace, the search and the button that folds the sidebar.
fn head(s: &Studio, open: bool, k: &Kit) -> El {
    let fold = fold_button(Panel::Sidebar, "projects", &icons::SIDEBAR, open, k);
    let search = IconButton::new(&icons::SEARCH)
        .variant(IconButtonVariant::Ghost)
        .side(28.0)
        .help("Find a project or run a command (⌘K)")
        .on_press(Studio::toggle_commands)
        .build(k)
        .key("search");
    if !open {
        return col()
            .items_center()
            .gap(2.0)
            .child(
                row().h(PANEL_HEAD).center_y().child(
                    el().child(fold)
                        .children(elsewhere(s, k).map(|dot| dot.absolute(20.0, 0.0))),
                ),
            )
            .child(workspace(false, k))
            .child(search);
    }
    row()
        .w_full()
        .h(PANEL_HEAD)
        .gap(2.0)
        .center_y()
        .child(workspace(true, k))
        .child(search)
        .child(fold)
}

/// A dot for what goes on in the projects that are not on screen.
fn elsewhere(s: &Studio, k: &Kit) -> Option<El> {
    let (color, help) = told(s.activity_elsewhere()?, k);
    let help = format!("{help} in another project");
    Some(
        el().key("elsewhere")
            .size(8.0, 8.0)
            .radius(4.0)
            .fill(color)
            .role("status")
            .label(help.clone())
            .help(help),
    )
}

/// There is one workspace so far: this computer.
fn workspace(open: bool, k: &Kit) -> El {
    let choose = |s: &mut Studio, tx: &mut Tx| {
        let (id, words) = account::action(s);
        let menu = PopupMenu::new()
            .item(PopupItem::new("here", "On this device").checked(true))
            .separator()
            .item(PopupItem::new("billing", "Plans & credits…"))
            .item(PopupItem::new(id, words))
            .item(PopupItem::new("invite", "Invite people… (not available yet)").enabled(false))
            .separator()
            .item(PopupItem::new("settings", "Settings…"));
        tx.popup_menu(
            menu,
            "workspace",
            |s: &mut Studio, picked, tx| match picked {
                Some("billing") => s.open_billing("workspace", tx),
                Some("settings") => {
                    s.go(Page::Settings);
                    s.settings.focus = Some("workspace".into());
                }
                Some(id) => account::choose(s, id, tx),
                None => {}
            },
        );
    };
    let button = IconButton::from_el(super::logo(if open { 40. } else { 26. }))
        .variant(IconButtonVariant::Ghost)
        .side(if open { 44. } else { 32. })
        .help("Workspace")
        .on_press(choose)
        .build(k)
        .key("workspace")
        .label("Workspace");
    if open {
        row().grow(1.).min_w(0.).center_y().child(button)
    } else {
        button
    }
}

/// A row that goes somewhere or does something. Folded, only its icon is left.
fn line(
    glyph: &'static Icon,
    name: impl Into<String>,
    key: &'static str,
    (current, open): (bool, bool),
    k: &Kit,
    press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let name = name.into();
    if open {
        rune_kit::SidebarRow::new(name)
            .icon(glyph)
            .selected(current)
            .height(ROW)
            .on_select(press)
            .build(k)
            .key(key)
    } else {
        IconButton::new(glyph)
            .variant(IconButtonVariant::Ghost)
            .side(ROW)
            .pressed(current)
            .help(name.clone())
            .on_press(press)
            .build(k)
            .key(key)
            .label(name)
    }
}

fn place(s: &Studio, page: Page, open: bool, k: &Kit) -> El {
    place_named(s, page, page.name(), open, k)
}

fn place_named(s: &Studio, page: Page, name: impl Into<String>, open: bool, k: &Kit) -> El {
    let (glyph, key) = match page {
        Page::Editor | Page::Projects => (&icons::PROJECTS, "all-projects"),
        Page::Home => (&icons::HOME, "home"),
        Page::BrandKits => (&icons::BRAND, "brand-kits"),
        Page::CreativeDna => (&icons::DNA, "creative-dna"),
        Page::Templates => (&icons::TEMPLATE, "video-templates"),
        Page::Inspirations => (&icons::BOOKMARK, "inspirations"),
        Page::Publish => (&icons::PUBLISH, "publish"),
        Page::Import => (&icons::IMPORT, "import-projects"),
        Page::Settings => (&icons::SETTINGS, "settings"),
    };
    line(
        glyph,
        name,
        key,
        (s.pages.now == page, open),
        k,
        move |s, _| {
            s.go(page);
            if page == Page::Settings {
                s.settings.focus = Some("settings".into())
            }
        },
    )
}

fn archive(s: &Studio, open: bool, k: &Kit) -> El {
    let count = s.projects.shelf.archived.len();
    let (glyph, name) = match s.pages.archived {
        true => (&icons::LEFT, "Back to active projects".to_owned()),
        false if count == 0 => (&icons::ARCHIVE, "Archived".to_owned()),
        false => (&icons::ARCHIVE, format!("Archived ({count})")),
    };
    line(glyph, name, "archived", (false, open), k, |s, _| {
        s.toggle_archive();
        // Folded there is no list, so the page shows it.
        if !s.panels.sidebar_open {
            s.go(Page::Projects);
        }
    })
}

// The projects

/// The list's title, with the menu that sorts it and adds folders. A project dropped on it
/// leaves its folder.
fn list_head(s: &Studio, k: &Kit) -> El {
    let archived = s.pages.archived;
    let more = IconButton::new(&icons::MORE)
        .variant(IconButtonVariant::Ghost)
        .side(24.0)
        .help("Sort and organize projects")
        .on_press(|s: &mut Studio, tx: &mut Tx| sort_menu(s, "organize", tx))
        .build(k)
        .key("organize");
    let head = row()
        .key("projects-head")
        .w_full()
        .h(30.0)
        .mt(6.0)
        .pl(PAD)
        .pr(2.0)
        .radius(8.0)
        .center_y()
        .child(
            text(if archived { "Archived" } else { "Projects" })
                .grow(1.0)
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
        .child(more);
    target(s, head, "projects-head", k, |s, id| {
        s.arrange(|shelf| {
            shelf.put(id, None);
            shelf.pinned.retain(|p| p != id);
        });
    })
}

pub fn sort_menu(s: &mut Studio, at: &'static str, tx: &mut Tx) {
    let now = s.projects.shelf.sort;
    let menu = PopupMenu::new()
        .items(Sort::ALL.map(|sort| PopupItem::new(sort.name(), sort.name()).checked(sort == now)))
        .separator()
        .item(PopupItem::new("folder", "New folder"));
    tx.popup_menu(menu, at, |s: &mut Studio, picked, _| {
        let sort = Sort::ALL.into_iter().find(|s| Some(s.name()) == picked);
        match sort {
            Some(sort) => s.set_sort(sort),
            None if picked == Some("folder") => s.add_folder(None),
            None => {}
        }
    });
}

fn list(s: &Studio, k: &Kit) -> El {
    let list = col()
        .key("projects")
        .role("list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .scroll(ScrollSpec::default());
    let shelf = &s.projects.shelf;
    let hint = |words: &'static str| text(words).px(PAD).font(k.ty.small).color(k.c.text_muted);
    if s.pages.archived {
        let archived = shelf.archived(&s.projects.entries);
        let none = archived.is_empty();
        return list
            .children(archived.into_iter().map(|e| project(s, e, 0.0, k)))
            .children(none.then(|| hint("No archived projects")));
    }
    let sections = shelf.sections(&s.projects.entries);
    let pins = !sections.pinned.is_empty() || !sections.pinned_folders.is_empty();
    let label = |words| hint(words).pt(4.0).pb(2.0);
    let folders = |folders: Vec<(&Folder, Vec<&Entry>)>| -> Vec<El> {
        let parts = folders.into_iter().flat_map(|(f, projects)| {
            let inside: Vec<_> = match f.open {
                true => projects.iter().map(|e| project(s, e, INSIDE, k)).collect(),
                false => Vec::new(),
            };
            let empty = (f.open && projects.is_empty())
                .then(|| hint("Drop projects here").pl(PAD + INSIDE).pb(4.0));
            std::iter::once(folder(s, f, projects.len(), k))
                .chain(inside)
                .chain(empty)
        });
        parts.collect()
    };
    list.children(pins.then(|| label("Pinned")))
        .children(folders(sections.pinned_folders))
        .children(sections.pinned.into_iter().map(|e| project(s, e, 0.0, k)))
        .children(pins.then(|| label("Others")))
        .children(folders(sections.folders))
        .children(sections.others.into_iter().map(|e| project(s, e, 0.0, k)))
}

/// Takes projects that are dropped on `row`, and shows so while one is over it.
fn target(
    s: &Studio,
    row: El,
    key: &str,
    k: &Kit,
    drop: impl Fn(&mut Studio, &str) + 'static,
) -> El {
    let row = match s.pages.over.as_deref() == Some(key) {
        true => row.border(1.5, k.c.icon_accent),
        false => row.border(1.5, Color::WHITE.alpha(0.0)),
    };
    let key = key.to_owned();
    row.accepts_payload(|_: &Studio, held| held.is::<Held>())
        .on_payload_hover(move |s: &mut Studio, hover, _| match hover.phase() {
            PayloadHoverPhase::Leave => {
                if s.pages.over.as_ref() == Some(&key) {
                    s.pages.over = None;
                }
            }
            _ => s.pages.over = Some(key.clone()),
        })
        .on_payload_drop(move |s: &mut Studio, held, _, _| {
            if let Some(Held(id)) = held.downcast_ref::<Held>() {
                drop(s, id);
            }
        })
}

/// The name of a project or folder while it is typed.
fn naming(s: &Studio, id: &str, k: &Kit) -> Option<El> {
    let (_, edit) = s.projects.renaming.as_ref().filter(|(r, _)| r == id)?;
    let field = rune_kit::TextInput::new(edit)
        .width(None)
        .plain()
        .label("Name")
        .on_edit_opt(|s: &mut Studio| s.projects.renaming.as_mut().map(|(_, e)| e))
        .on_submit(|s: &mut Studio, _: &mut Tx| s.finish_renaming())
        .on_focus_change(|s: &mut Studio, focused, _: &mut Tx| {
            if !focused {
                s.finish_renaming();
            }
        })
        .on_key(|s: &mut Studio, event, _: &mut Tx| {
            let cancel = event.key == Key::Escape;
            if cancel {
                s.projects.renaming = None;
            }
            cancel
        })
        .build(k)
        .key("rename")
        .grow(1.)
        .min_w(0.);
    Some(
        row()
            .key(format!("name-{id}"))
            .w_full()
            .h(ROW)
            .px(PAD)
            .radius(8.0)
            .fill(k.c.pressed)
            .center_y()
            .child(field),
    )
}

/// What stands at the end of a row, and the button that takes its place under the pointer.
fn end(
    key: String,
    now: El,
    label: String,
    k: &Kit,
    menu: fn(&str, &mut Studio, PopupAnchor, &mut Tx),
) -> El {
    let anchor = format!("more-{key}");
    let button = IconButton::new(&icons::MORE)
        .variant(IconButtonVariant::Ghost)
        .side(24.0)
        .label(label)
        .on_press({
            let anchor = anchor.clone();
            move |s: &mut Studio, tx: &mut Tx| menu(&key, s, anchor.as_str().into(), tx)
        })
        .build(k)
        .key(anchor)
        .group_opacity(0.0, 1.0);
    row()
        .h(24.0)
        .center_y()
        .child(now.group_opacity(1.0, 0.0))
        // Over the end of what stands there, so that the name keeps its place.
        .child(el().w(0.0).h(24.0).child(button.absolute(-24.0, 0.0)))
}

fn folder(s: &Studio, folder: &Folder, count: usize, k: &Kit) -> El {
    let id = folder.id.clone();
    if let Some(naming) = naming(s, &id, k) {
        return naming;
    }
    let glyph = match folder.open {
        true => &icons::FOLDER_OPEN,
        false => &icons::FOLDER,
    };
    let number = text(count.to_string())
        .font(k.ty.small)
        .color(k.c.text_muted);
    let row = k
        .interactive(row())
        .key(format!("folder-row-{id}"))
        .role("button")
        .label(folder.name.clone())
        .expanded(folder.open)
        .w_full()
        .h(ROW)
        .px(PAD)
        .gap(10.0)
        .radius(8.0)
        .center_y()
        .hover_group()
        .on_press({
            let id = id.clone();
            move |s: &mut Studio| s.arrange(|shelf| shelf.toggle_folder(&id))
        })
        .on_secondary_press({
            let id = id.clone();
            move |s: &mut Studio, press, tx: &mut Tx| folder_menu(&id, s, press.into(), tx)
        })
        .child(icon(glyph, 16.0).color(k.c.text_muted).a11y_hidden())
        .child(
            text(folder.name.clone())
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(k.ty.ui_compact)
                .color(k.c.text_base),
        )
        .child(end(
            id.clone(),
            number,
            format!("Actions for {}", folder.name),
            k,
            folder_menu,
        ));
    let key = id.clone();
    target(s, row, &key, k, move |s, project| {
        s.arrange(|shelf| {
            shelf.pinned.retain(|p| p != project);
            shelf.put(project, Some(&id));
        });
    })
}

fn folder_menu(id: &str, s: &mut Studio, at: PopupAnchor, tx: &mut Tx) {
    let pinned = s.projects.shelf.folder(id).is_some_and(|f| f.pinned);
    let menu = PopupMenu::new()
        .item(PopupItem::new("new", "New project in this folder"))
        .separator()
        .item(PopupItem::new("pin", if pinned { "Unpin" } else { "Pin" }))
        .item(PopupItem::new("rename", "Rename"))
        .separator()
        .item(PopupItem::new("remove", "Remove folder, keep projects"));
    let id = id.to_owned();
    tx.popup_menu(menu, at, move |s: &mut Studio, picked, _| match picked {
        Some("new") => {
            let before = s.projects.open.clone();
            s.new_project();
            let new = s.projects.open.clone();
            if new != before {
                s.arrange(|shelf| shelf.put(&new, Some(&id)));
            }
        }
        Some("pin") => s.arrange(|shelf| shelf.toggle_pin(&id)),
        Some("rename") => s.start_renaming(&id),
        Some("remove") => s.arrange(|shelf| shelf.remove_folder(&id)),
        _ => {}
    });
}

pub fn picture(s: &Studio, id: &str, [width, height]: [f32; 2], radius: f32) -> El {
    let frame = el()
        .size(width, height)
        .radius(radius)
        .clip_rounded(radius)
        .fill(STAGE)
        .a11y_hidden();
    frame.children(
        s.projects
            .thumbnail(id)
            .map(|pixels| el().w_full().h_full().pixels_fit(pixels, SurfaceFit::Fit)),
    )
}

/// The color and the words for what an agent does, or did.
fn told(activity: Activity, k: &Kit) -> (rune::Color, &'static str) {
    match activity {
        Activity::Waiting => (k.c.danger.fg, "The agent is waiting for you"),
        Activity::Working => (k.c.icon_accent, "The agent is working"),
        Activity::Failed => (k.c.danger.fg, "The agent stopped with a problem"),
        Activity::Done => (k.c.icon_accent, "The agent is done"),
    }
}

/// What goes on in a project, if anything does.
pub fn status(s: &Studio, id: &str, k: &Kit) -> Option<El> {
    let activity = s.activity(id);
    let words = |words: &'static str, color| text(words).font(k.ty.small).color(color);
    let agent = activity.map(|activity| {
        let (color, help) = told(activity, k);
        let sign = match activity {
            Activity::Working => Spinner::new().size(12.0).color(color).build(k),
            Activity::Failed => words("Failed", color),
            _ => el().size(8.0, 8.0).radius(4.0).fill(color),
        };
        sign.key("status").role("status").label(help).help(help)
    });
    if matches!(
        activity,
        Some(Activity::Waiting | Activity::Working | Activity::Failed)
    ) {
        return agent;
    }
    if s.exporter.project == id {
        let words = |words: String, color| text(words).font(k.ty.small).color(color);
        if let Some(status) = s.exporter.status() {
            let share = format!("{:.0}%", status.share() * 100.0);
            return Some(words(share, k.c.text_accent).help("Exporting video"));
        }
        if let Some(End::Failed(why)) = &s.exporter.end {
            return Some(
                words("Failed".into(), k.c.danger.fg).help(format!("Export failed: {why}")),
            );
        }
    }
    agent
}

fn project(s: &Studio, entry: &Entry, inside: f32, k: &Kit) -> El {
    let id = entry.id.clone();
    let key = format!("project-{id}");
    if let Some(naming) = naming(s, &id, k) {
        return naming;
    }
    let open = s.projects.open == id;
    let current = open && s.pages.now == Page::Editor;
    let title = name(entry).to_owned();
    let last = status(s, &id, k).unwrap_or_else(|| {
        let when = match entry.title.is_some() {
            true => short_age(entry.modified, SystemTime::now()),
            false => "Can't be read".into(),
        };
        text(when).font(k.ty.small).color(k.c.text_muted)
    });
    let base = k.interactive(row());
    let base = if current {
        base.fill(k.c.pressed)
    } else {
        base
    };
    let row = base
        .key(key.clone())
        .role("listitem")
        .label(title.clone())
        .w_full()
        .h(ROW)
        .pl(PAD + inside)
        .pr(PAD)
        .gap(8.0)
        .radius(8.0)
        .center_y()
        .hover_group()
        .draggable({
            let id = id.clone();
            move |_: &Studio| Some(DragPayload::new(Held(id.clone())))
        })
        .on_hover_change({
            let id = id.clone();
            move |s: &mut Studio, over, _| {
                s.pages.peek = over.then(|| id.clone());
            }
        })
        .hover_delays(REST, Duration::ZERO)
        .on_press({
            let id = id.clone();
            move |s: &mut Studio| {
                s.pages.peek = None;
                s.visit(&id);
            }
        })
        .on_secondary_press({
            let id = id.clone();
            move |s: &mut Studio, press, tx: &mut Tx| project_menu(&id, s, press.into(), tx)
        })
        .child(picture(s, &id, [28.0, 16.0], 3.0))
        .child(
            text(title.clone())
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(k.ty.ui_compact)
                .color(k.c.text_base),
        )
        .child(end(
            id.clone(),
            last,
            format!("Actions for {title}"),
            k,
            project_menu,
        ));
    let row = target(s, row, &key, k, {
        let id = id.clone();
        move |s, project| s.place_project(project, &id)
    });
    let chats = match open {
        true => chats(s, inside, k),
        false => Vec::new(),
    };
    if chats.is_empty() {
        return row;
    }
    col()
        .key(format!("open-{id}"))
        .w_full()
        .gap(1.0)
        .child(row)
        .children(chats)
}

/// The open project's conversations, once there are several to tell apart.
fn chats(s: &Studio, inside: f32, k: &Kit) -> Vec<El> {
    let chats = &s.chat.chats;
    let titles = chats.titles();
    if titles.len() < 2 {
        return Vec::new();
    }
    let rows = titles.into_iter().take(CHATS).map(|(index, title)| {
        let current = chats.is_open(index) && s.pages.now == Page::Editor;
        let color = if current {
            k.c.text_base
        } else {
            k.c.text_muted
        };
        k.interactive(row())
            .key(format!("chat-{index}"))
            .role("button")
            .label(title.clone())
            .w_full()
            .h(24.0)
            .pl(PAD + inside + 10.0)
            .pr(PAD)
            .gap(8.0)
            .radius(6.0)
            .center_y()
            .on_press(move |s: &mut Studio| {
                s.go(Page::Editor);
                s.set_open(Panel::Chat, true);
                s.open_chat(index);
            })
            .child(icon(&icons::CHAT, 12.0).color(color).a11y_hidden())
            .child(
                text(title)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate()
                    .font(k.ty.small)
                    .color(color),
            )
    });
    rows.collect()
}

/// A project's menu. One that cannot be read can only be shown, put away or thrown away.
pub fn project_menu(id: &str, s: &mut Studio, at: PopupAnchor, tx: &mut Tx) {
    s.pages.peek = None;
    let shelf = &s.projects.shelf;
    let readable = s.projects.title(id).is_some();
    let archived = shelf.is_archived(id);
    let own = shelf.folder_of(id).map(|f| f.id.as_str());
    let mut folders =
        PopupMenu::new().items(shelf.folders.iter().map(|f| {
            PopupItem::new(f.id.clone(), f.name.clone()).checked(own == Some(f.id.as_str()))
        }));
    if !shelf.folders.is_empty() {
        folders = folders.separator();
    }
    folders = folders.item(PopupItem::new("new-folder", "New folder"));
    if own.is_some() {
        folders = folders.item(PopupItem::new("no-folder", "Remove from folder"));
    }
    let pin = if shelf.is_pinned(id) { "Unpin" } else { "Pin" };
    let mut menu = PopupMenu::new()
        .item(PopupItem::new("rename", "Rename").enabled(readable))
        .item(PopupItem::new("duplicate", "Duplicate").enabled(readable));
    if s.working_in().contains(&id) {
        menu = menu.item(PopupItem::new("stop", "Stop agent"));
    }
    if s.can_undo_turn(id) {
        menu = menu.item(PopupItem::new("undo", "Undo last agent edit"));
    }
    if !archived {
        menu = menu.item(PopupItem::new("pin", pin));
    }
    let menu = menu
        .item(PopupItem::new(
            "archive",
            if archived { "Restore" } else { "Archive" },
        ))
        .submenu("Move to folder", folders)
        .separator()
        .item(PopupItem::new("reveal", "Show in Finder"))
        .item(PopupItem::new("copy-path", "Copy path"))
        .separator()
        .item(PopupItem::new("trash", "Move to Trash"));
    let id = id.to_owned();
    tx.popup_menu(menu, at, move |s: &mut Studio, picked, tx| match picked {
        Some("rename") if s.is_taken(&id) => {}
        Some("rename") => {
            // The name is typed in the sidebar.
            s.set_open(Panel::Sidebar, true);
            s.pages.archived = s.projects.shelf.is_archived(&id);
            s.start_renaming(&id);
        }
        Some("duplicate") => s.duplicate_project(&id),
        Some("stop") => {
            s.with_desk(&id, Studio::stop_agent);
        }
        Some("undo") => s.undo(),
        Some("pin") => s.arrange(|shelf| shelf.toggle_pin(&id)),
        Some("archive") => s.arrange(|shelf| shelf.toggle_archived(&id)),
        Some("new-folder") => s.add_folder(Some(&id)),
        Some("no-folder") => s.arrange(|shelf| shelf.put(&id, None)),
        Some("reveal") => s.reveal_project(&id, tx),
        Some("copy-path") => {
            let folder = s.projects.library().folder(&id);
            tx.copy(folder.display().to_string());
        }
        Some("trash") => s.trash_project(&id),
        Some(folder) => s.arrange(|shelf| shelf.put(&id, Some(folder))),
        None => {}
    });
}

/// A larger picture of the project the pointer rests on.
fn peek(s: &Studio, k: &Kit, over: &mut Vec<El>) {
    let Some(id) = s.pages.peek.as_ref() else {
        return;
    };
    let Some(entry) = s.projects.entries.iter().find(|e| &e.id == id) else {
        return;
    };
    let edited = format!(
        "Edited {}",
        age(entry.modified, SystemTime::now()).to_lowercase()
    );
    let body = col()
        .gap(8.0)
        .child(picture(s, id, [240.0, 135.0], 8.0))
        .child(
            col()
                .px(4.0)
                .pb(4.0)
                .child(
                    text(name(entry).to_owned())
                        .w(232.0)
                        .truncate()
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(text(edited).font(k.ty.small).color(k.c.text_muted)),
        );
    HoverCard::new("peek")
        .anchor_key(format!("project-{id}"))
        .placement(Placement::RightStart)
        .gutter(10.0)
        .width(248.0)
        .open(true)
        .label(name(entry).to_owned())
        .child(body)
        .build_overlay(k, over);
}
