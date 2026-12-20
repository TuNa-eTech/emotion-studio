//! The preview: the stage, a seek bar and the transport. Full screen shows nothing else.

use emotion_project::Size;
use rune::{Cursor, Drag, El, Icon, PopupItem, PopupMenu, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

use super::{card, icons, stage};
use crate::canvas::{Detail, Safe, minutes};
use crate::studio::Studio;
use crate::theme;

const TRANSPORT: f32 = 44.0;
const SEEK: f32 = 14.0;
const THUMB: f32 = 10.0;
/// Below this width only what cannot be reached by key stays.
const WIDE: f32 = 300.0;

pub fn view(s: &Studio, size: [f32; 2], k: &Kit) -> El {
    card("preview", k)
        .label("Xem trước")
        .size(size[0], size[1])
        .child(content(s, size, k))
}

/// Covers the window. Dark in both themes, like the stage.
pub fn full_screen(s: &Studio, size: [f32; 2]) -> El {
    let k = theme::kit(true);
    el().key("full-screen")
        .label("Xem trước toàn màn hình")
        .size(size[0], size[1])
        .fill(k.c.bg_base)
        .child(content(s, size, &k))
}

fn content(s: &Studio, [width, height]: [f32; 2], k: &Kit) -> El {
    let stage = (height - SEEK - TRANSPORT).max(1.0);
    col()
        .w_full()
        .h_full()
        .child(stage::view(s, [width, stage], k))
        .child(seek_bar(s, width, k))
        .child(transport(s, width, k))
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
        .label("Thanh tua")
        .size(width, SEEK)
        .clip_soft(0.0)
        .cursor(Cursor::Pointer)
        .on_drag(|s: &mut Studio, drag: &mut Drag, tx: &mut Tx| {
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
}

fn transport(s: &Studio, width: f32, k: &Kit) -> El {
    let wide = width >= WIDE;
    let play = match s.engine.is_playing() {
        true => (&icons::PAUSE, "Dừng (Space)"),
        false => (&icons::PLAY, "Phát (Space)"),
    };
    let full = match s.canvas.is_full() {
        true => (&icons::SHRINK, "Thoát toàn màn hình (Esc)"),
        false => (&icons::EXPAND, "Toàn màn hình (F)"),
    };
    let project = s.history.project();
    let time = |frame| minutes(frame, project.fps);
    let ratio = Button::new(project.size.name())
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .help("Tỉ lệ khung")
        .on_press(|s: &mut Studio, tx: &mut Tx| ratios(s, tx))
        .build(k)
        .key("ratio");
    row()
        .key("transport")
        .w_full()
        .h(TRANSPORT)
        .px(8.0)
        .gap(2.0)
        .center_y()
        .children(wide.then(|| {
            button(
                "back",
                (&icons::PREVIOUS, "Lùi một khung hình (,)"),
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
                (&icons::NEXT, "Tới một khung hình (.)"),
                k,
                |s, _| {
                    s.step(1);
                },
            )
        }))
        .child(
            text(time(s.timeline.playhead()))
                .key("time")
                .w(36.0)
                .pl(4.0)
                .font(k.ty.small)
                .color(k.c.text_base)
                .live_text(&s.canvas.clock),
        )
        .child(
            text(format!("/ {}", time(project.duration)))
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
        .child(match s.canvas.look.numbers {
            true => numbers(s, k),
            false => el().grow(1.0),
        })
        .child(ratio)
        .child(button("more", (&icons::MORE, "Tùy chọn xem"), k, options))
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
        "{} khung hình, rớt {}, {:.1} ms",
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
    let none = PopupItem::new("no-safe", "Không hiện").checked(look.safe.is_none());
    let zones = PopupMenu::new().item(none).items(
        Safe::ALL.map(|(safe, name)| PopupItem::new(name, name).checked(look.safe == Some(safe))),
    );
    let menu = PopupMenu::new()
        .submenu("Chất lượng xem", details)
        .separator()
        .item(PopupItem::new("grid", "Lưới").checked(look.grid));
    let menu = match vertical {
        true => menu.submenu("Vùng an toàn", zones),
        // Says why, as the zones are those of apps for vertical videos.
        false => menu.item(PopupItem::new("safe", "Vùng an toàn (chỉ 9:16)").enabled(false)),
    };
    let numbers = PopupItem::new("numbers", "Số liệu khung hình").checked(look.numbers);
    tx.popup_menu(
        menu.separator().item(numbers),
        "more",
        |s: &mut Studio, picked, _| {
            let Some(picked) = picked else { return };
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
