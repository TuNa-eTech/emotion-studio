//! The preview: the stage, a seek bar and the transport, or what goes with the video when it is
//! posted. Full screen shows only the video.

use emotion_project::Size;
use rune::{Cursor, Drag, El, Icon, PopupItem, PopupMenu, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

use super::{card, cover, icons, post, stage};
use crate::canvas::{Detail, Safe, timecode};
use crate::post::Tab;
use crate::studio::Studio;
use crate::theme;

const TOOLS: f32 = 44.0;
const TRANSPORT: f32 = 44.0;
const SEEK: f32 = 14.0;
const THUMB: f32 = 10.0;
/// Below this width only what cannot be reached by key stays.
const WIDE: f32 = 300.0;

pub fn view(s: &Studio, size: [f32; 2], k: &Kit) -> El {
    card("preview", k)
        .label("Preview")
        .size(size[0], size[1])
        .child(content(s, size, k))
}

/// Covers the window. Dark in both themes, like the stage.
pub fn full_screen(s: &Studio, size: [f32; 2]) -> El {
    let k = theme::kit(true);
    el().key("full-screen")
        .label("Full screen preview")
        .size(size[0], size[1])
        .fill(k.c.bg_base)
        .child(content(s, size, &k))
}

fn content(s: &Studio, [width, height]: [f32; 2], k: &Kit) -> El {
    let below = (height - TOOLS).max(1.0);
    let panel = col()
        .w_full()
        .h_full()
        .child(super::review::tools(s, width, k));
    // Above the buttons at the bottom.
    let under = match s.post.tab {
        Tab::Cover => SEEK + TRANSPORT,
        _ => TRANSPORT,
    };
    let notice = super::review::notice(s, [width, height - under], k);
    match s.post.tab {
        Tab::Video => {
            let stage = (below - SEEK - TRANSPORT).max(1.0);
            panel
                .child(stage::view(s, [width, stage], k))
                .child(seek_bar(s, width, k))
                .child(transport(s, width, k))
        }
        Tab::Cover => {
            let stage = (below - SEEK - TRANSPORT).max(1.0);
            panel
                .child(stage::view(s, [width, stage], k))
                .child(seek_bar(s, width, k))
                .child(cover::bar(s, width, TRANSPORT, k))
                .children(notice)
        }
        Tab::Post => panel
            .child(post::view(s, [width, below], k))
            .children(notice),
    }
}

fn seek_bar(s: &Studio, width: f32, k: &Kit) -> El {
    s.canvas.measure_bar(width);
    // Slides along with the playhead and is cut off at the left edge.
    let passed = el()
        .key("passed")
        .absolute(-width, 0.0)
        .size(width, 3.0)
        .fill(k.c.icon_accent)
        .live_offset(&s.canvas.thumb);
    let thumb = el()
        .key("thumb")
        .absolute(-THUMB / 2.0, (SEEK - THUMB) / 2.0 - 2.0)
        .size(THUMB, THUMB)
        .radius(THUMB / 2.0)
        .fill(k.c.icon_accent)
        .live_offset(&s.canvas.thumb);
    el().key("seek")
        .role("slider")
        .label(match s.on_cover() {
            true => "Cover frame",
            false => "Seek bar",
        })
        .size(width, SEEK)
        .clip_soft(0.0)
        .cursor(Cursor::Pointer)
        .on_drag(|s: &mut Studio, drag: &mut Drag, tx: &mut Tx| {
            if s.on_cover() {
                tx.instant();
                return s.scrub_cover(drag);
            }
            s.seek(s.canvas.frame_at(drag.x, s.history.project()));
            tx.instant();
        })
        .child(
            el().key("bar")
                .absolute(0.0, (SEEK - 3.0) / 2.0 - 2.0)
                .size(width, 3.0)
                .clip_soft(0.0)
                .fill(k.c.border_base)
                .child(passed),
        )
        .child(thumb)
        .children(
            (!s.on_cover())
                .then(|| super::review::ticks(s, width, k))
                .into_iter()
                .flatten(),
        )
}

fn transport(s: &Studio, width: f32, k: &Kit) -> El {
    let wide = width >= WIDE;
    let play = match s.engine.is_playing() {
        true => (&icons::PAUSE, "Pause (Space)"),
        false => (&icons::PLAY, "Play (Space)"),
    };
    let full = match s.canvas.is_full() {
        true => (&icons::SHRINK, "Exit full screen (Esc)"),
        false => (&icons::EXPAND, "Full screen (F)"),
    };
    let project = s.history.project();
    let time = |frame| timecode(frame, project.fps);
    let ratio = Button::new(project.size.name())
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .help("Aspect ratio")
        .on_press(|s: &mut Studio, tx: &mut Tx| ratios(s, tx))
        .build(k)
        .key("ratio");
    row()
        .key("transport")
        .w_full()
        .h(TRANSPORT)
        .px(if width < 218. { 4. } else { 8. })
        .gap(if width < 218. { 1. } else { 2. })
        .center_y()
        .children(wide.then(|| {
            button(
                "back",
                (&icons::PREVIOUS, "Back one frame (,)"),
                k,
                |s, _| {
                    s.step(-1);
                },
            )
        }))
        .child(button("play", play, k, |s, _| s.toggle()))
        .children(wide.then(|| {
            button(
                "forward",
                (&icons::NEXT, "Forward one frame (.)"),
                k,
                |s, _| {
                    s.step(1);
                },
            )
        }))
        .child(
            text(time(s.timeline.playhead()))
                .key("time")
                .w(62.0)
                .pl(4.0)
                .font(k.ty.small)
                .color(k.c.text_base)
                .live_text(&s.canvas.clock),
        )
        .children((width >= 390.).then(|| {
            text(format!("/ {}", time(project.duration)))
                .font(k.ty.small)
                .color(k.c.text_muted)
        }))
        .child(match s.canvas.look.numbers {
            true => numbers(s, k),
            false => el().grow(1.0),
        })
        .child(super::review::notes(s, width, k))
        .children((width >= 450.).then_some(ratio))
        .child(button("more", (&icons::MORE, "View options"), k, options))
        .child(button("full", full, k, Studio::toggle_full_screen))
}

fn button(
    key: &'static str,
    (glyph, help): (&'static Icon, &'static str),
    k: &Kit,
    press: fn(&mut Studio, &mut Tx),
) -> El {
    IconButton::new(glyph)
        .variant(IconButtonVariant::Ghost)
        .side(28.0)
        .help(help)
        .on_press(press)
        .build(k)
        .key(key)
}

fn numbers(s: &Studio, k: &Kit) -> El {
    let stats = format!(
        "{} frames, {} dropped, {:.1} ms",
        s.stats.played,
        s.stats.dropped,
        s.stats.last_cost.as_secs_f64() * 1000.0,
    );
    text(stats)
        .key("stats")
        .pl(8.0)
        .grow(1.0)
        .min_w(0.0)
        .truncate()
        .font(k.ty.small)
        .color(k.c.text_muted)
}

fn ratios(s: &mut Studio, tx: &mut Tx) {
    let now = s.history.project().size;
    let menu = PopupMenu::new().items(Size::ALL.map(|size| {
        let [width, height] = size.pixels();
        let title = format!("{}  ·  {width} × {height}", size.name());
        PopupItem::new(size.name(), title).checked(size == now)
    }));
    tx.popup_menu(menu, "ratio", |s: &mut Studio, picked, _| {
        if let Some(size) = Size::ALL.into_iter().find(|s| Some(s.name()) == picked) {
            s.set_size(size);
        }
    });
}

fn options(s: &mut Studio, tx: &mut Tx) {
    let look = s.canvas.look;
    let vertical = s.history.project().size == Size::Portrait;
    let details = PopupMenu::new().items(
        Detail::ALL.map(|(detail, name)| PopupItem::new(name, name).checked(detail == look.detail)),
    );
    let none = PopupItem::new("no-safe", "None").checked(look.safe.is_none());
    let zones = PopupMenu::new().item(none).items(
        Safe::ALL.map(|(safe, name)| PopupItem::new(name, name).checked(look.safe == Some(safe))),
    );
    let speed = PopupMenu::new().items(
        ["1×", "0.25×", "0.5×", "0.75×", "1.25×", "1.5×", "2×"]
            .iter()
            .enumerate()
            .map(|(i, name)| {
                PopupItem::new(format!("speed-{i}"), *name).checked(s.review.speed == i)
            }),
    );
    let volume = PopupMenu::new().items([0, 25, 50, 75, 100].map(|n| {
        PopupItem::new(format!("volume-{n}"), format!("{n}%")).checked(s.monitor.level() == n)
    }));
    let ratios =
        PopupMenu::new()
            .items(Size::ALL.map(|v| {
                PopupItem::new(v.name(), v.name()).checked(v == s.history.project().size)
            }));
    let menu = PopupMenu::new()
        .submenu("Playback speed", speed)
        .submenu("Monitor volume", volume)
        .item(PopupItem::new("mark-in", "Loop start · I"))
        .item(PopupItem::new("mark-out", "Loop end · O"))
        .item(PopupItem::new("loop-off", "Clear loop").enabled(s.timeline.region.is_some()))
        .separator()
        .submenu("Aspect ratio", ratios)
        .item(PopupItem::new("zoom-in", "Zoom in"))
        .item(PopupItem::new("zoom-out", "Zoom out"))
        .item(PopupItem::new("fit", "Fit preview · 0"))
        .item(PopupItem::new("reset-layout", "Reset layout"))
        .submenu("Preview quality", details)
        .separator()
        .item(PopupItem::new("grid", "Grid").checked(look.grid));
    let menu = match vertical {
        true => menu.submenu("Safe zones", zones),
        // Says why, as the zones are those of apps for vertical videos.
        false => menu.item(PopupItem::new("safe", "Safe zones (9:16 only)").enabled(false)),
    };
    let numbers = PopupItem::new("numbers", "Frame stats").checked(look.numbers);
    tx.popup_menu(
        menu.separator().item(numbers),
        "more",
        |s: &mut Studio, picked, _| {
            let Some(picked) = picked else { return };
            if let Some(i) = picked
                .strip_prefix("speed-")
                .and_then(|s| s.parse::<usize>().ok())
            {
                s.review.speed = i;
                if s.engine.is_playing() {
                    s.engine.play_at(s.review.rate());
                }
                return;
            }
            if let Some(n) = picked
                .strip_prefix("volume-")
                .and_then(|s| s.parse::<u32>().ok())
            {
                s.monitor.set(n);
                return;
            }
            if let Some(size) = Size::ALL.into_iter().find(|v| v.name() == picked) {
                s.set_size(size);
                return;
            }
            match picked {
                "zoom-in" => return s.canvas.zoom_at(s.canvas.zoom * 1.25, None),
                "zoom-out" => return s.canvas.zoom_at(s.canvas.zoom / 1.25, None),
                "fit" => return s.canvas.reset_view(),
                "reset-layout" => {
                    s.panels = Default::default();
                    s.review.focus = false;
                    s.save_panels();
                    return;
                }
                "mark-in" => return s.mark_in(),
                "mark-out" => return s.mark_out(),
                "loop-off" => return s.set_region(None),
                _ => {}
            }
            s.set_look(|look| match picked {
                "grid" => look.grid ^= true,
                "numbers" => look.numbers ^= true,
                "no-safe" => look.safe = None,
                name => {
                    if let Some((detail, _)) = Detail::ALL.into_iter().find(|d| d.1 == name) {
                        look.detail = detail;
                    }
                    if let Some((safe, _)) = Safe::ALL.into_iter().find(|s| s.1 == name) {
                        look.safe = Some(safe);
                    }
                }
            });
        },
    );
}
