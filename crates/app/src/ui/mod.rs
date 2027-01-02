//! The window: a header over five zones. Each zone has its own file; this one places them.

mod account;
pub(crate) mod brand;
mod chat;
mod chat_tools;
mod composer;
mod cover;
mod dna;
pub(crate) mod dna_chat;
mod export;
mod fonts;
mod header;
mod home;
pub mod icons;
mod later;
mod library;
mod media;
mod media_tools;
mod mix;
pub(crate) mod page;
mod palette;
mod picks;
mod post;
mod preview;
mod quit;
mod references;
pub mod reply;
mod review;
mod scenes;
mod settings;
mod sidebar;
pub(crate) mod splash;
mod stage;
mod templates;
mod timeline;
mod timeline_ink;
mod toolbar;
mod typography;
mod viewer;

pub(crate) use composer::poll_models;
use rune::{Cursor, Cx, Drag, El, Icon, Phase, Tx, col, el, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit};

use crate::importer::{Then, can_import};
use crate::layout::{GAP, HEADER, PANEL_HEAD, Panel, STRIP, Zone, layout};
use crate::pages::Page;
use crate::studio::Studio;
use crate::theme::{self, CARD_RADIUS};

fn logo(side: f32) -> El {
    use rune::image::{Pixels, png_rgba_bytes};
    static MARK: std::sync::LazyLock<Pixels> = std::sync::LazyLock::new(|| {
        let (w, h, rgba) = png_rgba_bytes(include_bytes!("../../assets/brand/mark.png"))
            .expect("embedded Emotion Studio logo");
        Pixels::from_rgba(w, h, rgba)
    });
    el().size(side, side).pixels(&MARK).a11y_hidden()
}

pub fn view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    // Else Space presses the button clicked last instead of playing, and the arrow keys move the
    // zoom slider. Tab still reaches every control.
    cx.keyboard_focus_only();
    let dark = s.theme.is_dark(cx.system_dark());
    let k = theme::kit(dark);
    let window = cx.window_size();
    s.canvas.see_window(cx.is_full_screen());
    let mut over = Vec::new();
    if let Some(splash) = &s.splash {
        let background = if dark { k.c.page } else { rune::Color::WHITE };
        over.extend(splash.view(
            window,
            cx.is_reduced_motion(),
            cx.system_reduced_transparency(),
            background,
        ));
    }
    account::view(s, &k, &mut over);
    quit::view(s, &k, &mut over);
    if s.canvas.is_full() {
        export::view(s, window, &k, &mut over);
        return preview::full_screen(s, [window.0, window.1]).children(over);
    }
    if s.pages.now == Page::Settings {
        let page = settings::view(s, window, &k, &mut over);
        export::view(s, window, &k, &mut over);
        return col()
            .w_full()
            .h_full()
            .fill(k.c.page)
            .child(header::view(s, cx.chrome_insets(), &k))
            .child(page)
            .children(over);
    }
    let l = layout(window, &s.panels);

    palette::view(s, &k, &mut over);
    typography::view(s, &k, &mut over);
    fonts::view(s, &k, &mut over);
    let sidebar = sidebar::view(s, l.sidebar, &k, &mut over);
    let page = match s.pages.now {
        Page::Editor => None,
        Page::Home => Some(home::view(s, l.content, &k)),
        Page::Projects => Some(library::projects(s, l.content, &k)),
        Page::Import => Some(library::import(s, l.content, &k)),
        Page::Settings => unreachable!(),
        Page::BrandKits => Some(brand::view(s, l.content, &k)),
        Page::CreativeDna => Some(dna::view(s, l.content, &k)),
        Page::Templates => Some(templates::view(s, l.content, &k)),
        Page::Inspirations => Some(later::inspirations(s, l.content, &k)),
        Page::Publish => Some(later::publish(s, l.content, &k)),
    };
    if let Some(page) = page {
        export::view(s, window, &k, &mut over);
        return body(s, cx, sidebar, page, &k).children(over);
    }

    if s.review.focus {
        let w = (window.0 * 0.24).clamp(280., 460.);
        let h = window.1 - HEADER - GAP;
        let pw = window.0 - w - 3. * GAP;
        s.canvas.set_place([w + 2. * GAP, HEADER, pw, h]);
        viewer::view(s, window, &k, &mut over);
        let focused = body(
            s,
            cx,
            chat::view(
                s,
                Zone {
                    open: true,
                    size: w,
                    limits: (w, w),
                },
                &k,
                window,
                &mut over,
            ),
            preview::view(s, [pw, h], &k),
            &k,
        );
        export::view(s, window, &k, &mut over);
        return takes_files(s, focused.children(over));
    }
    let left = 2.0 * GAP + l.sidebar.size;
    s.canvas
        .set_place([left + l.chat.size + GAP, HEADER, l.preview, l.top]);
    let origin = [left, HEADER + l.top + GAP];
    mix::view(s, &k, &mut over);
    viewer::view(s, window, &k, &mut over);
    let top = row()
        .key("top")
        .h(l.top)
        .child(chat::view(s, l.chat, &k, window, &mut over))
        .child(handle(Panel::Chat, l.chat, &k))
        .child(preview::view(s, [l.preview, l.top], &k))
        .child(handle(Panel::Media, l.media, &k))
        .child(media::view(s, l.media, &k));
    let content = col()
        .key("content")
        .w(l.content)
        .h_full()
        .child(top)
        .child(handle(Panel::Timeline, l.timeline, &k))
        .child(timeline::view(
            s,
            l.content,
            l.timeline,
            origin,
            window.1 <= 680.,
            &k,
        ));
    export::view(s, window, &k, &mut over);
    let editor = body(s, cx, sidebar, content, &k)
        .children(media::held(s, &k))
        .children(over);
    takes_files(s, editor)
}

