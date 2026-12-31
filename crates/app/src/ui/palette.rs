//! The list that Command K opens: projects and commands by name.

use rune::{El, Key, ScrollSpec, Tx, col, icon, row, text};
use rune_kit::{Dialog, Kit};

use super::page::small;
use super::{icons, sidebar};
use crate::page_actions::Command;
use crate::pages::Page;
use crate::studio::Studio;

const WIDTH: f32 = 560.0;

pub fn view(s: &Studio, k: &Kit, over: &mut Vec<El>) {
    let Some(palette) = &s.pages.palette else {
        return;
    };
    let field = rune_kit::TextInput::new(&palette.query)
        .width(None)
        .plain()
        .label("Find a project or run a command")
        .placeholder("Find a project or run a command")
        .on_edit_opt(|s: &mut Studio| s.pages.palette.as_mut().map(|p| &mut p.query))
        .on_submit(|s: &mut Studio, tx: &mut Tx| s.choose_command(None, tx))
        .on_key(|s: &mut Studio, event, tx: &mut Tx| {
            match event.key {
                Key::Down => s.mark_command(1, tx),
                Key::Up => s.mark_command(-1, tx),
                Key::Escape => s.toggle_commands(),
                _ if event.is_command('k') => s.toggle_commands(),
                _ => return false,
            }
            true
        })
        .build(k)
        .key("command-field")
        .grow(1.)
        .min_w(0.);
    let mut index = 0;
    let mut groups = Vec::new();
    for (title, commands) in s.commands() {
        let rows = commands.into_iter().map(|command| {
            let row = entry(s, &command, index, index == palette.marked(), k);
            index += 1;
            row
        });
        let rows: Vec<_> = rows.collect();
        groups.push(
            col()
                .key(title)
                .role("group")
                .label(title)
                .w_full()
                .child(small(title, k).px(12.0).pt(10.0).pb(4.0))
                .children(rows),
        );
    }
    let none = groups
        .is_empty()
        .then(|| small("No project or command matches.", k).px(12.0).py(16.0));
    let body = col()
        .w_full()
        .h_full()
        .child(
            row()
                .w_full()
                .h(52.0)
                .px(18.0)
                .gap(10.0)
                .center_y()
                .child(
                    icon(&icons::SEARCH, 16.0)
                        .color(k.c.text_muted)
                        .a11y_hidden(),
                )
                .child(field),
        )
        .child(rune::el().w_full().h(1.0).fill(k.c.border_muted))
        .child(
            col()
                .key("commands")
                .role("listbox")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(8.0)
                .pb(8.0)
                .scroll(ScrollSpec::default())
                .children(groups)
                .children(none),
        );
    Dialog::new("palette", "Find a project or run a command")
        .open(true)
        .header(false)
        .width(WIDTH)
        .height(440.0)
        .on_close(|s: &mut Studio| s.pages.palette = None)
        .child(body)
        .build(k, over);
}

fn entry(s: &Studio, command: &Command, index: usize, marked: bool, k: &Kit) -> El {
    let (picture, name) = match command {
        Command::Open(id) => (
            sidebar::picture(s, id, [28.0, 16.0], 3.0),
            s.projects.title(id).unwrap_or_else(|| id.clone()),
        ),
        command => {
            let glyph = match command {
                Command::New => &icons::PLUS,
                Command::FindProjects => &icons::IMPORT,
                Command::Reveal => &icons::FOLDER,
                Command::Export => &icons::EXPORT,
                Command::ToggleSidebar => &icons::SIDEBAR,
                Command::Billing => &icons::WALLET,
                Command::Go(Page::Home) => &icons::HOME,
                Command::SaveBrand
                | Command::ApplyBrand
                | Command::CheckBrand
                | Command::Go(Page::BrandKits) => &icons::BRAND,
                Command::SaveDna | Command::Go(Page::CreativeDna) => &icons::DNA,
                Command::SaveTemplate | Command::Go(Page::Templates) => &icons::TEMPLATE,
                Command::Go(Page::Inspirations) => &icons::BOOKMARK,
                Command::Go(Page::Publish) => &icons::PUBLISH,
                Command::Go(Page::Settings) => &icons::SETTINGS,
                _ => &icons::PROJECTS,
            };
            let picture = icon(glyph, 16.0).color(k.c.text_muted).a11y_hidden();
            (row().w(28.0).center().child(picture), command.name().into())
        }
    };
    let row = k.interactive(row());
    let row = if marked { row.fill(k.c.pressed) } else { row };
    row.key(format!("command-{index}"))
        .role("option")
        .label(name.clone())
        .w_full()
        .h(36.0)
        .px(12.0)
        .gap(12.0)
        .radius(8.0)
        .center_y()
        .on_press(move |s: &mut Studio, tx: &mut Tx| s.choose_command(Some(index), tx))
        .child(picture)
        .child(
            text(name)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(k.ty.ui)
                .color(k.c.text_base),
        )
        .children(command.keys().map(|keys| small(keys, k)))
}
