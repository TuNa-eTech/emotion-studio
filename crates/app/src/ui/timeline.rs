//! The timeline: a ruler over the tracks, their names on the left. One area takes every press on
//! the clips and asks `Timeline` what is there, so a drag survives the clip moving away.

mod clips;
mod ruler;
mod tracks;
use clips::{after_menu, draw_clip};
use ruler::{playhead, ruler};
use std::collections::BTreeMap;
use tracks::headers;

use emotion_project::{Clip, Project, Spot, Track};
use rune::{
    Cursor, Drag, El, GesturePhase, Phase, PointerEvent, PopupItem, PopupMenu, Shape, Tx, col, el,
    row, text,
};
use rune_kit::Kit;

use super::{card, panel_head, toolbar};
use crate::layout::{PANEL_HEAD, Panel, Zone};

use crate::studio::Studio;

use crate::timeline::{Camera, NARROWEST, Tool, timecode};

/// Width of the sign over the timeline while an agent works.
const SIGN: f32 = 280.0;

/// Space above and below a clip in its track.
const PAD: f32 = 4.0;
/// How far the pointer goes before a press becomes a drag.
const CLICK: f32 = 3.0;

/// `origin` is the panel's top left corner in the window.
pub fn view(s: &Studio, width: f32, zone: Zone, origin: [f32; 2], short: bool, k: &Kit) -> El {
    let card = card("timeline-panel", k)
        .label("Timeline")
        .w(width)
        .h(zone.size);
    if !zone.open {
        s.timeline.fold();
        return card.child(panel_head(
            Panel::Timeline,
            "Timeline",
            false,
            Vec::new(),
            k,
        ));
    }
    let project = s.history.project();
    let header = if width < 960. { 132. } else { 148. };
    let bar = if short { 28. } else { 32. };
    let head = if short { 40. } else { PANEL_HEAD };
    s.timeline.set_density(short);
    let size = [(width - header).max(1.0), (zone.size - head - bar).max(1.0)];
    let origin = [origin[0] + header, origin[1] + head + bar];
    let camera = s.timeline.measure(origin, size, project);
    card.child(toolbar::view(s, width, head, k)).child(
        row()
            .key("timeline")
            .w_full()
            .h(size[1] + bar)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_weak)
            .child(headers(s, project, camera, header, bar, k))
            .child(
                col()
                    .key("time")
                    .size(size[0], size[1] + bar)
                    .clip_soft(0.0)
                    .child(ruler(s, camera, bar, k))
                    .child(lanes(s, project, camera, k))
                    .child(playhead(s, size[1], bar, k)),
            )
            .children(s.chat.is_working().then(|| veil([width, size[1]], bar, k))),
    )
}

