//! The media panel: the project's files as tiles, which can be dragged to the timeline.

use emotion_project::{Asset, Media as Kind};
use rune::{
    Color, Cursor, Drag, El, Phase, PopupAnchor, PopupItem, PopupMenu, ScrollSpec, Shape,
    SurfaceFit, TextStyle, Tx, col, el, icon, row, text,
};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit};

use super::media_tools as tools;
use super::{card, fold_button, icons};
use crate::browser::MediaSource::*;
use crate::canvas::minutes;
use crate::importer::Then;
use crate::layout::{PANEL_HEAD, Panel, Zone};
use crate::media::loudest;
use crate::studio::Studio;
use crate::theme::STAGE;
use rune::GrowthSpec;

const SIDE: f32 = 12.0;
const GAP: f32 = 10.0;
/// How far the pointer goes before a press becomes a drag.
const CLICK: f32 = 4.0;

pub fn view(s: &Studio, zone: Zone, k: &Kit) -> El {
    let card = card("Media", k).label("Media").w(zone.size).h_full();
    if !zone.open {
        return card
            .items_center()
            .child(row().h(PANEL_HEAD).center_y().child(fold_button(
                Panel::Media,
                "Media",
                &icons::MEDIA,
                false,
                k,
            )));
    }
    let head = super::panel_head(Panel::Media, "Media", true, vec![tools::add_button(k)], k)
        .key("media-header");
    let card = match s.media.dropping {
        true => card.border(2.0, k.c.icon_accent),
        false => card,
    };
    card.child(head)
        .children(s.media.problem.as_ref().map(|p| problem(p, k)))
        .child(content(s, zone.size, k))
}

fn problem(words: &str, k: &Kit) -> El {
    row()
        .key("problem")
        .w_full()
        .px(SIDE)
        .pb(8.0)
        .gap(4.0)
        .child(
            text(words.to_owned())
                .role("alert")
                .grow(1.0)
                .min_w(0.0)
                .wrap()
                .font(k.ty.small)
                .color(k.c.danger.fg),
        )
        .child(
            IconButton::new(&icons::CLOSE)
                .variant(IconButtonVariant::Ghost)
                .side(20.0)
                .help("Close")
                .on_press(|s: &mut Studio| s.media.problem = None)
                .build(k)
                .key("close-problem"),
        )
}

fn content(s: &Studio, width: f32, k: &Kit) -> El {
    let b = &s.media.browser;
    let wide = width >= 360.;
    let inner = width - if wide { 88. } else { 0. } - SIDE * 2.;
    let ids = s.media_ids();
    let count = ids.len();
    let across = (((inner + GAP) / (154. + GAP)).floor() as usize).max(2);
    let side = ((inner - GAP * (across - 1) as f32) / across as f32).floor();
    let mut scroll = col()
        .key("media-list")
        .on_key_preview(Studio::media_key)
        .role("list")
        .focusable(true)
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .gap(6.)
        .on_scroll_offset({
            let offset = b.query().scroll.clone();
            move |pos| offset.set(pos.offset[1])
        })
        .on_drawn_layout(|s: &mut Studio, r| s.media.browser.viewport = r)
        .children(tools::tree(s, k));
    if count == 0 {
        let message = match b.source {
            Project if s.media.importer.waiting > 0 => "Importing…",
            Project
                if b.directory.is_some()
                    && b.query().search.text.is_empty()
                    && b.query().filter == crate::media::Filter::All
                    && b.query().usage == crate::browser::Usage::Any =>
            {
                "No files in this folder"
            }
            Project if s.history.project().assets.is_empty() => "Drop media, fonts or documents",
            Library if b.loading() => "Reading the library…",
            Library if b.index.items.is_empty() => "No files in this workspace",
            _ => "No matching media",
        };
        scroll = scroll.child(
            col()
                .key("no-media")
                .w_full()
                .center()
                .gap(9.)
                .py(18.)
                .child(icon(&icons::MEDIA, 26.).color(k.c.text_muted))
                .child(text(message).font(k.ty.small).color(k.c.text_muted).wrap())
                .children((b.source == Project).then(|| {
                    Button::new("Choose files…")
                        .variant(ButtonVariant::Outline)
                        .on_press(|s: &mut Studio, tx: &mut Tx| s.choose_media(Then::Nothing, tx))
                        .build(k)
                        .key("choose-media")
                })),
        );
    } else {
        let k = k.clone();
        let rows = count.div_ceil(across);
        let estimate = side * 9. / 16. + if b.source == Project { 32. } else { 58. };
        let source = b.source;
        let grid = col()
            .key(format!("grid-{}", source.name()))
            .growth(GrowthSpec::default())
            .w_full()
            .virtual_rows(
                rows,
                estimate,
                move |_: &Studio, i| format!("media-row-{i}").into(),
                move |s: &Studio, i| {
                    let first = i * across;
                    row().gap(GAP).pb(GAP).children(
                        ids[first..(first + across).min(count)]
                            .iter()
                            .map(|id| tile(s, id, side, &k)),
                    )
                },
            );
        scroll = scroll.child(grid);
    }
    let main = col()
        .key("media-content")
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .h_full()
        .px(SIDE)
        .gap(6.)
        .child(tools::toolbar(s, count, k))
        .children(
            (count > 0 && s.media.importer.waiting > 0)
                .then(|| text("Importing…").font(k.ty.small).color(k.c.text_muted)),
        )
        .child(scroll)
        .child(tools::footer(s, k));
    col()
        .key("media-body")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .children((!wide).then(|| tools::sources(s, false, k)))
        .child(
            row()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .children(wide.then(|| tools::sources(s, true, k)))
                .child(main),
        )
}

