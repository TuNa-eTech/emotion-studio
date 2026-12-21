//! Review strokes across tracks live with the conversation. Points are independent of
//! the viewport, so zooming or reordering tracks keeps each point on the same content.
use crate::studio::Studio;
use crate::timeline::{Camera, Tool};
use crate::timeline_refs::Point;
use rune::{Drag, El, Phase, Shape, Tx, el};
use rune_kit::Kit;

pub fn drag(s: &mut Studio, d: &mut Drag, tx: &mut Tx) {
    if d.phase == Phase::Down {
        s.timeline.ink.clear();
        if s.review.sketch.is_some() {
            s.review.notice = Some("Finish the current note first".into());
            d.data = -1.;
            return;
        }
        s.pause();
        s.review.hidden = false;
    }
    if d.data < 0. || d.cancelled() {
        s.timeline.ink.clear();
        return;
    }
    let p = s.history.project();
    let c = s.timeline.camera();
    if let Some(index) = s.timeline.track_at(d.y, p) {
        let frame = (c.frame(d.x).round() as u32).min(p.duration - 1);
        let track = &p.tracks[index].id;
        let y = ((d.y - c.y(p.tracks.len() - 1 - index)) / c.row).clamp(0., 1.);
        let points = &mut s.timeline.ink;
        if !points
            .last()
            .is_some_and(|a| a.track == *track && a.frame == frame && (a.y - y).abs() < 0.035)
        {
            // Bound the number of coordinates included in a chat request.
            if points.len() == 160 {
                *points = points.iter().step_by(2).cloned().collect();
            }
            points.push(Point {
                frame,
                track: track.clone(),
                y,
            });
        }
    }
    if d.phase != Phase::Up {
        return;
    }
    let path = std::mem::take(&mut s.timeline.ink);
    let Some(first) = path.iter().map(|p| p.frame).min() else {
        return;
    };
    let last = path.iter().map(|p| p.frame).max().unwrap_or(first);
    s.timeline.tool = Tool::Select;
    s.set_region(Some(first..last + 1));
    s.comment_time(tx);
    if let Some(reference) = s
        .review
        .sketch
        .as_mut()
        .and_then(|n| n.note.timeline.as_mut())
    {
        reference.path = path;
        reference.label = reference.label.replace("I/O", "Sketch");
    }
}

pub fn overlay(s: &Studio, c: Camera, k: &Kit) -> Option<El> {
    if s.review.hidden {
        return None;
    }
    let p = s.history.project();
    let review = &s.review;
    let marks = s.chat.chats.now().marks.iter().filter(|m| {
        (!m.resolved || !review.only_open) && !review.active.as_ref().is_some_and(|a| a.id == m.id)
    });
    let saved = marks
        .chain(&review.active)
        .chain(review.sketch.iter().map(|n| &n.note))
        .filter_map(|m| Some(&m.timeline.as_ref()?.path));
    let mut shape = Shape::new();
    let mut any = false;
    for path in saved
        .chain([&s.timeline.ink])
        .filter(|path| !path.is_empty())
    {
        let mut points = Vec::with_capacity(path.len());
        for point in path {
            let Some(i) = p.track_index(&point.track) else {
                points.clear();
                break;
            };
            points.push([
                c.x(point.frame),
                c.y(p.tracks.len() - 1 - i) + point.y * c.row,
            ]);
        }
        if let Some(&[x, y]) = points.first() {
            any = true;
            shape = shape.rounded_rect([x - 3., y - 3., 6., 6.], 3., k.c.icon_accent);
            if points.len() > 1 {
                shape = shape
                    .stroke(points.clone(), 4., rune::Color::BLACK.alpha(0.55))
                    .stroke(points, 2.5, k.c.icon_accent);
            }
        }
    }
    any.then(|| {
        el().key("track-ink")
            .absolute(0., 0.)
            .size(c.size[0], c.size[1])
            .shape(shape)
    })
}