/// Keeps the tracks from being changed while an agent works on them. They can still be looked
/// at: scrolled, zoomed and played.
fn veil([width, height]: [f32; 2], bar: f32, k: &Kit) -> El {
    let sign = row()
        .absolute((width - SIGN) / 2.0, height - 44.0)
        .w(SIGN)
        .h(30.0)
        .center()
        .radius(15.0)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        .child(
            text("The agent is editing. The timeline unlocks when it's done.")
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    el().key("veil")
        .role("status")
        .absolute(0.0, bar)
        .size(width, height)
        .fill(k.c.bg_base.alpha(0.35))
        .on_background_press(|_: &mut Studio| {})
        .on_wheel(wheel)
        .on_magnify(magnify)
        .child(sign)
}

// The clips

fn lanes(s: &Studio, project: &Project, camera: Camera, k: &Kit) -> El {
    let [width, height] = camera.size;
    s.pictures.strip.borrow_mut().begin();
    let rows = project.tracks.len();
    let drag = s.timeline.drag.as_ref();
    let placed = drag.map(|d| &d.placed);
    let tracks: BTreeMap<&str, (usize, &Track)> = project
        .tracks
        .iter()
        .rev()
        .enumerate()
        .map(|(row, track)| (track.id.as_str(), (row, track)))
        .collect();

    let mut lines = Shape::new();
    for row in 0..rows {
        let y = camera.y(row) + camera.row - 1.0;
        lines = lines.rect([0.0, y, width, 1.0], k.c.border_weak);
    }
    if let Some((_, to)) = &s.timeline.reordering
        && *to < rows
    {
        lines = lines.rect(
            [0., camera.y(rows - 1 - to), width, camera.row],
            k.c.icon_accent.alpha(0.25),
        );
    }
    if let Some(placed) = placed {
        for clip in &project.clips {
            if placed.contains_key(&clip.id)
                && let Some((row, _)) = tracks.get(clip.track.as_str())
            {
                lines = lines.rounded_rect(
                    [
                        camera.x(clip.start),
                        camera.y(*row) + PAD,
                        camera.x(clip.end()) - camera.x(clip.start),
                        camera.row - 2. * PAD,
                    ],
                    4.,
                    k.c.icon_accent.alpha(0.22),
                );
            }
        }
    }
    // The video ends with its last clip.
    let end = camera.x(project.duration).clamp(0.0, width);
    lines = lines.rect([end, 0.0, width - end, height], k.c.text_base.alpha(0.04));

    let draw = |clip: &Clip| {
        let to = placed.and_then(|p| p.get(&clip.id));
        let (track, start, duration, from) = match to {
            Some(to) => (&to.track, to.start, to.duration, to.from),
            None => (&clip.track, clip.start, clip.duration, clip.content.from()),
        };
        let (row, track) = *tracks.get(track.as_str())?;
        let (left, top) = (camera.x(start), camera.y(row) + PAD);
        let length = camera.x(start + duration) - left;
        // A line of background between clips that touch.
        let length = (length - 1.0).max(NARROWEST);
        let seen = left < width
            && left + length > 0.0
            && top < height
            && top + (camera.row - 2. * PAD) > 0.0;
        seen.then(|| draw_clip(s, clip, track, [left, top, length], from, camera, k))
    };
    // What is dragged is drawn over everything else.
    let held = |clip: &&Clip| placed.is_some_and(|p| p.contains_key(&clip.id));
    let resting = project.clips.iter().filter(|c| !held(c)).filter_map(draw);
    let dragged = project.clips.iter().filter(|c| held(c)).filter_map(draw);

    let snapped = drag.and_then(|d| d.snapped).map(|frame| {
        el().key("snapped")
            .absolute(camera.x(frame) - 1.0, 0.0)
            .size(2.0, height)
            .fill(k.c.icon_accent)
    });
    let marquee = drag.and_then(|d| d.marquee()).map(|[frames, down]| {
        let x = |frame: f64| ((frame - camera.left) * camera.zoom) as f32;
        let (left, right) = (x(frames.start), x(frames.end));
        el().key("marquee")
            .absolute(left, down.start as f32 - camera.top)
            .size(right - left, (down.end - down.start) as f32)
            .radius(3.0)
            .fill(k.c.icon_accent.alpha(0.12))
            .border(1.0, k.c.icon_accent)
    });
    let cursor = match s.timeline.tool {
        Tool::Select => Cursor::Default,
        Tool::Cut | Tool::Ink => Cursor::Crosshair,
    };
    let view = el()
        .key("lanes")
        .label("Clips")
        .size(width, height)
        .clip_soft(0.0)
        .shape(lines)
        .cursor(cursor)
        .on_drag(on_drag)
        .on_secondary_press_local(clip_menu)
        .on_wheel(wheel)
        .on_magnify(magnify)
        .children(project.clips.is_empty().then(|| {
            text("Drop media here to start editing")
                .absolute(12., 12.)
                .font(k.ty.small)
                .color(k.c.text_muted)
        }))
        .children(resting)
        .children(dragged)
        .children(snapped)
        .children(marquee)
        .children(super::timeline_ink::overlay(s, camera, k))
        .children(feedback(s, camera, k))
        .children(landing(s, project, camera, k));
    s.pictures
        .strip
        .borrow_mut()
        .submit(project, &s.media.files);
    view
}

/// Where the tile or the files being dragged would go.
fn landing(s: &Studio, project: &Project, camera: Camera, k: &Kit) -> Option<El> {
    let landing = s.media.landing.as_ref()?;
    let x = camera.x(landing.start);
    let width = (camera.x(landing.start.saturating_add(landing.duration)) - x).max(3.0);
    let rows = project.tracks.len();
    let (y, height) = match &landing.spot {
        Spot::On(track) => {
            let index = project.tracks.iter().position(|t| t.id == *track)?;
            (camera.y(rows - 1 - index) + PAD, camera.row - 2. * PAD)
        }
        // Between two tracks, where the new one comes.
        Spot::New(at) => (camera.y(rows - at.min(&rows)) - 3.0, 6.0),
    };
    let mut shape = Shape::new();
    if let Some(frame) = landing.snapped {
        let at = camera.x(frame) - 1.0;
        shape = shape.rect([at, 0.0, 2.0, camera.size[1]], k.c.icon_accent);
    }
    let body = [x, y, width, height];
    shape = shape.rounded_rect(body, 6.0_f32.min(height / 2.0), k.c.icon_accent.alpha(0.55));
    Some(
        el().key("landing")
            .absolute(0.0, 0.0)
            .size(camera.size[0], camera.size[1])
            .shape(shape),
    )
}

fn on_drag(s: &mut Studio, drag: &mut Drag, tx: &mut Tx) {
    tx.instant();
    if s.timeline.tool == Tool::Ink {
        return super::timeline_ink::drag(s, drag, tx);
    }
    let project = s.history.project().clone();
    match drag.phase {
        Phase::Down if s.timeline.tool == Tool::Cut => {
            let at = s.timeline.camera().frame(drag.x).round() as u32;
            let clip = s.timeline.clip_at(drag.x, drag.y, &project);
            if let Some((clip, _)) = clip {
                s.split(vec![clip.id.clone()], at);
            }
        }
        Phase::Down => {
            let mods = drag.press_mods();
            s.pause();
            let add = mods.cmd || mods.shift || mods.ctrl;
            s.timeline.press(drag.x, drag.y, add, &project);
        }
        Phase::Move => {
            let far = drag.dx.abs().max(drag.dy.abs()) > CLICK;
            if s.timeline.drag.is_none() || !(far || drag.data > 0.0) {
                return;
            }
            // From here on it is a drag, even back at the start.
            drag.data = 1.0;
            let past = drag.x.min(0.0) + (drag.x - s.timeline.camera().size[0]).max(0.0);
            let down = drag.y.min(0.) + (drag.y - s.timeline.camera().size[1]).max(0.);
            if past != 0.0 || down != 0. {
                s.timeline
                    .pan(-past.clamp(-60.0, 60.0) / 4.0, -down.clamp(-60., 60.) / 4.);
                tx.drag_repeat_after(std::time::Duration::from_millis(16));
            }
            let free = tx.mods().alt;
            s.timeline.drag_to(drag.x, drag.y, free, &project);
        }
        Phase::Up if drag.cancelled() => s.timeline.cancel_drag(),
        Phase::Up => {
            let (label, edits) = s.timeline.release();
            s.edit(label, edits);
        }
    }
}

fn clip_menu(s: &mut Studio, at: PointerEvent, tx: &mut Tx) {
    let project = s.history.project().clone();
    let frame = s.timeline.camera().frame(at.x).floor().max(0.0) as u32;
    let Some((clip, _)) = s.timeline.clip_at(at.x, at.y, &project) else {
        let Some(track) = s.timeline.track_at(at.y, &project) else {
            return;
        };
        let track = project.tracks[track].clone();
        let can = !track.locked && project.closing_gap(&track.id, frame).is_some();
        let menu = PopupMenu::new()
            .item(PopupItem::new("gap", "Close gap").enabled(can))
            .item(
                PopupItem::new("paste", "Paste at playhead")
                    .enabled(!s.timeline.clipboard.is_empty()),
            )
            .item(PopupItem::new("chat", "Add to chat"));
        return tx.popup_menu(
            menu,
            at.window(),
            move |s: &mut Studio, picked, tx| match picked {
                Some("gap") => s.close_gap(&track.id, frame),
                Some("paste") => s.paste_clips(),
                Some("chat") => s.attach_time(tx),
                _ => {}
            },
        );
    };
    if !s.timeline.selected.contains(&clip.id) {
        s.timeline.selected = crate::timeline::Timeline::members(&project, &clip.id)
            .into_iter()
            .collect();
    }
    let playhead = s.timeline.playhead();
    let mut selected = s.timeline.selected_clips(&project);
    let cuts = selected.any(|c| c.start < playhead && playhead < c.end());
    let open = !project.is_locked(&clip.track);
    let shows = clip.content.asset().is_some();
    let id = clip.id.clone();
    let grouped = project.groups.iter().any(|g| g.contains(&id));
    let menu = PopupMenu::new()
        .item(PopupItem::new("chat", "Add to chat"))
        .item(PopupItem::new("note", "Comment on time"))
        .item(PopupItem::new("loop", "Loop clip"))
        .item(PopupItem::new("after", "Add media after clip…").enabled(open))
        .item(PopupItem::new("replace", "Replace media…").enabled(open && shows))
        .separator()
        .item(PopupItem::new("copy", "Copy   ⌘C"))
        .item(PopupItem::new("cut", "Cut   ⌘X").enabled(open))
        .item(
            PopupItem::new("paste", "Paste at playhead   ⌘V")
                .enabled(!s.timeline.clipboard.is_empty()),
        )
        .item(PopupItem::new("group", "Group   ⌘G").enabled(open && s.timeline.selected.len() > 1))
        .item(PopupItem::new("ungroup", "Ungroup   ⇧⌘G").enabled(open && grouped))
        .separator()
        .item(PopupItem::new("split", "Split at playhead").enabled(open && cuts))
        .item(PopupItem::new("duplicate", "Duplicate").enabled(open))
        .item(PopupItem::new("zoom", "Zoom to selection"))
        .separator()
        .item(PopupItem::new("delete", "Delete").enabled(open))
        .item(PopupItem::new("ripple", "Ripple delete").enabled(open));
    tx.popup_menu(
        menu,
        at.window(),
        move |s: &mut Studio, picked, tx| match picked {
            Some("chat") => s.attach_time(tx),
            Some("note") => s.comment_time(tx),
            Some("after") => after_menu(s, &id, tx),
            Some("replace") => s.replace_media(&id, tx),
            Some("loop") => {
                if let Some(c) = s.history.project().clip(&id) {
                    let start = c.start;
                    s.set_region(Some(start..c.end()));
                    s.seek(start.into());
                }
            }
            Some("copy") => s.copy_clips(false),
            Some("cut") => s.copy_clips(true),
            Some("paste") => s.paste_clips(),
            Some("group") => s.group(true),
            Some("ungroup") => s.group(false),
            Some("split") => s.split_at_playhead(),
            Some("duplicate") => s.duplicate_selected(),
            Some("zoom") => s.timeline.zoom_to_selection(s.history.project()),
            Some("delete") => s.delete_selected(false),
            Some("ripple") => s.delete_selected(true),
            _ => {}
        },
    );
}

/// Scrolls, or zooms with ⌘ held.
fn wheel(s: &mut Studio, event: rune::WheelEvent, tx: &mut Tx) -> bool {
    tx.instant();
    if event.mods.cmd || event.mods.ctrl {
        let by = f64::from(event.dy.clamp(-30.0, 30.0)) / 100.0;
        s.timeline.zoom(by.exp(), event.x);
    } else if event.mods.shift && event.dx == 0.0 {
        s.timeline.pan(event.dy, 0.0);
    } else {
        s.timeline.pan(event.dx, event.dy);
    }
    true
}

fn magnify(s: &mut Studio, event: rune::MagnifyEvent, tx: &mut Tx) -> bool {
    if event.phase != GesturePhase::Ended {
        s.timeline.zoom(1.0 + f64::from(event.delta), event.x);
        tx.instant();
    }
    true
}

fn feedback(s: &Studio, c: Camera, k: &Kit) -> Option<El> {
    let p = s.history.project();
    let (x, message) = if let Some(d) = s.timeline.drag.as_ref() {
        let (x, delta, blocked) = d.feedback(c, p)?;
        let locked = s
            .timeline
            .selected_clips(p)
            .filter(|clip| p.is_locked(&clip.track))
            .count();
        let suffix = if locked > 0 {
            format!(" · {locked} locked")
        } else {
            String::new()
        };
        let msg = if blocked && locked > 0 {
            format!("{locked} locked · cannot move")
        } else if blocked {
            "Blocked · check tracks".into()
        } else {
            format!("{delta:+}f{suffix}")
        };
        (x, msg)
    } else if let Some(l) = s.media.landing.as_ref() {
        (
            c.x(l.start),
            format!(
                "{} · {} {}",
                timecode(l.start, p.fps),
                if l.duration == 0 {
                    "Import".into()
                } else {
                    format!("{}f", l.duration)
                },
                l.warning.unwrap_or_default()
            ),
        )
    } else {
        let x = s.timeline.hover?;
        let frame = (c.frame(x).floor() as u32).min(p.duration - 1);
        (x, timecode(frame, p.fps))
    };
    Some(
        row()
            .key("timeline-hint")
            .absolute((x + 9.).clamp(0., (c.size[0] - 252.).max(0.)), 5.)
            .h(22.)
            .center_y()
            .px(6.)
            .radius(5.)
            .fill(k.c.bg_base)
            .border(1., k.c.border_base)
            .child(text(message).font(k.ty.small).color(k.c.text_base)),
    )
}
