//! The picture and what lies over it: guides, outlines, handles, and the bar of the selected
//! element. Like the timeline it takes every press in one area and asks `Canvas` what is there.

use emotion_project::{Content, Size};
use rune::{
    Color, Cursor, Drag, El, Icon, Key, Phase, Shape, SurfaceFit, Tx, col, el, hex, row, text,
    text_input,
};
use rune_kit::{IconButton, IconButtonVariant, Kit, glyphs};

use crate::canvas::{Fit, Safe};
use crate::studio::Studio;
use crate::theme::{STAGE, on_stage};

/// How far the pointer goes before a press becomes a drag.
const CLICK: f32 = 3.0;
const HANDLE: f32 = 9.0;

const BAR: f32 = 264.0;
const BAR_ROW: f32 = 36.0;
/// Space between the bar and the element, or the stage's edge.
const AWAY: f32 = 10.0;

const COLORS: [(&str, &str); 7] = [
    ("#ffffff", "Trắng"),
    ("#0b1020", "Đen"),
    ("#4f46e5", "Chàm"),
    ("#0ea5e9", "Xanh"),
    ("#10b981", "Lục"),
    ("#f59e0b", "Cam"),
    ("#ef4444", "Đỏ"),
];

pub fn view(s: &Studio, size: [f32; 2], k: &Kit) -> El {
    let stage = el()
        .key("stage")
        .size(size[0], size[1])
        .clip_soft(0.0)
        .fill(STAGE);
    if let Some(error) = &s.error {
        return stage.padding(16.0).child(
            text(format!("Xem trước đã dừng: {error}"))
                .wrap()
                .font(k.ty.ui)
                .color(k.c.white),
        );
    }
    let project = s.history.project();
    let fit = s.canvas.measure(size, project.size);
    let [left, top, width, height] = fit.rect([0.0, 0.0, fit.size[0], fit.size[1]]);
    let still = !s.engine.is_playing();
    // Nothing can be dragged while an agent changes the project.
    let free = still && !s.chat.is_working();
    let bar = (free && s.canvas.drag.is_none()).then(|| bar(s, fit, size, k));
    stage
        .role("image")
        .label("Khung hình xem trước")
        .on_drag(match s.chat.is_working() {
            true => |s: &mut Studio, drag: &mut Drag, _: &mut Tx| {
                // A click still stops playback.
                if drag.phase == Phase::Down && s.engine.is_playing() {
                    s.pause();
                }
            },
            false => on_drag,
        })
        .child(
            el().key("picture")
                .absolute(left, top)
                .size(width, height)
                .native_surface(&s.picture, SurfaceFit::Fill),
        )
        .child(
            el().key("guides")
                .absolute(0.0, 0.0)
                .size(size[0], size[1])
                .shape(guides(s, fit, still)),
        )
        .children(free.then(|| handles(s, fit)).into_iter().flatten())
        .children(bar.flatten())
}

/// The grid, the safe zone, what a drag snapped to, and the outlines of what is selected.
fn guides(s: &Studio, fit: Fit, still: bool) -> Shape {
    let [left, top, width, height] = fit.rect([0.0, 0.0, fit.size[0], fit.size[1]]);
    let mut shape = Shape::new();
    if s.canvas.look.grid {
        for i in [1.0, 2.0] {
            let (x, y) = (left + width * i / 3.0, top + height * i / 3.0);
            shape = shape
                .rect([x, top, 1.0, height], Color::WHITE.alpha(0.4))
                .rect([left, y, width, 1.0], Color::WHITE.alpha(0.4));
        }
    }
    if let Some(safe) = safe(s) {
        let [up, right, down, start] = safe.margins();
        let [w, h] = fit.size;
        let covered = [
            [0.0, 0.0, w, up],
            [0.0, h - down, w, down],
            [0.0, up, start, h - up - down],
            [w - right, up, right, h - up - down],
        ];
        for part in covered {
            shape = shape.rect(fit.rect(part), Color::srgb(0xef4444).alpha(0.28));
        }
    }
    let drag = s.canvas.drag.as_ref();
    if let Some([x, y]) = drag.map(|d| d.snapped) {
        if let Some(x) = x {
            let x = left + x * fit.zoom - 0.5;
            shape = shape.rect([x, top, 1.0, height], on_stage());
        }
        if let Some(y) = y {
            let y = top + y * fit.zoom - 0.5;
            shape = shape.rect([left, y, width, 1.0], on_stage());
        }
    }
    if still {
        for (_, found) in s.canvas.outlines(&s.timeline.selected) {
            let rect = fit.rect(found);
            // A dark line outside keeps the outline readable on every picture.
            shape = frame(shape, grown(rect, 1.0), 1.0, Color::BLACK.alpha(0.4));
            shape = frame(shape, rect, 1.5, on_stage());
        }
    }
    shape
}