fn tile(s: &Studio, id: &str, width: f32, k: &Kit) -> El {
    let b = &s.media.browser;
    let p = s.history.project();
    let a = s.browsing_asset(id);
    let library = (b.source == Library)
        .then(|| b.index.items.get(id))
        .flatten();
    let variant = (b.source == Catalog).then(|| b.variant(id)).flatten();
    let name = match (a, variant) {
        (Some(a), _) => a.name.clone(),
        (_, Some(v)) => v.preset.title.into(),
        _ => return el(),
    };
    let missing = b.source == Project && s.media.is_missing(id);
    let used = library.map_or_else(|| p.used_assets().filter(|a| *a == id).count(), |i| i.uses);
    let fps = library.map_or(p.fps, |i| i.fps);
    let duration = variant
        .map(|v| v.duration(fps))
        .or_else(|| a?.media.frames());
    let cache = variant.map_or_else(
        || id.to_owned(),
        |v| format!("{}-{}", v.key(), p.size.name()),
    );
    let selected = b.selected.contains(id);
    let h = (width * 9. / 16.).round();
    let mut pic = el().size(width, h).radius(8.).clip_rounded(8.).fill(STAGE);
    if missing {
        pic = pic.child(gone(id, width, h, k));
    } else if let Some(asset) = a
        && matches!(asset.media, Kind::Audio { .. })
    {
        pic = pic.child(wave(s, asset, width, h));
    } else if let Some(asset) = a
        && asset.media == Kind::Document
    {
        pic = pic.child(sheet(asset));
    } else {
        let id = id.to_owned();
        let pixels = s.media.posters.cache.get(&cache);
        pic = pic
            .key(format!("poster-{cache}"))
            .on_visible(move |s: &mut Studio, visible, _| {
                s.poster_visible(&id, s.media.browser.source, cache.clone(), visible)
            })
            .children(pixels.map(|px| {
                el().absolute(0., 0.)
                    .size(width, h)
                    .pixels_fit(px, SurfaceFit::Fit)
            }));
    }
    if used > 0 && !missing {
        let label = match b.source {
            Library => format!("Used ×{used}"),
            _ if p.uses(id).next().is_none() => "On cover".into(),
            _ if used > 1 => format!("Used ×{used}"),
            _ => "In video".into(),
        };
        pic = pic.child(tag(label, k).absolute(4., 4.));
    }
    if let Some(d) = duration.filter(|_| !missing) {
        let time = tag(minutes(d, fps), k);
        pic = pic.child(if b.source == Catalog {
            time.absolute(4., 4.)
        } else {
            row()
                .absolute(0., h - 21.)
                .w(width - 4.)
                .h(17.)
                .justify_end()
                .child(time)
        });
    }
    if let Some(share) = s.media.importer.share(id) {
        pic = pic.child(
            el().absolute(0., h - 3.)
                .size(width * share.clamp(0., 1.), 3.)
                .fill(k.c.icon_accent),
        );
    }
    let ring = if selected {
        k.c.icon_accent
    } else {
        Color::WHITE.alpha(0.)
    };
    let mut tile = col()
        .key(format!("media-item-{id}"))
        .role("listitem")
        .focusable(true)
        .label(name.clone())
        .help(name.clone())
        .w(width)
        .gap(4.)
        .cursor(Cursor::Grab)
        .on_drag({
            let id = id.to_owned();
            move |s: &mut Studio, drag: &mut Drag, tx: &mut Tx| on_drag(s, &id, drag, tx)
        })
        .on_secondary_press({
            let id = id.to_owned();
            move |s: &mut Studio, press, tx: &mut Tx| {
                if !s.media.browser.selected.contains(&id) {
                    s.media.browser.pick(&id, false, false, &[]);
                }
                menu(s, &id, missing, press, tx);
            }
        })
        .child(pic.border(2., ring))
        .child(
            text(name)
                .w(width)
                .px(2.)
                .truncate_middle()
                .font(k.ty.small)
                .color(k.c.text_base),
        );
    if let Some(item) = library {
        let mut sources = item
            .sources
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        if p.asset(id).is_some() && !s.media.is_missing(id) {
            sources = format!("In project · {sources}");
        }
        tile = tile.child(
            text(sources.clone())
                .help(sources)
                .font(k.ty.small)
                .w(width)
                .truncate()
                .color(k.c.text_muted),
        );
    }
    if let Some(v) = variant {
        tile = tile.child(
            row()
                .w_full()
                .h(25.)
                .center_y()
                .child(tools::action(
                    format!("variant-{id}"),
                    "Switch variant",
                    &icons::RIGHT,
                    k,
                    move |s, _| {
                        let variants = &mut s.media.browser.variants;
                        if !variants.remove(v.preset.id) {
                            variants.insert(v.preset.id);
                        }
                    },
                ))
                .child(
                    text(if v.warm { "Coral" } else { "Mint" })
                        .grow(1.)
                        .min_w(0.)
                        .truncate()
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                )
                .child(tools::action(
                    format!("insert-{id}"),
                    "Insert design",
                    &icons::PLUS,
                    k,
                    move |s, _| {
                        s.use_media(
                            vec![v.preset.id.into()],
                            Then::Add {
                                track: None,
                                at: s.timeline.playhead(),
                            },
                        )
                    },
                )),
        );
    }
    tile
}

