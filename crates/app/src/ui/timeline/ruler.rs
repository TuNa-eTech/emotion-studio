//! The frame scale, shared review cues and draggable loop boundaries.
use super::{magnify, wheel};
use crate::studio::Studio;
use crate::timeline::{Camera, Part, RulerDrag, timecode};
use rune::{Drag, El, Phase, PointerEvent, PopupItem, PopupMenu, Shape, TextStyle, Tx, el, text};
use rune_kit::Kit;

// The ruler

pub(super) fn ruler(s: &Studio, camera: Camera, bar: f32, k: &Kit) -> El {
    let width = camera.size[0];
    let ticks = s.timeline.ticks();
    let fps = i64::from(s.history.project().fps);
    let mut marks = Shape::new();
    if let Some(region) = &s.timeline.region {
        let (from, to) = (camera.x(region.start), camera.x(region.end));
        let (from, to) = (from.clamp(-4.0, width + 4.0), to.clamp(-4.0, width + 4.0));
        marks = marks
            .rect([from, 0.0, to - from, bar], k.c.icon_accent.alpha(0.18))
            .rect([from, 13.0, 2.0, bar - 13.], k.c.icon_accent)
            .rect([to - 2.0, 13.0, 2.0, bar - 13.], k.c.icon_accent)
            .rounded_rect([from - 2., bar - 12., 6., 11.], 2., k.c.icon_accent)
            .rounded_rect([to - 4., bar - 12., 6., 11.], 2., k.c.icon_accent);
    }
    for tick in &ticks {
        let height = if tick.major { 10.0 } else { 5.0 };
        let at = [tick.x.round(), bar - height, 1.0, height];
        marks = marks.rect(at, k.c.border_strong);
    }
    let labels = ticks
        .iter()
        .filter(|t| t.major && t.x >= -3. && t.x + 34. < width)
        .map(|tick| {
            let frame = u32::try_from(tick.frame).unwrap_or(0);
            let mut label = timecode(frame, fps as u32);
            if tick.frame % fps == 0 {
                label.truncate(5);
            }
            text(label)
                .key(format!("tick-{frame}"))
                .absolute(tick.x + 4.0, 0.0)
                .font(TextStyle::new(10.0, 400.0))
                .color(k.c.text_muted)
        });
    el().key("ruler")
        .label("Time ruler")
        .size(width, bar)
        .clip_soft(0.0)
        .shape(marks)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_weak)
        .on_drag(|s: &mut Studio, drag: &mut Drag, tx: &mut Tx| {
            drag_ruler(s, drag, tx);
        })
        .on_secondary_press_local(|s: &mut Studio, at: PointerEvent, tx: &mut Tx| {
            s.seek(s.timeline.camera().frame(at.x).floor() as i64);
            let marked = s.timeline.region.is_some();
            let menu = PopupMenu::new()
                .item(PopupItem::new("in", "Start loop here"))
                .item(PopupItem::new("out", "End loop here"))
                .separator()
                .item(PopupItem::new("clear", "Clear loop").enabled(marked));
            tx.popup_menu(
                menu,
                at.window(),
                |s: &mut Studio, picked, _| match picked {
                    Some("in") => s.mark_in(),
                    Some("out") => s.mark_out(),
                    Some("clear") => s.set_region(None),
                    _ => {}
                },
            );
        })
        .on_wheel(wheel)
        .on_magnify(magnify)
        .on_pointer_move_local(|s: &mut Studio, p, tx| {
            s.timeline.hover = Some(p.x);
            tx.instant();
        })
        .on_hover_change(|s: &mut Studio, on, _| {
            if !on {
                s.timeline.hover = None
            }
        })
        .children(labels)
        .children(cues(s, camera, bar, k))
}

pub(super) fn playhead(s: &Studio, height: f32, bar: f32, k: &Kit) -> El {
    let line = Shape::new()
        .rect([5.0, 8.0, 1.0, height - 8.0], k.c.icon_accent)
        .rounded_rect([0.0, 0.0, 11.0, 12.0], 4.0, k.c.icon_accent);
    el().key("playhead")
        .absolute(-5.0, bar)
        .size(11.0, height)
        .shape(line)
        .live_offset(&s.timeline.playhead_at)
}