/// The zones only exist for vertical videos.
fn safe(s: &Studio) -> Option<Safe> {
    let vertical = s.history.project().size == Size::Portrait;
    s.canvas.look.safe.filter(|_| vertical)
}

fn grown([x, y, width, height]: [f32; 4], by: f32) -> [f32; 4] {
    [x - by, y - by, width + 2.0 * by, height + 2.0 * by]
}

fn frame(shape: Shape, [x, y, width, height]: [f32; 4], line: f32, color: Color) -> Shape {
    shape
        .rect([x, y, width, line], color)
        .rect([x, y + height - line, width, line], color)
        .rect([x, y + line, line, height - 2.0 * line], color)
        .rect(
            [x + width - line, y + line, line, height - 2.0 * line],
            color,
        )
}

/// The corners of the only selected element.
fn handles(s: &Studio, fit: Fit) -> Vec<El> {
    let project = s.history.project();
    if s.canvas
        .stretchable(&s.timeline.selected, project)
        .is_none()
    {
        return Vec::new();
    }
    let Some((_, found)) = s.canvas.outlines(&s.timeline.selected).next() else {
        return Vec::new();
    };
    let [x, y, width, height] = fit.rect(found);
    let corners = [
        ("handle-nw", 0.0, 0.0, Cursor::ResizeNwse),
        ("handle-ne", 1.0, 0.0, Cursor::ResizeNesw),
        ("handle-sw", 0.0, 1.0, Cursor::ResizeNesw),
        ("handle-se", 1.0, 1.0, Cursor::ResizeNwse),
    ];
    let corner = |(key, right, down, cursor)| {
        let (x, y) = (x + width * right, y + height * down);
        el().key(key)
            .absolute(x - HANDLE / 2.0, y - HANDLE / 2.0)
            .size(HANDLE, HANDLE)
            .radius(2.0)
            .fill(Color::WHITE)
            .border(1.5, on_stage())
            .cursor(cursor)
    };
    corners.map(corner).into()
}

fn on_drag(s: &mut Studio, drag: &mut Drag, tx: &mut Tx) {
    tx.instant();
    match drag.phase {
        Phase::Down => {
            let mods = drag.press_mods();
            s.press_canvas(drag.x, drag.y, mods.cmd || mods.shift);
        }
        Phase::Move => {
            let far = drag.dx.abs().max(drag.dy.abs()) > CLICK;
            if far || drag.data > 0.0 {
                // From here on it is a drag, even back at the start.
                drag.data = 1.0;
                let mods = tx.mods();
                s.drag_canvas(drag.x, drag.y, mods.alt, mods.shift);
            }
        }
        Phase::Up if drag.cancelled() => s.cancel_canvas(),
        Phase::Up => {
            s.release_canvas();
            if drag.clicks == 2 && drag.data == 0.0 {
                s.start_writing();
            }
        }
    }
}

// The bar

fn bar(s: &Studio, fit: Fit, stage: [f32; 2], k: &Kit) -> Option<El> {
    // Pictures and videos have nothing to change here.
    let (clip, content) = s.selected_content().filter(|(_, c)| c.color().is_some())?;
    let rect = fit.rect(s.canvas.find(clip)?);
    let writing = s.canvas.writing.as_ref().filter(|w| w.0 == clip);
    let rows = 1 + usize::from(writing.is_some()) + usize::from(s.canvas.palette);
    let height = rows as f32 * BAR_ROW;
    let width = BAR.min(stage[0] - 2.0 * AWAY);

    let left = rect[0] + (rect[2] - width) / 2.0;
    let left = left.clamp(AWAY, (stage[0] - width - AWAY).max(AWAY));
    let (above, below) = (rect[1] - height - AWAY, rect[1] + rect[3] + AWAY);
    let last = stage[1] - height - AWAY;
    let top = match () {
        () if below <= last => below,
        () if above >= AWAY => above,
        () => last.max(AWAY),
    };
    let bar = col()
        .key("element-bar")
        .role("toolbar")
        .label("Phần tử đang chọn")
        .absolute(left, top)
        .size(width, height)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        // Presses beside the buttons are not meant for the picture below.
        .on_background_press(|_: &mut Studio| {})
        .child(main_row(content, k));
    let bar = bar.children(writing.map(|(_, edit, _)| {
        line().child(
            text_input(edit, k.ty.ui)
                .single_line()
                .key("words")
                .label("Nội dung chữ")
                .grow(1.0)
                .min_w(0.0)
                .py(4.0)
                .radius(6.0)
                .border(1.0, k.c.border_strong)
                .px(8.0)
                .color(k.c.text_base)
                .caret(k.c.text_base, k.selection())
                .on_edit_opt(|s: &mut Studio| s.canvas.writing.as_mut().map(|w| &mut w.1))
                .on_submit(|s: &mut Studio, _: &mut Tx| s.finish_writing())
                .on_focus_change(|s: &mut Studio, focused, _: &mut Tx| {
                    if !focused {
                        s.finish_writing();
                    }
                })
                .on_input_key(|s: &mut Studio, event, _: &mut Tx| {
                    let cancel = event.key == Key::Escape;
                    if cancel {
                        s.cancel_writing();
                    }
                    cancel
                }),
        )
    }));
    Some(bar.children(s.canvas.palette.then(|| palette(s, content, width, k))))
}