pub(super) fn tag(words: impl Into<String>, _: &Kit) -> El {
    row()
        .h(17.0)
        .px(5.0)
        .center_y()
        .radius(4.0)
        .fill(Color::BLACK.alpha(0.65))
        .child(
            text(words.into())
                .font(TextStyle::new(10.0, 600.0))
                .color(Color::WHITE),
        )
}

fn gone(id: &str, width: f32, height: f32, k: &Kit) -> El {
    let id = id.to_owned();
    col()
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(Color::BLACK.alpha(0.7))
        .gap(5.0)
        .center()
        .child(
            text("File missing")
                .font(TextStyle::new(11.0, 600.0))
                .color(Color::WHITE),
        )
        .child(
            Button::new("Locate…")
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut Studio, tx: &mut Tx| s.find_media(&id, tx))
                .build(k)
                .key("find-media"),
        )
}

/// A document, by its kind.
pub(super) fn sheet(asset: &Asset) -> El {
    let kind = std::path::Path::new(&asset.file).extension();
    let kind = kind.map(|kind| kind.to_string_lossy().to_uppercase());
    col()
        .w_full()
        .h_full()
        .center()
        .gap(4.0)
        .child(icon(&icons::DOCUMENT, 24.0).color(Color::WHITE.alpha(0.7)))
        .children(kind.map(|kind| {
            text(kind)
                .font(TextStyle::new(10.0, 600.0))
                .color(Color::WHITE.alpha(0.7))
        }))
}

/// The whole waveform of a sound.
pub(super) fn wave(s: &Studio, asset: &Asset, width: f32, height: f32) -> El {
    let Some(peaks) = s.media.peaks(&asset.id) else {
        let glyph = icon(&icons::SOUND, 22.0).color(Color::WHITE.alpha(0.6));
        return el().w_full().h_full().center().child(glyph);
    };
    let seconds = peaks.len() as f64 / f64::from(emotion_render::PEAKS);
    let count = ((width - 16.0) / 3.0).floor();
    let mut bars = Shape::new();
    for i in 0..count as usize {
        let at = |i: usize| seconds * i as f64 / f64::from(count);
        let half = (loudest(peaks, at(i), at(i + 1)).sqrt() * height * 0.32).max(0.75);
        let x = 8.0 + i as f32 * 3.0;
        bars = bars.rect([x, height / 2.0 - half, 2.0, half * 2.0], icons::wave());
    }
    el().absolute(0.0, 0.0).size(width, height).shape(bars)
}

