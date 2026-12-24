//! Preview controls and non-exported notes. The same chip is used for drafts and sent messages.
use super::{icons, media_tools::action};
use crate::annotation::{Annotation, COLORS, Line, Pen, scale};
use crate::canvas::{Fit, timecode};
use crate::post::Tab;
use crate::review::{Gesture, Mode};
use crate::studio::Studio;
use rune::{Color, El, Key, PopupItem, PopupMenu, Shape, SurfaceFit, Tx, col, el, row, text};
use rune_kit::Kit;

fn link(
    id: impl Into<String>,
    title: impl Into<String>,
    k: &Kit,
    f: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    rune_kit::Button::new(title.into())
        .variant(rune_kit::ButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Small)
        .on_press(f)
        .build(k)
        .key(id.into())
        .h(26.)
}
pub fn chip(s: &Studio, n: &Annotation, index: Option<usize>, k: &Kit) -> El {
    let note = n.clone();
    let name = note.title();
    let caption = if !n.text.is_empty() {
        n.text.clone()
    } else if let Some(first) = n.lines.first() {
        format!(
            "{} · {} {}",
            first.pen.label(),
            n.lines.len(),
            if n.lines.len() == 1 {
                "stroke"
            } else {
                "strokes"
            }
        )
    } else {
        n.picks
            .iter()
            .map(|pick| pick.label.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let thumb = s.review.photos.cache.get(&n.id);
    let mut line = row()
        .key(format!("reference-{}", n.id))
        .h(44.)
        .w_full()
        .center_y()
        .gap(3.)
        .px(4.)
        .radius(7.)
        .fill(k.c.pressed)
        .child(
            k.interactive(row())
                .role("button")
                .key(format!("jump-{}", n.id))
                .label(name.clone())
                .h(40.)
                .min_w(0.)
                .grow(1.)
                .center_y()
                .gap(6.)
                .children(thumb.map(|t| el().size(42., 32.).pixels_fit(t, SurfaceFit::Fit)))
                .child(
                    col()
                        .min_w(0.)
                        .grow(1.)
                        .gap(2.)
                        .child(
                            text(name)
                                .font(k.ty.small)
                                .color(k.c.icon_accent)
                                .truncate(),
                        )
                        .children((!caption.is_empty()).then(|| {
                            text(caption)
                                .font(k.ty.small)
                                .truncate()
                                .color(k.c.text_base)
                        })),
                )
                .on_press(move |s: &mut Studio| s.show_mark(note.clone())),
        );
    if let Some(i) = index {
        line = line.child(action(
            format!("detach-{i}"),
            "Remove from draft",
            &icons::CLOSE,
            k,
            move |s, _| {
                if i < s.chat.attachments.len() {
                    s.chat.attachments.remove(i);
                    s.save_chats();
                }
            },
        ));
    }
    line
}

pub fn tools(s: &Studio, width: f32, k: &Kit) -> El {
    // The tabs of the panel take some of the row.
    let named = width >= if s.canvas.is_full() { 466. } else { 610. };
    let modes = [
        (Mode::Select, &icons::SELECT, "Select (V)"),
        (Mode::Comment, &icons::CHAT, "Comment (C)"),
        (Mode::Draw, &icons::PENCIL, "Draw (D)"),
    ];
    let choices = modes.map(|(mode, glyph, tip)| {
        let active = s.review.mode == mode;
        let choose = move |s: &mut Studio, tx: &mut Tx| {
            s.choose_tool(mode);
            tx.focus("stage", false);
        };
        let button = if named {
            rune_kit::Button::new(mode.name())
                .variant(rune_kit::ButtonVariant::Ghost)
                .icon(glyph)
                .pressed(active)
                .on_press(choose)
                .build(k)
        } else {
            rune_kit::IconButton::new(glyph)
                .variant(rune_kit::IconButtonVariant::Ghost)
                .pressed(active)
                .side(if width < 270. { 26. } else { 30. })
                .on_press(choose)
                .build(k)
        };
        button
            .key(format!("preview-{}", mode.name().to_lowercase()))
            .label(mode.name())
            .help(tip)
    });
    let focus = action(
        "focus-preview",
        "Focus · keep Chat and Preview",
        &icons::FIT,
        k,
        |s, _| s.review.focus ^= true,
    );
    let video = s.post.tab == Tab::Video;
    let zoom = if s.canvas.zoom == 1. {
        "Fit".into()
    } else {
        format!("{:.0}%", s.canvas.zoom * 100.)
    };
    row()
        .key("preview-tools")
        .role("toolbar")
        .label("Preview tools")
        .w_full()
        .h(44.)
        .center_y()
        .px(8.)
        .gap(2.)
        .children((!s.canvas.is_full()).then(|| super::post::tabs(s, width, k)))
        .children(video.then_some(choices).into_iter().flatten())
        .children(
            s.on_cover()
                .then(|| super::cover::tools(s, width, k))
                .into_iter()
                .flatten(),
        )
        .child(el().grow(1.))
        .children((video && width >= 270.).then(|| {
            link("zoom-preview", zoom, k, zoom_menu).help("Zoom · pinch, scroll or Alt-drag to pan")
        }))
        .children(video.then(|| {
            action(
                "toggle-marks",
                "Show or hide feedback",
                if s.review.hidden {
                    &icons::EYE_OFF
                } else {
                    &icons::EYE
                },
                k,
                |s, _| {
                    s.review.hidden ^= true;
                    s.review.active = None;
                },
            )
        }))
        .children((!s.canvas.is_full()).then(|| {
            if s.review.focus {
                focus.fill(k.c.pressed)
            } else {
                focus
            }
        }))
}
fn zoom_menu(s: &mut Studio, tx: &mut Tx) {
    let options = [
        ("Fit", 1.),
        ("125%", 1.25),
        ("150%", 1.5),
        ("200%", 2.),
        ("300%", 3.),
        ("400%", 4.),
    ];
    let menu = PopupMenu::new().items(
        options
            .map(|(name, z)| PopupItem::new(name, name).checked((s.canvas.zoom - z).abs() < 0.01)),
    );
    tx.popup_menu(menu, "zoom-preview", move |s: &mut Studio, p, _| {
        if let Some((_, z)) = options.into_iter().find(|(n, _)| Some(*n) == p) {
            s.canvas.zoom_at(z, None);
        }
    });
}
pub fn notes(s: &Studio, width: f32, k: &Kit) -> El {
    let n = s
        .chat
        .chats
        .now()
        .marks
        .iter()
        .filter(|m| !m.resolved)
        .count();
    let btn = action(
        "preview-notes",
        "Notes by time",
        &icons::CHAT,
        k,
        notes_menu,
    );
    if width >= 380. {
        link("preview-notes", format!("Notes {n}"), k, notes_menu)
    } else {
        btn
    }
}
fn notes_menu(s: &mut Studio, tx: &mut Tx) {
    let mut notes = s
        .chat
        .chats
        .now()
        .marks
        .iter()
        .filter(|m| !s.review.only_open || !m.resolved)
        .collect::<Vec<_>>();
    notes.sort_by_key(|n| (n.frame, n.number));
    let mut menu = PopupMenu::new()
        .item(PopupItem::new("filter", "Unresolved only").checked(s.review.only_open))
        .separator();
    for n in &notes {
        let label = format!(
            "{} {}  {}",
            if n.resolved { "✓" } else { "" },
            n.title(),
            n.text.chars().take(36).collect::<String>()
        );
        menu = menu.item(PopupItem::new(n.id.clone(), label));
    }
    if notes.is_empty() {
        menu = menu.item(PopupItem::new("empty", "No notes yet").enabled(false));
    }
    tx.popup_menu(menu, "preview-notes", |s: &mut Studio, p, _| match p {
        Some("filter") => s.review.only_open ^= true,
        Some(id) => {
            if let Some(n) = s.chat.chats.now().marks.iter().find(|m| m.id == id) {
                s.show_mark(n.clone());
            }
        }
        _ => {}
    });
}
pub fn ticks(s: &Studio, width: f32, k: &Kit) -> Vec<El> {
    if s.review.hidden {
        return vec![];
    }
    let last = s.history.project().duration.saturating_sub(1).max(1);
    let mut places = std::collections::HashSet::new();
    s.chat
        .chats
        .now()
        .marks
        .iter()
        .filter_map(|m| {
            if m.frame > last || m.resolved && s.review.only_open {
                return None;
            }
            let x = (width - 8.) * m.frame as f32 / last as f32;
            if !places.insert((x / 6.).round() as i32) {
                return None;
            }
            let id = m.id.clone();
            Some(
                el().key(format!("cue-{}", m.number))
                    .absolute(x, 0.)
                    .size(8., 8.)
                    .radius(4.)
                    .fill(if m.resolved {
                        k.c.text_muted
                    } else {
                        k.c.icon_accent
                    })
                    .help(m.title())
                    .on_press(move |s: &mut Studio| s.show_saved_mark(&id)),
            )
        })
        .collect()
}
fn draw(shape: Shape, line: &Line, size: [f32; 2]) -> Shape {
    let points = line.path(size);
    if points.len() < 2 {
        return shape;
    }
    shape.stroke(points, line.width(size), Color::srgb(line.color))
}
pub fn overlay(s: &Studio, fit: Fit, stage: [f32; 2], k: &Kit) -> Vec<El> {
    let r = &s.review;
    let mut out = vec![];
    let [left, top, w, h] = fit.rect([0., 0., fit.size[0], fit.size[1]]);
    let dims = [w, h];
    let mut ink = Shape::new();
    let mut pins: Vec<(f32, f32, Vec<&Annotation>)> = vec![];
    let frame = s.timeline.playhead();
    if !r.hidden {
        for m in &s.chat.chats.now().marks {
            if m.timeline.is_some()
                || !m.applies(frame)
                || m.resolved && r.only_open
                || m.size != s.history.project().size.pixels()
            {
                continue;
            }
            if r.active.as_ref().is_some_and(|a| a.id == m.id) {
                continue;
            }
            for line in &m.lines {
                ink = draw(ink, line, dims);
            }
            let [x, y] = scale(m.at, dims);
            if let Some(group) = pins
                .iter_mut()
                .find(|(u, v, _)| (x - *u).hypot(y - *v) < 22.)
            {
                group.2.push(m);
            } else {
                pins.push((x, y, vec![m]));
            }
        }
        if let Some(m) = &r.active
            && m.timeline.is_none()
            && m.size == s.history.project().size.pixels()
        {
            let [x, y] = scale(m.at, dims);
            for pick in &m.picks {
                if let Some([a, b, r, t]) = pick.rect {
                    let [a, b, c, d] = [a, b, a + r, b + t].map(|n| n * fit.zoom);
                    ink = ink.stroke(
                        vec![[a, b], [c, b], [c, d], [a, d], [a, b]],
                        1.5,
                        Color::srgb(COLORS[1]),
                    );
                }
            }
            for line in &m.lines {
                ink = draw(ink, line, dims);
            }
            pins.push((x, y, vec![m]));
        }
    }
    if let Some(sketch) = &r.sketch {
        for l in &sketch.note.lines {
            ink = draw(ink, l, dims);
        }
        if sketch.note.timeline.is_none() && sketch.note.label == "Comment" {
            let [x, y] = scale(sketch.note.at, dims);
            ink = ink.rounded_rect([x - 6., y - 6., 12., 12.], 6., Color::srgb(COLORS[1]));
        }
    }
    if let Some(Gesture::Ink(line)) = &r.gesture {
        ink = draw(ink, line, dims);
    }
    if let Some(Gesture::Box([x, y], [u, v], _)) = r.gesture {
        let (a, b, c, d) = (x * fit.zoom, y * fit.zoom, u * fit.zoom, v * fit.zoom);
        ink = ink.stroke(
            vec![[a, b], [c, b], [c, d], [a, d], [a, b]],
            1.5,
            Color::srgb(0x61e6ce),
        );
    }
    let mut layer = el()
        .key("review-overlay")
        .absolute(left, top)
        .size(w, h)
        .clip_soft(0.)
        .shape(ink);
    if r.mode == Mode::Select && r.sketch.is_none() {
        for (x, y, marks) in pins {
            let first = marks[0];
            let number = if marks.len() > 1 {
                format!("+{}", marks.len())
            } else {
                first.number.to_string()
            };
            let ids = marks.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
            let key = format!("pin-{}", first.id);
            let anchor = key.clone();
            let pin = k
                .interactive(row())
                .role("button")
                .key(key)
                .help(first.title())
                .label(first.title())
                .absolute(
                    (x - 10.).clamp(0., (w - 21.).max(0.)),
                    (y - 10.).clamp(0., (h - 21.).max(0.)),
                )
                .size(21., 21.)
                .radius(11.)
                .center()
                .fill(Color::srgb(0x17252b))
                .border(
                    1.5,
                    if first.resolved {
                        k.c.text_muted
                    } else {
                        Color::srgb(0x68efdc)
                    },
                )
                .child(text(number).font(k.ty.small).color(Color::WHITE))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if ids.len() == 1 {
                        return s.show_saved_mark(&ids[0]);
                    }
                    let items = s
                        .chat
                        .chats
                        .now()
                        .marks
                        .iter()
                        .filter(|m| ids.contains(&m.id))
                        .map(|m| PopupItem::new(m.id.clone(), m.title()));
                    tx.popup_menu(
                        PopupMenu::new().items(items),
                        anchor.clone(),
                        |s: &mut Studio, p, _| {
                            if let Some(m) = s
                                .chat
                                .chats
                                .now()
                                .marks
                                .iter()
                                .find(|m| Some(m.id.as_str()) == p)
                            {
                                s.show_mark(m.clone());
                            }
                        },
                    );
                });
            layer = layer.child(pin);
        }
    }
    out.push(layer);
    if r.leaving.is_some() {
        out.push(leave(stage, k));
    } else if let Some(sketch) = &r.sketch
        && (sketch.note.label == "Comment" || sketch.editing)
    {
        out.push(editor(s, fit, stage, k));
    } else if let Some(mark) = &r.active {
        out.push(detail(s, mark, fit, stage, k));
    } else if r.can_draw() {
        out.push(paint_tools(s, stage, k));
    }
    out.extend(notice(s, stage, k));
    out
}
/// What went wrong last, at the bottom of the video or of what is shown instead.
pub fn notice(s: &Studio, [width, height]: [f32; 2], k: &Kit) -> Option<El> {
    let words = s.review.notice.clone()?;
    let words = text(words)
        .min_w(0.)
        .truncate()
        .grow(1.)
        .font(k.ty.small)
        .color(k.c.text_base);
    let hide = action("hide-notice", "Dismiss", &icons::CLOSE, k, |s, _| {
        s.review.notice = None
    });
    let line = row().center_y().w_full().child(words).child(hide);
    Some(panel("preview-notice", width - 12., 32., 6., height - 36., k).child(line))
}
fn panel(id: &str, w: f32, h: f32, x: f32, y: f32, k: &Kit) -> El {
    col()
        .key(id.to_owned())
        .absolute(x, y)
        .size(w, h)
        .radius(9.)
        .px(5.)
        .center()
        .fill(k.c.bg_base)
        .border(1., k.c.border_base)
        .on_background_press(|_: &mut Studio| {})
}
fn beside(at: [f32; 2], fit: Fit, [sw, sh]: [f32; 2], w: f32, h: f32) -> [f32; 2] {
    let x = fit.left + fit.zoom * fit.size[0] * at[0];
    let y = fit.top + fit.zoom * fit.size[1] * at[1];
    let l = if x + w + 18. < sw {
        x + 14.
    } else {
        x - w - 14.
    };
    let t = if y + h + 18. < sh {
        y + 14.
    } else {
        y - h - 14.
    };
    [
        l.clamp(4., (sw - w - 4.).max(4.)),
        t.clamp(4., (sh - h - 4.).max(4.)),
    ]
}
fn leave(stage: [f32; 2], k: &Kit) -> El {
    let w = (stage[0] - 12.).min(280.);
    panel(
        "leave-review",
        w,
        96.,
        (stage[0] - w) / 2.,
        (stage[1] - 96.) / 2.,
        k,
    )
    .child(
        text("Keep this feedback?")
            .font(k.ty.small)
            .color(k.c.text_base),
    )
    .child(link("keep-review", "Add to chat", k, |s, _| s.leave_review(true)).fill(k.c.pressed))
    .child(
        row()
            .child(link("discard-review", "Discard", k, |s, _| {
                s.leave_review(false)
            }))
            .child(link("stay-review", "Go back", k, |s, tx| {
                s.review.leaving = None;
                if let Some(sketch) = &mut s.review.sketch
                    && (sketch.editing || sketch.note.label == "Comment")
                {
                    sketch.text.focused = true;
                    tx.focus("comment-body", false);
                } else {
                    tx.focus("stage", false);
                }
            })),
    )
}
fn editor(s: &Studio, fit: Fit, stage: [f32; 2], k: &Kit) -> El {
    let sketch = s.review.sketch.as_ref().unwrap();
    let mark = &sketch.note;
    let w = (stage[0] - 12.).min(294.);
    const HEIGHT: f32 = 121.;
    let [x, y] = beside(mark.at, fit, stage, w, HEIGHT);
    let edit = rune_kit::TextArea::new(&sketch.text)
        .width(None)
        .auto_grow(2, 2)
        .label("Comment")
        .placeholder("What should change?")
        .on_edit_opt(|s: &mut Studio| s.review.sketch.as_mut().map(|e| &mut e.text))
        .on_key(|s: &mut Studio, e, tx: &mut Tx| match e.key {
            Key::Escape => {
                if !s.hold_review(crate::review::Leave::Dismiss) {
                    s.review.reset();
                }
                true
            }
            Key::Enter if !e.mods.shift => {
                save_note(s, tx);
                true
            }
            _ => false,
        })
        .on_submit(save_note)
        .build(k)
        .key("comment-body");
    let region = s
        .timeline
        .region
        .clone()
        .filter(|v| v.contains(&mark.frame));
    let title = format!("#{} · {}", mark.number, timecode(mark.frame, mark.fps));
    let mut last = row().w_full().center_y().gap(3.);
    if !mark.has_path() && (region.is_some() || mark.range.is_some()) {
        let checked = mark.range.is_some();
        last = last.child(
            link(
                "comment-range",
                if checked { "✓ I/O" } else { "I/O" },
                k,
                move |s, tx| {
                    if let Some(n) = &mut s.review.sketch {
                        n.note.range = if checked { None } else { region.clone() };
                        if n.note.timeline.is_some() {
                            n.note.timeline = Some(crate::timeline_refs::Reference::capture(
                                &s.projects.open,
                                &n.doc,
                                &Default::default(),
                                n.note.range.clone(),
                                n.note.frame,
                            ));
                        }
                        n.text.focused = true;
                        tx.focus("comment-body", false);
                    }
                },
            )
            .help("Apply to the loop range"),
        );
    }
    panel("comment-editor", w, HEIGHT, x, y, k)
        .gap(4.)
        .child(
            row()
                .center_y()
                .w_full()
                .child(text(title).font(k.ty.small).grow(1.).color(k.c.text_base))
                .child(action("cancel-note", "Cancel", &icons::CLOSE, k, |s, _| {
                    s.review.reset()
                })),
        )
        .child(edit)
        .child(
            last.child(el().grow(1.)).child(
                link(
                    "add-note",
                    if sketch.editing {
                        "Save"
                    } else {
                        "Add to chat"
                    },
                    k,
                    save_note,
                )
                .fill(k.c.pressed),
            ),
        )
}
fn save_note(s: &mut Studio, tx: &mut Tx) {
    if let Some(sk) = &s.review.sketch {
        if sk.editing {
            s.save_revision();
        } else if !sk.text.text.trim().is_empty() || sk.note.has_path() {
            s.finish_mark(tx);
        }
    }
}
pub(super) fn detail(s: &Studio, m: &Annotation, fit: Fit, stage: [f32; 2], k: &Kit) -> El {
    let w = (stage[0] - 10.).min(304.);
    let [x, y] = beside(m.at, fit, stage, w, 105.);
    let changed = m.changed(s.history.project());
    let key = m.id.clone();
    let mark = m.clone();
    let original = s.review.photos.cache.get(&m.id);
    let saved = s.chat.chats.now().marks.iter().find(|v| v.id == m.id);
    let mut buttons = row().w_full().center_y().gap(1.);
    buttons = buttons.child(action(
        "attach-note",
        "Add to chat",
        &icons::CHAT,
        k,
        move |s, _| s.add_mark(mark.clone()),
    ));
    if let Some(current) = saved {
        buttons = buttons
            .child(action(
                "edit-note",
                "Edit note",
                &icons::PENCIL,
                k,
                |s, tx| {
                    s.revise_mark();
                    tx.focus("comment-body", false);
                },
            ))
            .child(action(
                "resolve-note",
                if current.resolved {
                    "Reopen"
                } else {
                    "Resolve"
                },
                if current.resolved {
                    &icons::UNDO
                } else {
                    &icons::CHECK
                },
                k,
                |s, _| s.resolve_mark(false),
            ))
            .child(action(
                "delete-note",
                "Remove note",
                &icons::TRASH,
                k,
                |s, _| s.resolve_mark(true),
            ));
    }
    let title = if changed {
        "Original frame changed".to_string()
    } else {
        m.title()
    };
    let desc = if m.text.is_empty() {
        m.label.clone()
    } else {
        m.text.clone()
    };
    panel("note-detail", w, 105., x, y, k)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(title)
                        .truncate()
                        .min_w(0.)
                        .grow(1.)
                        .font(k.ty.small)
                        .color(k.c.text_base),
                )
                .child(action("close-detail", "Close", &icons::CLOSE, k, |s, _| {
                    s.review.active = None
                })),
        )
        .child(
            row()
                .w_full()
                .h(42.)
                .gap(4.)
                .center_y()
                .children(original.map(|p| {
                    el().key("note-image")
                        .size(64., 40.)
                        .pixels_fit(p, SurfaceFit::Fit)
                        .help("Open saved frame")
                        .on_press(move |s: &mut Studio, tx: &mut Tx| {
                            let dir = s.projects.library().folder(&s.projects.open);
                            if let Some(file) = crate::annotation::reference(&dir, &key) {
                                if file.is_file() {
                                    let _ = tx.open_path(file);
                                } else {
                                    s.review.notice =
                                        Some("Original image unavailable · thumbnail only".into());
                                }
                            }
                        })
                }))
                .child(
                    text(desc.clone())
                        .help(desc)
                        .font(k.ty.small)
                        .color(k.c.text_base)
                        .min_w(0.)
                        .grow(1.)
                        .truncate(),
                ),
        )
        .child(buttons)
}
pub fn paint_height(width: f32) -> f32 {
    if width < 336. { 66. } else { 36. }
}
fn paint_tools(s: &Studio, stage: [f32; 2], k: &Kit) -> El {
    let w = (stage[0] - 10.).min(390.);
    let narrow = w < 326.;
    let h = paint_height(stage[0]);
    let mut controls = row().h(29.).gap(2.).center_y();
    if w >= 374. {
        for (pen, id, glyph) in [
            (Pen::Pencil, "pencil-pen", &icons::PENCIL),
            (Pen::Arrow, "arrow-pen", &icons::ARROW),
            (Pen::Box, "box-pen", &icons::RECTANGLE),
            (Pen::Oval, "oval-pen", &icons::ELLIPSE),
            (Pen::Erase, "eraser-pen", &icons::ERASER),
        ] {
            let b = action(id, pen.label(), glyph, k, move |s, _| s.review.pen = pen);
            controls = controls.child(if s.review.pen == pen {
                b.fill(k.c.pressed)
            } else {
                b
            });
        }
    } else {
        controls = controls.child(
            link("brush", s.review.pen.label(), k, |s, tx| {
                let menu = PopupMenu::new().items(
                    Pen::ALL
                        .map(|m| PopupItem::new(m.label(), m.label()).checked(m == s.review.pen)),
                );
                tx.popup_menu(menu, "brush", |s: &mut Studio, p, _| {
                    if let Some(pen) = Pen::ALL.into_iter().find(|v| Some(v.label()) == p) {
                        s.review.pen = pen;
                    }
                });
            })
            .fill(k.c.pressed),
        );
    }
    let color = s.review.color;
    controls = controls
        .child(
            rune_kit::IconButton::from_el(
                el().size(16., 16.)
                    .radius(8.)
                    .fill(Color::srgb(COLORS[color])),
            )
            .variant(rune_kit::IconButtonVariant::Ghost)
            .side(22.)
            .help("Stroke color")
            .on_press(move |s: &mut Studio| s.review.color = (color + 1) % COLORS.len())
            .build(k)
            .key("ink-color")
            .label("Stroke color"),
        )
        .child(
            link("ink-width", ["2", "4", "7"][s.review.weight], k, |s, _| {
                s.review.weight = (s.review.weight + 1) % 3
            })
            .help("Stroke width"),
        );
    let actions = row()
        .gap(1.)
        .h(30.)
        .center_y()
        .child(action(
            "undo-ink",
            "Undo stroke",
            &icons::UNDO,
            k,
            |s, _| s.stroke_history(false),
        ))
        .child(action(
            "redo-ink",
            "Redo stroke",
            &icons::REDO,
            k,
            |s, _| s.stroke_history(true),
        ))
        .child(action(
            "clear-ink",
            "Clear drawing",
            &icons::TRASH,
            k,
            |s, _| {
                if let Some(sketch) = &mut s.review.sketch
                    && !sketch.note.lines.is_empty()
                {
                    sketch.push(crate::review::Change::Clear(sketch.note.lines.clone()));
                }
                s.review.gesture = None;
            },
        ))
        .child(
            link("add-drawing", "Add to chat", k, |s, tx| {
                if s.review
                    .sketch
                    .as_ref()
                    .is_some_and(|e| !e.note.lines.is_empty())
                {
                    s.finish_mark(tx);
                } else {
                    s.review.notice = Some("Draw on the frame first".into());
                }
            })
            .fill(k.c.pressed),
        );
    let panel = panel("draw-tools", w, h, (stage[0] - w) / 2., 5., k);
    if narrow {
        panel.child(controls).child(actions)
    } else {
        panel.child(controls.w_full().child(el().grow(1.)).child(actions))
    }
}
