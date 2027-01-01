//! The picture and what lies over it: guides, outlines, handles, and the bar of the selected
//! element. Like the timeline it takes every press in one area and asks `Canvas` what is there.

use emotion_project::{Content, Size};
use rune::{
    Color, Cursor, Drag, El, Icon, Key, Phase, Shape, SurfaceFit, Tx, col, el, hex, row, text,
};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

use super::{icons, picks};
use crate::canvas::{Fit, Safe};
use crate::fonts::picker::Target;
use crate::projects::count;
use crate::request::Kind;
use crate::studio::Studio;
use crate::theme::{STAGE, on_stage};

/// How far the pointer goes before a press becomes a drag.
const CLICK: f32 = 3.0;
const HANDLE: f32 = 9.0;
/// The side of a number on an element.
const NUMBER: f32 = 16.0;

const BAR: f32 = 400.0;
/// Its width with the field for the agent.
const ASKING: f32 = 340.0;
const BAR_ROW: f32 = 36.0;
/// Lines of text in the field for the words, and what each adds to its row.
const LINES: usize = 4;
const LINE: f32 = 20.0;
/// Space between the bar and the element, or the stage's edge.
const AWAY: f32 = 10.0;

pub(super) const COLORS: [(&str, &str); 7] = [
    ("#ffffff", "White"),
    ("#0b1020", "Black"),
    ("#4f46e5", "Indigo"),
    ("#0ea5e9", "Blue"),
    ("#10b981", "Green"),
    ("#f59e0b", "Orange"),
    ("#ef4444", "Red"),
];