fn on_drag(s: &mut Studio, id: &str, drag: &mut Drag, tx: &mut Tx) {
    let mods = drag.press_mods();
    let multi = s.media.browser.source != Catalog;
    match drag.phase {
        Phase::Down => {
            tx.focus(format!("media-item-{id}"), false);
            if !s.media.browser.selected.contains(id) || mods.cmd || mods.shift {
                let ids = if mods.shift {
                    s.media_ids()
                } else {
                    Vec::new()
                };
                s.media
                    .browser
                    .pick(id, mods.shift && multi, mods.cmd && multi, &ids);
            }
        }
        Phase::Move => {
            if drag.dx.abs().max(drag.dy.abs()) > CLICK || s.media.held.is_some() {
                tx.instant();
                let [x, y] = drag.window_point();
                let camera = s.timeline.camera();
                let dx = x - camera.origin[0];
                let dy = y - camera.origin[1];
                if (0.0..camera.size[0]).contains(&dx) && (0.0..camera.size[1]).contains(&dy) {
                    let speed = |n: f32, limit: f32| (16. - n).max(0.) - (n + 16. - limit).max(0.);
                    let (sx, sy) = (speed(dx, camera.size[0]), speed(dy, camera.size[1]));
                    if sx != 0. || sy != 0. {
                        s.timeline.pan(sx, sy);
                        tx.drag_repeat_after(std::time::Duration::from_millis(16));
                    }
                }
                s.drag_media(id, [x, y], tx.mods().alt);
            }
        }
        Phase::Up if drag.cancelled() => s.cancel_media(),
        Phase::Up => {
            if s.media.held.is_some() {
                s.drop_media();
            } else if drag.clicks == 2 {
                let asset = s.browsing_asset(id);
                let then = match asset.is_some_and(|a| a.media == Kind::Document) {
                    true => Then::Mention,
                    false => Then::Add {
                        track: None,
                        at: s.timeline.playhead(),
                    },
                };
                s.use_media(vec![id.into()], then);
            } else if !mods.cmd && !mods.shift {
                s.media.browser.pick(id, false, false, &[]);
            }
        }
    }
}
fn menu(s: &Studio, id: &str, missing: bool, at: impl Into<PopupAnchor>, tx: &mut Tx) {
    let kind = s.browsing_asset(id).map(|a| a.media);
    let document = kind == Some(Kind::Document);
    let add = match kind {
        Some(Kind::Font) => "Use in selected text",
        _ => "Add to timeline",
    };
    let mut menu = PopupMenu::new()
        .item(PopupItem::new("view", "Preview").enabled(!missing && !document))
        .item(PopupItem::new("add", add).enabled(!missing && !document))
        .item(PopupItem::new("chat", "Add to chat").enabled(!missing));
    match s.media.browser.source {
        Project => {
            menu = menu
                .separator()
                .item(PopupItem::new("reveal", "Show in Finder").enabled(!missing))
                .item(PopupItem::new("find", "Locate file…").enabled(missing))
                .item(PopupItem::new("move", "Move to folder…"))
                .item(PopupItem::new("delete", "Delete media"))
        }
        Library => menu = menu.item(PopupItem::new("import", "Import into project")),
        Catalog => {}
    }
    let id = id.to_owned();
    tx.popup_menu(menu, at, move |s: &mut Studio, pick, tx| match pick {
        Some("view") => s.open_viewer(&id),
        Some("add") => s.use_selection(Then::Add {
            track: None,
            at: s.timeline.playhead(),
        }),
        Some("chat") => s.use_selection(Then::Mention),
        Some("import") => s.use_selection(Then::Nothing),
        Some("reveal") => {
            if let Some(a) = s.history.project().asset(&id) {
                let _ = tx.reveal_path(s.media.files.asset(a));
            }
        }
        Some("find") => s.find_media(&id, tx),
        Some("move") => tools::move_menu(s, tx),
        Some("delete") => s.request_delete(),
        _ => {}
    });
}

/// What is being dragged, under the pointer.
pub fn held(s: &Studio, k: &Kit) -> Option<El> {
    let held = s.media.held.as_ref()?;
    let key = s.media.browser.variant(&held.asset).map_or_else(
        || held.asset.clone(),
        |v| format!("{}-{}", v.key(), s.history.project().size.name()),
    );
    let picture =
        el().size(80., 45.)
            .center()
            .fill(STAGE)
            .child(match s.media.posters.cache.get(&key) {
                Some(px) => el().size(80., 45.).pixels_fit(px, SurfaceFit::Fit),
                None if s
                    .browsing_asset(&held.asset)
                    .is_some_and(|a| a.media == Kind::Document) =>
                {
                    icon(&icons::DOCUMENT, 18.).color(k.c.white)
                }
                None => icon(&icons::SOUND, 18.).color(k.c.white),
            });
    Some(
        picture
            .key("held")
            .a11y_hidden()
            .absolute(held.at[0] + 10.0, held.at[1] + 10.0)
            .radius(6.0)
            .clip_rounded(6.0)
            .border(1.0, k.c.icon_accent)
            .opacity(0.9),
    )
}