/// Takes files dropped on the editor from another app. The chat takes its own.
fn takes_files(s: &Studio, editor: El) -> El {
    if s.exporter.open {
        return editor;
    }
    editor
        .accepts_files(can_import)
        .on_drop_files(|s: &mut Studio, files, tx: &mut Tx| {
            let at = tx.drop_point().map(|at| [at.x, at.y]);
            s.drop_files(files, at, tx.drag_mods().alt);
        })
        .on_drop_hover(|s: &mut Studio, over, _: &mut Tx| {
            s.media.dropping = over;
            if !over {
                s.media.landing = None;
            }
        })
        .on_drop_move(|s: &mut Studio, at, tx: &mut Tx| {
            s.files_over([at.x, at.y], tx.drag_mods().alt);
        })
        .on_drop_rejected(|s: &mut Studio, files, _: &mut Tx| {
            s.refuse_files(files, &Then::Nothing);
        })
}

/// The header, the sidebar and what is beside it.
fn body(s: &Studio, cx: &Cx<Studio>, sidebar: El, content: El, k: &Kit) -> El {
    col()
        .w_full()
        .h_full()
        .fill(k.c.page)
        .child(header::view(s, cx.chrome_insets(), k))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(GAP)
                .pb(GAP)
                .gap(GAP)
                .child(sidebar)
                .child(content),
        )
}

/// A panel's surface. Its content is cut at the rounded corners.
fn card(key: &'static str, k: &Kit) -> El {
    col()
        .key(key)
        .role("region")
        .fill(k.c.bg_base)
        .radius(CARD_RADIUS)
        .clip_rounded(CARD_RADIUS)
        .border(1.0, k.c.border_muted)
}

/// An open side panel with its title row, which can have more buttons, or the strip it folds
/// into.
fn side_panel(
    panel: Panel,
    title: &'static str,
    glyph: &'static Icon,
    zone: Zone,
    buttons: Vec<El>,
    content: impl FnOnce() -> El,
    k: &Kit,
) -> El {
    let card = card(title, k).label(title).w(zone.size).h_full();
    if zone.open {
        card.child(panel_head(panel, title, true, buttons, k))
            .child(content())
    } else {
        card.items_center().child(
            row()
                .h(PANEL_HEAD)
                .center_y()
                .child(fold_button(panel, title, glyph, false, k)),
        )
    }
}

/// A panel's title and its fold button.
fn panel_head(panel: Panel, title: &'static str, open: bool, buttons: Vec<El>, k: &Kit) -> El {
    let glyph = match (panel, open) {
        (Panel::Timeline, true) => &icons::DOWN,
        (Panel::Timeline, false) => &icons::UP,
        _ => &icons::SIDEBAR,
    };
    let fold = fold_button(panel, title, glyph, open, k);
    row()
        .w_full()
        .h(PANEL_HEAD)
        .pl(16.0)
        .pr((STRIP - 28.0) / 2.0)
        .center_y()
        .child(
            text(title)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .children(buttons)
        .child(if panel == Panel::Media {
            fold.scale_xy(-1., 1.)
        } else {
            fold
        })
}

fn fold_button(panel: Panel, title: &'static str, glyph: &'static Icon, open: bool, k: &Kit) -> El {
    let action = if open { "Collapse" } else { "Open" };
    IconButton::new(glyph)
        .variant(IconButtonVariant::Ghost)
        .side(28.0)
        .help(format!("{action} {title}"))
        .on_press(move |s: &mut Studio| s.set_open(panel, !open))
        .build(k)
        .key(format!("fold-{title}"))
        .expanded(open)
}

/// The gap beside a panel. Dragging it resizes the panel, unless the panel is folded.
fn handle(panel: Panel, zone: Zone, k: &Kit) -> El {
    let across = panel == Panel::Timeline;
    let gap = if across {
        el().w_full().h(GAP)
    } else {
        el().w(GAP).h_full()
    };
    let (key, label, cursor) = match panel {
        Panel::Timeline => ("resize-timeline", "Timeline height", Cursor::ResizeRow),
        Panel::Media => ("resize-media", "Media width", Cursor::ResizeColumn),
        _ => ("resize-chat", "Chat width", Cursor::ResizeColumn),
    };
    let gap = gap.key(key);
    if !zone.open {
        return gap;
    }
    let (min, max) = zone.limits;
    let grip = if across {
        el().size(36.0, 4.0)
    } else {
        el().size(4.0, 36.0)
    };
    gap.role("separator")
        .label(label)
        .center()
        .cursor(cursor)
        .hover_group()
        .on_drag(move |s: &mut Studio, drag: &mut Drag, tx: &mut Tx| {
            let moved = match panel {
                Panel::Timeline => -drag.dy,
                Panel::Media => -drag.dx,
                _ => drag.dx,
            };
            match drag.phase {
                Phase::Down if across && drag.clicks == 2 => {
                    s.panels.timeline_height = None;
                    s.panels.timeline_expanded = false;
                    drag.data = -1.;
                }
                Phase::Move if drag.data < 0. => {}
                Phase::Down => drag.data = zone.size,
                Phase::Move => {
                    tx.instant();
                    s.panels
                        .set_size(panel, (drag.data + moved).clamp(min, max));
                }
                Phase::Up if drag.cancelled() => s.restore_panels(),
                Phase::Up => s.save_panels(),
            }
        })
        .child(grip.radius(2.0).group_fill(k.c.border_strong))
}