pub fn view(s: &Studio, size: [f32; 2], k: &Kit) -> El {
    let stage = el()
        .key("stage")
        .size(size[0], size[1])
        .clip_soft(0.0)
        .fill(STAGE);
    let project = s.history.project();
    let space = if s.review.can_draw() && !s.engine.is_playing() {
        super::review::paint_height(size[0]) + 8.
    } else {
        0.
    };
    let fit = s.canvas.measure_below(size, project.size, space);
    if let Some(error) = &s.error {
        // The original still belongs to Chat and is usable even when media is offline.
        return stage
            .padding(16.)
            .child(
                text(format!("The preview stopped: {error}"))
                    .wrap()
                    .font(k.ty.ui)
                    .color(k.c.white),
            )
            .children(
                s.review
                    .active
                    .as_ref()
                    .map(|mark| super::review::detail(s, mark, fit, size, k)),
            );
    }
    let local = Fit {
        left: 0.,
        top: 0.,
        ..fit
    };
    let [left, top, width, height] = fit.rect([0.0, 0.0, fit.size[0], fit.size[1]]);
    let still = !s.engine.is_playing();
    // Nothing can be dragged while an agent changes the project.
    let selecting = still
        && s.review.mode == crate::review::Mode::Select
        && s.review.active.is_none()
        && s.review.sketch.is_none();
    let free = selecting && !s.chat.is_working();
    let bar = (selecting && s.canvas.drag.is_none() && s.review.gesture.is_none())
        .then(|| bar(s, fit, size, free, k));
    stage
        .role("image")
        .label(match s.on_cover() {
            true => "Cover",
            false => "Preview frame",
        })
        .focusable(true)
        .on_key_preview(|s: &mut Studio, event, tx: &mut Tx| {
            tx.focused() == Some("stage") && s.review_key(event, tx)
        })
        .on_wheel(|s: &mut Studio, e, tx: &mut Tx| {
            if e.mods.shift {
                s.canvas.slide([e.dx, e.dy]);
            } else {
                s.canvas
                    .zoom_at(s.canvas.zoom * (e.dy * 0.004).exp(), Some([e.x, e.y]));
            }
            tx.instant();
            true
        })
        .on_magnify(|s: &mut Studio, e, tx: &mut Tx| {
            s.canvas
                .zoom_at(s.canvas.zoom * (1. + e.delta), Some([e.x, e.y]));
            tx.instant();
            true
        })
        .on_secondary_press_local(|s: &mut Studio, p, tx: &mut Tx| {
            let fit = s.canvas.fit();
            let [a, b] = fit.pixel(p.x, p.y);
            let inside = (0.0..=fit.size[0]).contains(&a) && (0.0..=fit.size[1]).contains(&b);
            let doc = s.shown();
            let layers = s
                .canvas
                .boxes
                .iter()
                .rev()
                .filter(|c| {
                    let [x, y, w, h] = c.rect;
                    inside && a >= x && a <= x + w && b >= y && b <= y + h
                })
                .filter_map(|v| doc.clip(&v.clip))
                .map(|c| {
                    rune::PopupItem::new(format!("layer-{}", c.id), c.label.clone())
                        .enabled(!doc.is_locked(&c.track))
                });
            let menu = rune::PopupMenu::new()
                .items(layers)
                .separator()
                .item(rune::PopupItem::new("in", "Zoom in here"))
                .item(rune::PopupItem::new("reset", "Fit"));
            tx.popup_menu(menu, p.window(), move |s: &mut Studio, key, _| {
                if let Some(id) = key.and_then(|k| k.strip_prefix("layer-")) {
                    if !s.on_cover() {
                        s.choose_tool(crate::review::Mode::Select);
                    }
                    *s.cover.pick(&mut s.timeline) = [id.to_owned()].into();
                } else if key == Some("in") {
                    s.canvas.zoom_at(s.canvas.zoom * 1.5, Some([p.x, p.y]));
                } else if key == Some("reset") {
                    s.canvas.reset_view();
                }
            });
        })
        .on_drag(|s: &mut Studio, drag: &mut Drag, tx: &mut Tx| {
            tx.instant();
            if s.stage_drag(drag, tx) {
                return;
            }
            if s.chat.is_working() {
                if drag.phase == Phase::Down {
                    let m = drag.press_mods();
                    s.pick_canvas(drag.x, drag.y, m.cmd || m.shift);
                }
            } else {
                on_drag(s, drag, tx);
            }
        })
        .child(
            el().key("picture")
                .absolute(left, top)
                .size(width, height)
                .native_surface(&s.picture, SurfaceFit::Fill),
        )
        .child(
            el().key("guides")
                .absolute(left, top)
                .size(width, height)
                .clip_soft(0.)
                .shape(guides(s, local, selecting))
                .children(free.then(|| handles(s, local)).into_iter().flatten())
                .children(
                    selecting
                        .then(|| numbers(s, local, [width, height], k))
                        .into_iter()
                        .flatten(),
                ),
        )
        .children(bar.flatten())
        .children(super::scenes::status(s, size[0], k))
        .children(
            (still && !s.on_cover())
                .then(|| super::review::overlay(s, fit, size, k))
                .into_iter()
                .flatten(),
        )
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
        for (_, found) in s.canvas.outlines(s.picked()) {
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

/// What a message can call the elements, once there are several. The chat has the same numbers.
fn numbers(s: &Studio, fit: Fit, stage: [f32; 2], k: &Kit) -> Vec<El> {
    let selected = s.picked();
    if selected.len() < 2 || s.on_cover() {
        return Vec::new();
    }
    let number = |(clip, found): (&str, [f32; 4])| {
        let [x, y, ..] = fit.rect(found);
        // Half over the corner, and never outside the stage.
        let x = (x - NUMBER / 2.0).clamp(2.0, (stage[0] - NUMBER - 2.0).max(2.0));
        let y = (y - NUMBER / 2.0).clamp(2.0, (stage[1] - NUMBER - 2.0).max(2.0));
        let index = selected.get_index_of(clip)?;
        let number = picks::number(index + 1, k);
        Some(number.key(format!("number-{clip}")).absolute(x, y))
    };
    s.canvas.outlines(selected).filter_map(number).collect()
}

/// The corners of the only selected element.
fn handles(s: &Studio, fit: Fit) -> Vec<El> {
    if s.canvas.stretchable(s.picked(), s.shown()).is_none() {
        return Vec::new();
    }
    let Some((_, found)) = s.canvas.outlines(s.picked()).next() else {
        return Vec::new();
    };
    let [x, y, width, height] = fit.rect(found);
    let corners = [
        ("handle-nw", 0.0, 0.0, Cursor::ResizeNwse),
        ("handle-ne", 1.0, 0.0, Cursor::ResizeNesw),
        ("handle-sw", 0.0, 1.0, Cursor::ResizeNesw),
        ("handle-se", 1.0, 1.0, Cursor::ResizeNwse),
    ];
    let sides = [
        ("handle-w", 0.0, 0.5, Cursor::ResizeEw),
        ("handle-e", 1.0, 0.5, Cursor::ResizeEw),
    ];
    // Only text has a width of its own, and there has to be room between the corners.
    let content = s.selected_content().map(|(_, content)| content);
    let text = content.is_some_and(|c| c.style().is_some()) && height > 2.5 * HANDLE;
    let sides = sides.into_iter().filter(|_| text);
    let handle = |(key, right, down, cursor)| {
        let (x, y) = (x + width * right, y + height * down);
        el().key(key)
            .absolute(x - HANDLE / 2.0, y - HANDLE / 2.0)
            .size(HANDLE, HANDLE)
            .radius(2.0)
            .fill(Color::WHITE)
            .border(1.5, on_stage())
            .cursor(cursor)
    };
    corners.into_iter().chain(sides).map(handle).collect()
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

/// What can be done with the selected elements. `free` is false while an agent works: then it can
/// only be asked for more.
fn bar(s: &Studio, fit: Fit, stage: [f32; 2], free: bool, k: &Kit) -> Option<El> {
    let rect = fit.rect(s.canvas.around(s.picked())?);
    let one = s.selected_content().filter(|_| free);
    let content = one.map(|(_, content)| content);
    let writing = s.canvas.writing.as_ref();
    let writing = writing.filter(|w| one.is_some_and(|(clip, _)| w.0 == clip));
    let palette_of = content.filter(|_| s.canvas.palette);
    let asking = s.canvas.asking.as_ref();
    let rows = 1 + [writing.is_some(), palette_of.is_some(), asking.is_some()]
        .into_iter()
        .filter(|open| *open)
        .count();
    let lines = writing.map_or(1, |(_, edit, _)| {
        edit.text.split('\n').count().clamp(1, LINES)
    });
    let more = (lines - 1) as f32 * LINE;
    let height = rows as f32 * BAR_ROW + more;
    let width = if asking.is_some() { ASKING } else { BAR };
    let width = width.min(stage[0] - 2.0 * AWAY);
    let [left, top] = beside(rect, [width, height], stage);
    s.canvas.bar_above.set(top < rect[1]);
    let bar = col()
        .key("element-bar")
        .role("toolbar")
        .label("Selected elements")
        .absolute(left, top)
        .size(width, height)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        // Presses beside the buttons are not meant for the picture below.
        .on_background_press(|_: &mut Studio| {})
        .child(main_row(s, content, width, k))
        .children(asking.map(|edit| ask_row(edit, k)));
    let bar = bar.children(writing.map(|(_, edit, _)| {
        line().key("words-row").h(BAR_ROW + more).child(
            rune_kit::TextArea::new(edit)
                .width(None)
                .auto_grow(lines, lines)
                .label("Text content")
                .on_edit_opt(|s: &mut Studio| s.canvas.writing.as_mut().map(|w| &mut w.1))
                .on_submit(|s: &mut Studio, tx: &mut Tx| {
                    s.finish_writing();
                    leave_words(s, tx);
                })
                .on_focus_change(|s: &mut Studio, focused, _: &mut Tx| {
                    if !focused {
                        s.finish_writing();
                    }
                })
                .on_key(|s: &mut Studio, event, tx: &mut Tx| {
                    let cancel = event.key == Key::Escape;
                    if cancel {
                        s.cancel_writing();
                        leave_words(s, tx);
                    }
                    cancel
                })
                .build(k)
                .key("words")
                .grow(1.)
                .min_w(0.),
        )
    }));
    Some(bar.children(palette_of.map(|content| palette(s, content, width, k))))
}

/// Without this the focus goes to what is next, on the cover the button that deletes.
fn leave_words(s: &Studio, tx: &mut Tx) {
    if s.on_cover() {
        tx.focus("stage", false);
    }
}

/// Where something goes that belongs to a part of the picture: below it, else above, else at the
/// edge of the stage where it covers less of it.
fn beside(rect: [f32; 4], [width, height]: [f32; 2], stage: [f32; 2]) -> [f32; 2] {
    let left = rect[0] + (rect[2] - width) / 2.0;
    let left = left.clamp(AWAY, (stage[0] - width - AWAY).max(AWAY));
    let (above, below) = (rect[1] - height - AWAY, rect[1] + rect[3] + AWAY);
    let last = stage[1] - height - AWAY;
    let top = match () {
        () if below <= last => below,
        () if above >= AWAY => above,
        () if AWAY + height - rect[1] < rect[1] + rect[3] - last => AWAY,
        () => last.max(AWAY),
    };
    [left, top]
}

/// The field for what the agent should do with the elements.
fn ask_row(edit: &rune::TextEdit, k: &Kit) -> El {
    let input = rune_kit::TextInput::new(edit)
        .width(None)
        .label("What to change")
        .placeholder("What should change?")
        .on_edit_opt(|s: &mut Studio| s.canvas.asking.as_mut())
        .on_submit(|s: &mut Studio, _: &mut Tx| s.finish_asking(true))
        .on_key(|s: &mut Studio, event, _: &mut Tx| {
            match event.key {
                Key::Enter if event.mods.cmd => s.finish_asking(false),
                Key::Escape => s.canvas.asking = None,
                _ => return false,
            }
            true
        })
        .build(k)
        .key("ask-words")
        .grow(1.)
        .min_w(0.);
    line()
        .key("ask-row")
        .child(input)
        .child(button(
            "ask-later",
            &icons::RULES,
            "Add to a list to send together (⌘⏎)",
            k,
            |s, _| s.finish_asking(false),
        ))
        .child(button("ask-now", &icons::SEND, "Send (⏎)", k, |s, _| {
            s.finish_asking(true);
        }))
}

/// The fonts the selected text can be written in.
fn fonts(s: &Studio, menu: rune::PopupMenu) -> rune::PopupMenu {
    let project = s.history.project();
    let now = s.selected_content().and_then(|(_, content)| {
        content.text()?;
        Some(content.font())
    });
    let imported = project.assets.iter().filter(|a| a.font().is_some());
    let Some(now) = now else {
        return menu;
    };
    let free = !s.chat.is_working();
    let item = |id: &str, name: String, checked| {
        rune::PopupItem::new(format!("font:{id}"), name)
            .checked(checked)
            .enabled(free)
    };
    menu.separator()
        .item(item("", "Font: Inter".into(), now.is_none()))
        .items(imported.map(|a| {
            let name = a.name.rsplit_once('.').map_or(&*a.name, |(name, _)| name);
            item(&a.id, format!("Font: {name}"), a.font() == now)
        }))
        .item(rune::PopupItem::new("more-fonts", "More fonts…").enabled(free))
        .item(rune::PopupItem::new("typography", "Typography…").enabled(free))
}

fn line() -> El {
    row().w_full().h(BAR_ROW).px(8.0).gap(4.0).center_y()
}

fn main_row(s: &Studio, content: Option<&Content>, width: f32, k: &Kit) -> El {
    let size = content.and_then(Content::font_size).map(|size| {
        row()
            .key("font-size")
            .center_y()
            .child(button(
                "smaller",
                &icons::MINUS,
                "Smaller text",
                k,
                |s, _| {
                    s.grow_font(-4.0);
                },
            ))
            .child(
                text(format!("{size:.0}"))
                    .key("font-size-value")
                    .label(format!("Text size {size:.0}"))
                    .w(32.0)
                    .align(rune::Align::Center)
                    .font(k.ty.small)
                    .color(k.c.text_base),
            )
            .child(button("larger", &icons::PLUS, "Larger text", k, |s, _| {
                s.grow_font(4.0);
            }))
    });
    let write = content.and_then(Content::text).map(|_| {
        button(
            "write",
            &icons::EDIT_TEXT,
            "Edit text (double-click)",
            k,
            |s, _| s.start_writing(),
        )
    });
    let font = content.filter(|content| content.text().is_some());
    let font = font.filter(|_| width >= 284.).map(|content| {
        let name = s.font_of(content);
        let help = format!("Font: {name}");
        button("font", &icons::FONT, "Font", k, |s, tx| {
            s.pick_font(Target::Words, tx);
        })
        .help(help.clone())
        .label(help)
    });
    let style = content.filter(|content| content.style().is_some() && width >= 314.);
    let typography = style.map(|_| {
        button("typography", &icons::TYPOGRAPHY, "Typography", k, |s, _| {
            s.toggle_typography();
        })
    });
    let project = s.shown();
    let selected = s.picked();
    let first = selected.first().and_then(|id| project.clip(id));
    let name = match selected.len() {
        1 => first
            .map_or("", |clip| Kind::of(&clip.content).name())
            .into(),
        several => count(several as u64, "element"),
    };
    line()
        .key("element-row")
        .child(
            text(if width < 217. { String::new() } else { name })
                .pl(4.0)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
        .children(size.filter(|_| width >= 254.))
        .children(write)
        .children(font)
        .children(typography)
        .children(content.and_then(Content::color).map(|color| {
            swatch(color, 20.0, k)
                .key("color")
                .help("Color")
                .label("Color")
                .on_press(|s: &mut Studio| s.toggle_palette())
        }))
        .child(super::media_tools::action(
            "layer-options",
            "Arrange layers",
            &icons::MORE,
            k,
            |s, tx| {
                let mut menu = rune::PopupMenu::new();
                let cover = s.on_cover();
                for (key, title) in [
                    ("horizontal", "Center horizontally"),
                    ("vertical", "Center vertically"),
                    ("front", "Bring to front"),
                    ("back", "Send to back"),
                    ("bigger", "Larger text"),
                    ("smaller", "Smaller text"),
                ] {
                    let single = s.picked().len() == 1 || cover;
                    let enabled = match key {
                        "front" | "back" => single,
                        "bigger" | "smaller" => s
                            .selected_content()
                            .and_then(|(_, c)| c.font_size())
                            .is_some(),
                        _ => true,
                    };
                    menu = menu.item(
                        rune::PopupItem::new(key, title).enabled(enabled && !s.chat.is_working()),
                    );
                }
                if cover {
                    let free = !s.chat.is_working();
                    menu = menu
                        .separator()
                        .item(rune::PopupItem::new("duplicate", "Duplicate   ⌘D").enabled(free))
                        .item(rune::PopupItem::new("delete", "Delete").enabled(free));
                }
                menu = fonts(s, menu);
                tx.popup_menu(menu, "layer-options", |s: &mut Studio, p, tx| match p {
                    Some("more-fonts") => s.pick_font(Target::Words, tx),
                    Some("typography") => s.toggle_typography(),
                    Some("font:") => s.use_font(None),
                    Some(key) if key.starts_with("font:") => s.use_font(key.get(5..)),
                    Some("bigger") => s.grow_font(4.),
                    Some("smaller") => s.grow_font(-4.),
                    Some("duplicate") => s.duplicate_layers(),
                    Some("delete") => s.delete_layers(),
                    Some(key) => s.arrange_selected(key),
                    _ => {}
                });
            },
        ))
        .children((!s.on_cover()).then(|| {
            if width >= 374. {
                Button::new("Add to chat")
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(Studio::capture_selection)
                    .build(k)
                    .key("attach-selection")
            } else {
                super::media_tools::action(
                    "attach-selection",
                    "Add selection to chat",
                    &icons::CHAT,
                    k,
                    Studio::capture_selection,
                )
            }
        }))
        .children(s.on_cover().then(|| {
            super::media_tools::action("delete-layer", "Delete", &icons::TRASH, k, |s, _| {
                if !s.locked() {
                    s.delete_layers();
                }
            })
        }))
        .children((s.canvas.asking.is_none() && !s.on_cover()).then(|| {
            Button::new("Ask")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .help("Ask the agent about this (A)")
                .on_press(|s: &mut Studio, tx: &mut Tx| s.ask(tx))
                .build(k)
                .key("ask")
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
        rune_kit::TextInput::new(&s.canvas.color)
            .width(None)
            .height(26.)
            .label("Color code")
            .on_edit(|s: &mut Studio| &mut s.canvas.color)
            .on_submit(|s: &mut Studio, _: &mut Tx| s.finish_color())
            .build(k)
            .key("color-code")
            .grow(1.)
            .min_w(0.)
    });
    line().key("palette-row").children(swatches).children(code)
}

pub(super) fn swatch(color: &str, side: f32, k: &Kit) -> El {
    let round = el().size(side, side).radius(side / 2.0);
    k.focus_ring(round.focusable(true), 2.0, 1.0)
        .role("button")
        .fill(hex(color).unwrap_or(Color::WHITE))
        .border(1.0, k.c.border_strong)
        .cursor(Cursor::Pointer)
}

fn button(
    key: &'static str,
    glyph: &'static Icon,
    help: &'static str,
    k: &Kit,
    press: fn(&mut Studio, &mut Tx),
) -> El {
    IconButton::new(glyph)
        .variant(IconButtonVariant::Ghost)
        .side(26.0)
        .help(help)
        .on_press(press)
        .build(k)
        .key(key)
}