fn drag_ruler(s: &mut Studio, d: &mut Drag, tx: &mut Tx) {
    tx.instant();
    if d.phase == Phase::Down {
        if s.hold_review(crate::review::Leave::Dismiss) {
            d.data = -1.;
            return;
        }
        s.pause();
        s.timeline.browsing.set(false);
        let c = s.timeline.camera();
        let before = s.timeline.region.clone();
        let part = before.as_ref().and_then(|r| {
            let dl = (c.x(r.start) - d.x).abs();
            let dr = (c.x(r.end) - d.x).abs();
            (dl.min(dr) < 6.).then_some(if dl <= dr { Part::Start } else { Part::End })
        });
        if d.press_mods().shift || part.is_some() {
            let at = (c.frame(d.x).floor() as u32).min(s.history.project().duration - 1);
            s.timeline.ruler_drag = Some(RulerDrag {
                before,
                at,
                part: if d.press_mods().shift {
                    Part::Body
                } else {
                    part.unwrap_or(Part::Body)
                },
            });
        }
    }
    if d.data < 0. {
        return;
    }
    if d.cancelled() {
        if let Some(r) = s.timeline.ruler_drag.take() {
            s.set_region(r.before);
        }
        return;
    }
    let past = d.x.min(0.) + (d.x - d.w).max(0.);
    if past != 0. && d.phase == Phase::Move {
        s.timeline.pan(-past.clamp(-60., 60.) / 4., 0.);
        tx.drag_repeat_after(std::time::Duration::from_millis(16));
    }
    let frame = s.timeline.camera().frame(d.x);
    let at = if let Some(r) = &s.timeline.ruler_drag {
        let end = s.history.project().duration;
        let f = if r.part == Part::Body {
            frame.floor()
        } else {
            frame.round()
        } as u32;
        let interval = r.range(f, end);
        let time = if r.part == Part::End {
            interval.end - 1
        } else if r.part == Part::Start {
            interval.start
        } else {
            f
        };
        s.set_region(Some(interval));
        time
    } else {
        frame.floor() as u32
    };
    s.seek(at.into());
    if d.phase == Phase::Up {
        s.timeline.ruler_drag = None;
    }
}

fn cues(s: &Studio, c: Camera, bar: f32, k: &Kit) -> Vec<El> {
    if s.review.hidden {
        return vec![];
    }
    let notes: Vec<_> = s
        .chat
        .chats
        .now()
        .marks
        .iter()
        .filter(|m| {
            (!s.review.only_open || !m.resolved)
                && m.frame < s.history.project().duration
                && (0.0..=c.size[0]).contains(&c.x(m.frame))
        })
        .collect();
    let mut sorted = notes;
    sorted.sort_by_key(|m| m.frame);
    let mut notes = sorted.as_slice();
    let mut out = vec![];
    while let Some(m) = notes.first() {
        let x = c.x(m.frame).clamp(10., (c.size[0] - 10.).max(10.));
        let n = notes
            .partition_point(|a| c.x(a.frame).min(c.size[0] - 10.) < x + 22.)
            .max(1);
        let list = &notes[..n];
        let id = m.id.clone();
        let key = format!("timeline-note-{}", m.number);
        let anchor = key.clone();
        let menu = PopupMenu::new().items(
            list.iter()
                .map(|m| PopupItem::new(m.id.clone(), format!("{} {}", m.title(), m.text))),
        );
        let label = if n == 1 {
            m.number.to_string()
        } else {
            format!("+{n}")
        };
        out.push(
            el().key(key)
                .absolute(x - 9., bar - 18.)
                .size(18., 17.)
                .role("button")
                .center()
                .radius(8.)
                .fill(if list.iter().all(|m| m.resolved) {
                    k.c.text_muted
                } else {
                    k.c.icon_accent
                })
                .help(format!("{} {}", m.title(), m.text))
                .child(
                    text(label)
                        .font(TextStyle::new(10., 600.))
                        .color(k.c.bg_base),
                )
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if n == 1 {
                        return s.show_saved_mark(&id);
                    }
                    tx.popup_menu(menu.clone(), anchor.clone(), |s: &mut Studio, p, _| {
                        if let Some(id) = p {
                            s.show_saved_mark(id)
                        }
                    });
                }),
        );
        notes = &notes[n..];
    }
    out
}