fn line() -> El {
    row().w_full().h(BAR_ROW).px(8.0).gap(4.0).center_y()
}

fn main_row(content: &Content, k: &Kit) -> El {
    let size = content.font_size().map(|size| {
        row()
            .key("font-size")
            .center_y()
            .child(button(
                "smaller",
                &glyphs::MINUS,
                "Chữ nhỏ hơn",
                k,
                |s| {
                    s.grow_font(-4.0);
                },
            ))
            .child(
                text(format!("{size:.0}"))
                    .key("font-size-value")
                    .label(format!("Cỡ chữ {size:.0}"))
                    .w(32.0)
                    .align(rune::Align::Center)
                    .font(k.ty.small)
                    .color(k.c.text_base),
            )
            .child(button(
                "larger",
                &glyphs::PLUS,
                "Chữ lớn hơn",
                k,
                |s| {
                    s.grow_font(4.0);
                },
            ))
    });
    let write = content.text().map(|_| {
        button(
            "write",
            &glyphs::CURSOR_TEXT,
            "Sửa chữ (bấm đúp)",
            k,
            Studio::start_writing,
        )
    });
    let name = match content {
        Content::Rect { .. } => "Hình khối",
        Content::Glow { .. } => "Quầng sáng",
        Content::Text { .. } => "Chữ",
        Content::FrameCounter { .. } => "Bộ đếm",
        Content::Image { .. } | Content::Video { .. } | Content::Audio { .. } => "Media",
    };
    line()
        .child(
            text(name)
                .pl(4.0)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
        .children(size)
        .children(write)
        .children(content.color().map(|color| {
            swatch(color, 20.0, k)
                .key("color")
                .help("Màu")
                .label("Màu")
                .on_press(|s: &mut Studio| s.toggle_palette())
        }))
}

fn palette(s: &Studio, content: &Content, width: f32, k: &Kit) -> El {
    let swatches = COLORS.map(|(color, name)| {
        let ring = match content.color() == Some(color) {
            true => k.c.icon_accent,
            false => k.c.border_base,
        };
        swatch(color, 18.0, k)
            .border(1.5, ring)
            .key(format!("color-{color}"))
            .help(name)
            .label(name)
            .on_press(move |s: &mut Studio| {
                s.set_color(color);
                s.canvas.color = rune::TextEdit::new(color);
            })
    });
    // Only where a whole code fits.
    let code = (width >= 250.0).then(|| {
        text_input(&s.canvas.color, k.ty.small)
            .single_line()
            .key("color-code")
            .label("Mã màu")
            .grow(1.0)
            .min_w(0.0)
            .py(4.0)
            .radius(6.0)
            .border(1.0, k.c.border_strong)
            .px(6.0)
            .color(k.c.text_base)
            .caret(k.c.text_base, k.selection())
            .on_edit(|s: &mut Studio| &mut s.canvas.color)
            .on_submit(|s: &mut Studio, _: &mut Tx| s.finish_color())
    });
    line().children(swatches).children(code)
}

fn swatch(color: &str, side: f32, k: &Kit) -> El {
    el().size(side, side)
        .radius(side / 2.0)
        .fill(hex(color).unwrap_or(Color::WHITE))
        .border(1.0, k.c.border_strong)
        .cursor(Cursor::Pointer)
}

fn button(
    key: &'static str,
    glyph: &'static Icon,
    help: &'static str,
    k: &Kit,
    press: fn(&mut Studio),
) -> El {
    IconButton::new(glyph)
        .variant(IconButtonVariant::Ghost)
        .side(26.0)
        .help(help)
        .on_press(press)
        .build(k)
        .key(key)
}
