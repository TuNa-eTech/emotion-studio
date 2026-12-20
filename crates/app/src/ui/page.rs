//! What the pages beside the sidebar share.

use rune::{El, Icon, ScrollSpec, TextStyle, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use super::card;
use crate::pages::Page;

/// The widest the content of a page gets.
const WIDEST: f32 = 980.0;
const SIDE: f32 = 32.0;
pub const GAP: f32 = 16.0;

/// How much room the content of a page has.
pub fn room(width: f32) -> f32 {
    (width - 2.0 * SIDE).min(WIDEST)
}

/// A page with its title, buttons beside it, and content that scrolls.
pub fn page(
    page: Page,
    about: &'static str,
    buttons: Vec<El>,
    parts: Vec<El>,
    width: f32,
    k: &Kit,
) -> El {
    let head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(page.name()).font(title(k)).color(k.c.text_base))
                .child(muted(about, k)),
        )
        .children(buttons);
    sheet(page, vec![head], parts, width, k)
}

/// A page without the usual title.
pub fn sheet(page: Page, head: Vec<El>, parts: Vec<El>, width: f32, k: &Kit) -> El {
    let room = room(width);
    card("page", k).label(page.name()).w(width).h_full().child(
        col()
            .key(page.name())
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px((width - room) / 2.0)
            .py(SIDE)
            .gap(24.0)
            .scroll(ScrollSpec::default())
            .children(head)
            .children(parts),
    )
}

pub fn muted(words: impl Into<String>, k: &Kit) -> El {
    text(words.into())
        .wrap()
        .font(k.ty.ui_compact)
        .color(k.c.text_muted)
}

pub fn small(words: impl Into<String>, k: &Kit) -> El {
    text(words.into()).font(k.ty.small).color(k.c.text_muted)
}

pub fn heading(words: &'static str, k: &Kit) -> El {
    text(words).font(k.ty.ui_medium).color(k.c.text_base)
}

/// A bordered surface on a page.
pub fn tile(k: &Kit) -> El {
    col().radius(12.0).border(1.0, k.c.border_muted)
}

/// Tiles of one width side by side, as many as fit.
pub fn grid(room: f32, least: f32, count: usize, tile: impl Fn(usize, f32) -> El) -> El {
    let across = ((room + GAP) / (least + GAP)).floor().max(1.0);
    let width = ((room - GAP * (across - 1.0)) / across).floor();
    let across = across as usize;
    let rows = (0..count.div_ceil(across)).map(|line| {
        let tiles = (line * across..count.min((line + 1) * across)).map(|i| tile(i, width));
        row()
            .key(format!("row-{line}"))
            .gap(GAP)
            .children(tiles.collect::<Vec<_>>())
    });
    col().w_full().gap(GAP).children(rows)
}

/// A part of a page with nothing in it yet.
pub fn nothing(glyph: &'static Icon, title: &'static str, hint: &'static str, k: &Kit) -> El {
    tile(k)
        .w_full()
        .py(48.0)
        .px(24.0)
        .gap(6.0)
        .center()
        .child(icon(glyph, 24.0).color(k.c.icon_faint).a11y_hidden())
        .child(heading(title, k))
        .child(muted(hint, k).align(rune::Align::Center))
}

/// Says that a page is only drawn so far.
pub fn not_yet(words: &'static str, k: &Kit) -> El {
    row()
        .key("not-yet")
        .role("note")
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(10.0)
        .radius(10.0)
        .fill(k.c.pressed)
        .center_y()
        .child(
            el().px(8.0)
                .py(2.0)
                .radius(6.0)
                .border(1.0, k.c.border_base)
                .child(small("Not available yet", k).color(k.c.text_base)),
        )
        .child(small(words, k).wrap().grow(1.0).min_w(0.0))
}

/// A button for something that does not work yet.
pub fn idle(name: &'static str, key: &'static str, k: &Kit) -> El {
    Button::new(name)
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Large)
        .disabled(true)
        .help("Not available yet")
        .build(k)
        .key(key)
}

/// The style of a page's title.
pub fn title(k: &Kit) -> TextStyle {
    TextStyle {
        size: 24.0,
        ..k.ty.ui_medium
    }
}
