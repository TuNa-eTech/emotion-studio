//! The media panel: the project's files as tiles, which can be dragged to the timeline.

use emotion_project::{Asset, Media as Kind};
use rune::{
    Color, Cursor, Drag, El, Phase, PopupAnchor, PopupItem, PopupMenu, ScrollSpec, Shape,
    SurfaceFit, TextStyle, Tx, col, el, icon, row, text,
};
use rune_kit::{
    Button, ButtonVariant, IconButton, IconButtonVariant, Kit, SegmentedControl, TextInput, glyphs,
};

use super::{card, empty, fold_button, icons};
use crate::canvas::minutes;
use crate::importer::Then;
use crate::layout::{PANEL_HEAD, Panel, STRIP, Zone};
use crate::media::{Filter, loudest};
use crate::studio::Studio;
use crate::theme::STAGE;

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
    let head = row()
        .w_full()
        .h(PANEL_HEAD)
        .pl(16.0)
        .pr((STRIP - 28.0) / 2.0)
        .gap(2.0)
        .center_y()
        .child(
            text("Media")
                .grow(1.0)
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            IconButton::new(&glyphs::PLUS)
                .variant(IconButtonVariant::Ghost)
                .side(28.0)
                .help("Import files")
                .on_press(|s: &mut Studio, tx: &mut Tx| s.choose_media(Then::Nothing, tx))
                .build(k)
                .key("import"),
        )
        .child(fold_button(
            Panel::Media,
            "Media",
            &glyphs::CHEVRONS_RIGHT,
            true,
            k,
        ));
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
            IconButton::new(&glyphs::CLOSE)
                .variant(IconButtonVariant::Ghost)
                .side(20.0)
                .help("Close")
                .on_press(|s: &mut Studio| s.media.problem = None)
                .build(k)
                .key("close-problem"),
        )
}

fn content(s: &Studio, width: f32, k: &Kit) -> El {
    let project = s.history.project();
    let busy = s.media.importer.waiting > 0;
    if project.assets.is_empty() {
        let (title, hint) = match busy {
            true => ("Importing…", "Files are copied into the project."),
            false => ("No media yet", "Drop videos, images or music here."),
        };
        return empty(&icons::MEDIA, title, hint, k)
            .key("no-media")
            .children((!busy).then(|| {
                Button::new("Choose files…")
                    .variant(ButtonVariant::Outline)
                    .on_press(|s: &mut Studio, tx: &mut Tx| s.choose_media(Then::Nothing, tx))
                    .build(k)
                    .key("choose-media")
                    .mt(8.0)
            }));
    }
    let search = TextInput::new(&s.media.search)
        .label("Search media")
        .placeholder("Search media")
        .leading_icon(k.glyph.search)
        .width(None)
        .on_edit(|s: &mut Studio| &mut s.media.search);
    let search = match s.media.search.text.is_empty() {
        true => search,
        false => search.clear_button(),
    };
    let now = Filter::ALL.iter().position(|f| *f == s.media.filter);
    let filter = SegmentedControl::new(&Filter::ALL.map(Filter::name), now)
        .key("media-filter")
        .label("Media type")
        .width(None)
        .on_pick(|s: &mut Studio, i, _| s.media.filter = Filter::ALL[i])
        .build(k);

    let found = s.media.found(project);
    // Two of them side by side, more in a wide panel.
    let inner = width - 2.0 * SIDE;
    let across = ((inner + GAP) / (170.0 + GAP)).floor().max(2.0);
    let side = ((inner - GAP * (across - 1.0)) / across).floor();
    let rows = found
        .chunks(across as usize)
        .enumerate()
        .map(|(i, assets)| {
            let tiles = assets.iter().map(|asset| tile(s, asset, side, k));
            row().key(format!("media-row-{i}")).gap(GAP).children(tiles)
        });
    let none = found
        .is_empty()
        .then(|| note("No matching media.", k).key("none"));
    col()
        .key("media-content")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .child(
            col()
                .key("media-tools")
                .w_full()
                .px(SIDE)
                .gap(8.0)
                .child(search.build(k).key("search-media"))
                .child(filter),
        )
        .children(busy.then(|| note("Importing…", k).key("importing").px(SIDE)))
        .child(
            col()
                .key("media-list")
                .role("list")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(SIDE)
                .pb(SIDE)
                .gap(GAP)
                .scroll(ScrollSpec::default())
                .children(rows)
                .children(none),
        )
}

fn note(words: &'static str, k: &Kit) -> El {
    text(words).font(k.ty.small).color(k.c.text_muted)
}

fn tile(s: &Studio, asset: &Asset, width: f32, k: &Kit) -> El {
    let project = s.history.project();
    let id = asset.id.clone();
    let height = (width * 9.0 / 16.0).round();
    let missing = s.media.is_missing(&id);
    let used = project.uses(&id).next().is_some();
    let length = asset.media.frames().map(|f| minutes(f, project.fps));
    let picture = el()
        .size(width, height)
        .radius(8.0)
        .clip_rounded(8.0)
        .fill(STAGE);
    let picture = match asset.media {
        Kind::Audio { .. } => picture.child(wave(s, asset, width, height)),
        _ => picture.children(s.pictures.tile(&id).filter(|_| !missing).map(|pixels| {
            el().absolute(0.0, 0.0)
                .size(width, height)
                .pixels_fit(pixels, SurfaceFit::Fit)
        })),
    };
    let picture = picture
        .children(used.then(|| tag("In video", k).absolute(5.0, 5.0)))
        .children(length.map(|length| {
            // Wide enough for an hour.
            row()
                .absolute(0.0, height - 22.0)
                .size(width - 5.0, 17.0)
                .justify_end()
                .child(tag(length, k))
        }))
        .children(missing.then(|| gone(&id, width, height, k)))
        .children(s.media.importer.share(&id).map(|share| {
            let share = share.clamp(0.0, 1.0);
            el().absolute(0.0, height - 3.0)
                .size(width * share, 3.0)
                .fill(k.c.icon_accent)
        }));
    let selected = s.media.selected.as_ref() == Some(&id);
    let ring = match selected {
        true => k.c.icon_accent,
        false => Color::WHITE.alpha(0.0),
    };
    let help = match s.media.importer.share(&id) {
        Some(share) => format!(
            "{}\nMaking a light copy for the preview: {:.0}%",
            asset.name,
            share * 100.0
        ),
        None => asset.name.clone(),
    };
    col()
        .key(format!("media-{id}"))
        .role("listitem")
        .label(asset.name.clone())
        .help(help)
        .w(width)
        .gap(4.0)
        .cursor(Cursor::Grab)
        .on_drag({
            let id = id.clone();
            move |s: &mut Studio, drag: &mut Drag, tx: &mut Tx| on_drag(s, &id, drag, tx)
        })
        .on_secondary_press({
            let id = id.clone();
            move |s: &mut Studio, press, tx: &mut Tx| {
                s.media.selected = Some(id.clone());
                menu(&id, used, missing, press, tx);
            }
        })
        .child(picture.border(2.0, ring))
        .child(
            text(asset.name.clone())
                .w(width)
                .px(2.0)
                .truncate_middle()
                .font(k.ty.small)
                .color(k.c.text_base),
        )
}

fn tag(words: impl Into<String>, _: &Kit) -> El {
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

/// The whole waveform of a sound.
fn wave(s: &Studio, asset: &Asset, width: f32, height: f32) -> El {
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
    match drag.phase {
        Phase::Down => s.media.selected = Some(id.into()),
        Phase::Move => {
            if drag.dx.abs().max(drag.dy.abs()) > CLICK || s.media.held.is_some() {
                tx.instant();
                s.drag_media(id, drag.window_point(), tx.mods().alt);
            }
        }
        Phase::Up if drag.cancelled() => s.cancel_media(),
        Phase::Up => {
            if s.media.held.is_some() {
                s.drop_media();
            } else if drag.clicks == 2 {
                s.add_media_at_playhead(id);
            }
        }
    }
}

fn menu(id: &str, used: bool, missing: bool, at: impl Into<PopupAnchor>, tx: &mut Tx) {
    let remove = match used {
        true => "Delete media and its clips",
        false => "Delete media",
    };
    let menu = PopupMenu::new()
        .item(PopupItem::new("add", "Add to timeline").enabled(!missing))
        .item(PopupItem::new("reveal", "Show in Finder").enabled(!missing))
        .item(PopupItem::new("find", "Locate file…").enabled(missing))
        .separator()
        .item(PopupItem::new("remove", remove));
    let id = id.to_owned();
    tx.popup_menu(menu, at, move |s: &mut Studio, picked, tx| match picked {
        Some("add") => s.add_media_at_playhead(&id),
        Some("reveal") => {
            let asset = s.history.project().asset(&id);
            if let Some(file) = asset.map(|a| s.media.files.asset(a))
                && let Err(error) = tx.reveal_path(&file)
            {
                tracing::warn!(%error, "the file cannot be shown");
            }
        }
        Some("find") => s.find_media(&id, tx),
        Some("remove") => s.remove_media(&id),
        _ => {}
    });
}

/// What is being dragged, under the pointer.
pub fn held(s: &Studio, k: &Kit) -> Option<El> {
    let held = s.media.held.as_ref()?;
    let asset = s.history.project().asset(&held.asset)?;
    let picture = el().size(80.0, 45.0).fill(STAGE);
    let picture = match asset.media {
        Kind::Audio { .. } => picture.child(wave(s, asset, 80.0, 45.0)),
        _ => picture.children(
            s.pictures
                .tile(&asset.id)
                .map(|pixels| el().size(80.0, 45.0).pixels_fit(pixels, SurfaceFit::Fit)),
        ),
    };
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
