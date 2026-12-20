//! The timeline: a ruler over the tracks, their names on the left. One area takes every press on
//! the clips and asks `Timeline` what is there, so a drag survives the clip moving away.

use std::collections::BTreeMap;

use emotion_project::{Clip, Project, Spot, Track};
use rune::{
    Color, Cursor, Drag, El, GesturePhase, Icon, Key, Phase, PointerEvent, PopupItem, PopupMenu,
    Shape, TextStyle, Tx, col, el, row, text, text_input,
};
use rune_kit::{IconButton, IconButtonVariant, Kit, glyphs};

use super::{card, icons, panel_head, toolbar};
use crate::layout::{PANEL_HEAD, Panel, Zone};
use crate::media::loudest;
use crate::studio::Studio;
use crate::theme::STAGE;
use crate::timeline::{Camera, NARROWEST, TRACK, Tool, handle, timecode};

const HEADER: f32 = 148.0;
/// Width of the sign over the timeline while an agent works.
const SIGN: f32 = 280.0;
const RULER: f32 = 28.0;
/// Space above and below a clip in its track.
const PAD: f32 = 4.0;
/// Height of a clip's name band.
const BAND: f32 = 16.0;
const CLIP: f32 = TRACK - 2.0 * PAD;
/// Width of a bar of a waveform with the space after it.
const WAVE: f32 = 3.0;
/// How far the pointer goes before a press becomes a drag.
const CLICK: f32 = 3.0;

/// `origin` is the panel's top left corner in the window.
pub fn view(s: &Studio, width: f32, zone: Zone, origin: [f32; 2], k: &Kit) -> El {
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
    let size = [
        (width - HEADER).max(1.0),
        (zone.size - PANEL_HEAD - RULER).max(1.0),
    ];
    let origin = [origin[0] + HEADER, origin[1] + PANEL_HEAD + RULER];
    let camera = s.timeline.measure(origin, size, project);
    card.child(toolbar::view(s, width, k)).child(
        row()
            .key("timeline")
            .w_full()
            .h(size[1] + RULER)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_weak)
            .child(headers(s, project, camera, k))
            .child(
                col()
                    .key("time")
                    .size(size[0], size[1] + RULER)
                    .clip_soft(0.0)
                    .child(ruler(s, camera, k))
                    .child(lanes(s, project, camera, k))
                    .child(playhead(s, size[1] + RULER, k)),
            )
            .children(s.chat.is_working().then(|| veil([width, size[1]], k))),
    )
}

/// Keeps the tracks from being changed while an agent works on them. They can still be looked
/// at: scrolled, zoomed and played.
fn veil([width, height]: [f32; 2], k: &Kit) -> El {
    let sign = row()
        .absolute((width - SIGN) / 2.0, height - 44.0)
        .w(SIGN)
        .h(30.0)
        .center()
        .radius(15.0)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        .child(
            text("Agent đang sửa. Timeline mở lại khi xong.")
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    el().key("veil")
        .role("status")
        .absolute(0.0, RULER)
        .size(width, height)
        .fill(k.c.bg_base.alpha(0.35))
        .on_background_press(|_: &mut Studio| {})
        .on_wheel(wheel)
        .on_magnify(magnify)
        .child(sign)
}

// Track names

fn headers(s: &Studio, project: &Project, camera: Camera, k: &Kit) -> El {
    let rows = project.tracks.iter().rev().enumerate();
    let names = rows.map(|(row, track)| header(s, track, camera.y(row), k));
    let add = IconButton::new(&glyphs::PLUS)
        .variant(IconButtonVariant::Ghost)
        .side(28.0)
        .help("Thêm track")
        .on_press(Studio::add_track)
        .build(k)
        .key("add-track")
        .absolute(10.0, camera.y(project.tracks.len()) + 8.0);
    col()
        .w(HEADER)
        .h_full()
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_weak)
        .child(el().h(RULER))
        .child(
            el().key("headers")
                .size(HEADER, camera.size[1])
                .clip_soft(0.0)
                .on_wheel(|s: &mut Studio, event, tx| {
                    s.timeline.pan(0.0, event.dy);
                    tx.instant();
                    true
                })
                .children(names)
                .child(add),
        )
}

fn header(s: &Studio, track: &Track, y: f32, k: &Kit) -> El {
    let id = &track.id;
    let base = row()
        .key(format!("track-{id}"))
        .label(track.name.clone())
        .absolute(0.0, y)
        .size(HEADER, TRACK)
        .pl(14.0)
        .pr(6.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_weak);
    if let Some((_, edit)) = s.timeline.renaming.as_ref().filter(|(r, _)| r == id) {
        return base.child(
            text_input(edit, k.ty.ui_compact)
                .single_line()
                .key("rename-track")
                .label("Tên track")
                .grow(1.0)
                .min_w(0.0)
                .color(k.c.text_base)
                .caret(k.c.text_base, k.selection())
                .on_edit_opt(|s: &mut Studio| s.timeline.renaming.as_mut().map(|(_, e)| e))
                .on_submit(|s: &mut Studio, _: &mut Tx| s.finish_renaming_track())
                .on_focus_change(|s: &mut Studio, focused, _: &mut Tx| {
                    if !focused {
                        s.finish_renaming_track();
                    }
                })
                .on_input_key(|s: &mut Studio, event, _: &mut Tx| {
                    let cancel = event.key == Key::Escape;
                    if cancel {
                        s.timeline.renaming = None;
                    }
                    cancel
                }),
        );
    }
    let (eye, eye_help) = match track.hidden {
        true => (&glyphs::EYE_OFF, "Hiện track"),
        false => (&glyphs::EYE, "Ẩn track"),
    };
    let (sound, sound_help) = match track.muted {
        true => (&icons::SILENT, "Bật tiếng track"),
        false => (&icons::SOUND, "Tắt tiếng track"),
    };
    let lock = (&glyphs::LOCK, "Mở khóa track");
    base.on_secondary_press({
        let track = track.clone();
        move |_: &mut Studio, press, tx: &mut Tx| track_menu(&track, press, tx)
    })
    .child(
        text(track.name.clone())
            .grow(1.0)
            .min_w(0.0)
            .truncate()
            .font(k.ty.ui_compact)
            .color(if track.hidden {
                k.c.text_muted
            } else {
                k.c.text_base
            }),
    )
    .children(
        track
            .locked
            .then(|| track_button(id, "lock", lock, |t| t.locked = false, k)),
    )
    .child(track_button(
        id,
        "hide",
        (eye, eye_help),
        |t| t.hidden ^= true,
        k,
    ))
    .child(track_button(
        id,
        "mute",
        (sound, sound_help),
        |t| t.muted ^= true,
        k,
    ))
}

fn track_button(
    id: &str,
    name: &str,
    (glyph, help): (&'static Icon, &'static str),
    change: fn(&mut Track),
    k: &Kit,
) -> El {
    let key = format!("{name}-{id}");
    let id = id.to_owned();
    IconButton::new(glyph)
        .variant(IconButtonVariant::Ghost)
        .side(24.0)
        .help(help)
        .on_press(move |s: &mut Studio| s.set_track(&id, help, change))
        .build(k)
        .key(key)
}

fn track_menu(track: &Track, at: rune::PointerPress, tx: &mut Tx) {
    let locked = track.locked;
    let lock = if locked { "Mở khóa" } else { "Khóa" };
    let menu = PopupMenu::new()
        .item(PopupItem::new("rename", "Đổi tên"))
        .item(PopupItem::new("lock", lock))
        .separator()
        .item(PopupItem::new("add", "Thêm track"))
        .item(PopupItem::new("remove", "Xóa track và clip của nó").enabled(!locked));
    let id = track.id.clone();
    tx.popup_menu(menu, at, move |s: &mut Studio, picked, _| match picked {
        Some("rename") => s.start_renaming_track(&id),
        Some("lock") => {
            let label = if locked {
                "Mở khóa track"
            } else {
                "Khóa track"
            };
            s.set_track(&id, label, |t| t.locked ^= true);
        }
        Some("add") => s.add_track(),
        Some("remove") => s.remove_track(&id),
        _ => {}
    });
}

// The ruler

fn ruler(s: &Studio, camera: Camera, k: &Kit) -> El {
    let width = camera.size[0];
    let ticks = s.timeline.ticks();
    let fps = i64::from(s.history.project().fps);
    let mut marks = Shape::new();
    if let Some(region) = &s.timeline.region {
        let (from, to) = (camera.x(region.start), camera.x(region.end));
        let (from, to) = (from.clamp(-4.0, width + 4.0), to.clamp(-4.0, width + 4.0));
        marks = marks
            .rect([from, 0.0, to - from, RULER], k.c.icon_accent.alpha(0.18))
            .rect([from, 0.0, 2.0, RULER], k.c.icon_accent)
            .rect([to - 2.0, 0.0, 2.0, RULER], k.c.icon_accent);
    }
    for tick in &ticks {
        let height = if tick.major { 10.0 } else { 5.0 };
        let at = [tick.x.round(), RULER - height, 1.0, height];
        marks = marks.rect(at, k.c.border_strong);
    }
    let labels = ticks.iter().filter(|t| t.major).map(|tick| {
        let frame = u32::try_from(tick.frame).unwrap_or(0);
        let mut label = timecode(frame, fps as u32);
        if tick.frame % fps == 0 {
            label.truncate(5);
        }
        text(label)
            .key(format!("tick-{frame}"))
            .absolute(tick.x + 4.0, 3.0)
            .font(TextStyle::new(10.0, 400.0))
            .color(k.c.text_muted)
    });
    el().key("ruler")
        .label("Thước thời gian")
        .size(width, RULER)
        .clip_soft(0.0)
        .shape(marks)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_weak)
        .on_drag(|s: &mut Studio, drag: &mut Drag, tx: &mut Tx| {
            let frame = s.timeline.camera().frame(drag.x).floor();
            s.seek(frame as i64);
            tx.instant();
        })
        .on_secondary_press_local(|s: &mut Studio, at: PointerEvent, tx: &mut Tx| {
            s.seek(s.timeline.camera().frame(at.x).floor() as i64);
            let marked = s.timeline.region.is_some();
            let menu = PopupMenu::new()
                .item(PopupItem::new("in", "Bắt đầu vùng phát ở đây"))
                .item(PopupItem::new("out", "Kết thúc vùng phát ở đây"))
                .separator()
                .item(PopupItem::new("clear", "Bỏ vùng phát").enabled(marked));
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
        .children(labels)
}

fn playhead(s: &Studio, height: f32, k: &Kit) -> El {
    let line = Shape::new()
        .rect([5.0, 8.0, 1.0, height - 8.0], k.c.icon_accent)
        .rounded_rect([0.0, 0.0, 11.0, 12.0], 4.0, k.c.icon_accent);
    el().key("playhead")
        .absolute(-5.0, 0.0)
        .size(11.0, height)
        .shape(line)
        .live_offset(&s.timeline.playhead_at)
}

// The clips

fn lanes(s: &Studio, project: &Project, camera: Camera, k: &Kit) -> El {
    let [width, height] = camera.size;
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
        let y = camera.y(row) + TRACK - 1.0;
        lines = lines.rect([0.0, y, width, 1.0], k.c.border_weak);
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
        let seen = left < width && left + length > 0.0 && top < height && top + CLIP > 0.0;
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
        Tool::Cut => Cursor::Crosshair,
    };
    el().key("lanes")
        .label("Các clip")
        .size(width, height)
        .clip_soft(0.0)
        .shape(lines)
        .cursor(cursor)
        .on_drag(on_drag)
        .on_secondary_press_local(clip_menu)
        .on_wheel(wheel)
        .on_magnify(magnify)
        .children(resting)
        .children(dragged)
        .children(snapped)
        .children(marquee)
        .children(landing(s, project, camera, k))
}

/// Where the tile or the files being dragged would go.
fn landing(s: &Studio, project: &Project, camera: Camera, k: &Kit) -> Option<El> {
    let landing = s.media.landing.as_ref()?;
    let x = camera.x(landing.start);
    let width = (camera.x(landing.start + landing.duration) - x).max(3.0);
    let rows = project.tracks.len();
    let (y, height) = match &landing.spot {
        Spot::On(track) => {
            let index = project.tracks.iter().position(|t| t.id == *track)?;
            (camera.y(rows - 1 - index) + PAD, CLIP)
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

fn draw_clip(
    s: &Studio,
    clip: &Clip,
    track: &Track,
    [left, top, width]: [f32; 3],
    from: u32,
    camera: Camera,
    k: &Kit,
) -> El {
    let key = clip.id.as_str();
    let lane = camera.size[0];
    // Below the band, in the shape of the video.
    let [across, down] = s.history.project().size.pixels().map(|side| side as f32);
    let picture_width = (CLIP - BAND) * across / down;
    // Only the pictures in view: a long clip zoomed in would have hundreds.
    let first = (-left / picture_width).floor().max(0.0) as usize;
    let last = ((lane - left).min(width) / picture_width).ceil().max(0.0) as usize;
    let strip = s.pictures.get(key).map(|picture| {
        (first..last).map(move |i| {
            el().key(format!("{key}-{i}"))
                .absolute(i as f32 * picture_width, BAND)
                .size(picture_width, CLIP - BAND)
                .pixels(picture)
        })
    });
    let mut drawn = el()
        .key(key)
        .label(clip.label.clone())
        .absolute(left, top)
        .size(width, CLIP)
        .radius(8.0_f32.min(width / 2.0))
        .clip_rounded(8.0_f32.min(width / 2.0))
        .fill(STAGE)
        .children(strip.into_iter().flatten())
        .children(sound(s, clip, track, [left, width], from, camera));
    if width > 28.0 {
        // The name stays in view while the clip is scrolled past the left edge. The clip cuts it
        // off: `truncate` would lay the text out again at every zoom step.
        let inset = (-left).max(0.0) + 8.0;
        drawn = drawn.child(
            text(clip.label.clone())
                .key(format!("{key}-name"))
                .absolute(inset, 1.0)
                .font(TextStyle::new(10.0, 600.0))
                .color(Color::WHITE),
        );
    }
    if track.hidden {
        // A cover, as clips that let each other through are hard to read.
        let cover = el().absolute(0.0, 0.0).size(width, CLIP);
        drawn = drawn.child(cover.fill(k.c.bg_base.alpha(0.6)));
    }
    // The thin line keeps clips that overlap apart.
    drawn = match s.timeline.selected.contains(key) {
        true => drawn.border(2.0, k.c.icon_accent),
        false => drawn.border(1.0, Color::WHITE.alpha(0.2)),
    };
    if s.timeline.tool == Tool::Select && !track.locked {
        let grip = handle(width);
        let edge = |x: f32| {
            el().absolute(x, 0.0)
                .size(grip, CLIP)
                .cursor(Cursor::ResizeEw)
        };
        drawn = drawn.child(edge(0.0)).child(edge(width - grip));
    }
    drawn
}

/// The waveform of what a clip plays, and its fades. Only what is in view.
fn sound(
    s: &Studio,
    clip: &Clip,
    track: &Track,
    [left, width]: [f32; 2],
    from: u32,
    camera: Camera,
) -> Option<El> {
    // While a slider moves, the clip is as it would become.
    let clip = s
        .mixing_draft
        .as_ref()
        .filter(|c| c.id == clip.id)
        .unwrap_or(clip);
    let (first, last) = ((-left).max(0.0), width.min(camera.size[0] - left));
    let mut shape = Shape::new();
    let mut empty = true;
    let peaks = clip.content.asset().and_then(|a| s.media.peaks(a));
    if let Some((peaks, volume)) = peaks.zip(clip.content.volume()) {
        // Under the pictures of a video, the whole height of a sound.
        let height = match clip.content.is_drawn() {
            true => 12.0,
            false => CLIP - BAND - 4.0,
        };
        let floor = CLIP - 2.0;
        if clip.content.is_drawn() {
            let behind = [first, floor - height - 1.0, last - first, height + 3.0];
            shape = shape.rect(behind, Color::BLACK.alpha(0.55));
        }
        let color = match track.muted || volume == 0.0 {
            true => Color::WHITE.alpha(0.25),
            false => icons::wave(),
        };
        let fps = f64::from(s.history.project().fps);
        let second = |x: f32| (f64::from(from) + f64::from(x) / camera.zoom) / fps;
        // Bars stay on the same part of the file as the clip scrolls.
        let mut x = (first / WAVE).floor() * WAVE;
        while x < last {
            // The root lets quiet parts be seen next to loud ones.
            let loud = loudest(peaks, second(x), second(x + WAVE)) * volume.max(0.05);
            let tall = (loud.min(1.0).sqrt() * height).max(1.0);
            shape = shape.rect([x, floor - tall, WAVE - 1.0, tall], color);
            x += WAVE;
        }
        empty = false;
    }
    let [fade_in, fade_out] = clip.fade.map(|f| (f64::from(f) * camera.zoom) as f32);
    for (edge, inner, fade) in [
        (0.0, fade_in.min(width), fade_in),
        (width, (width - fade_out).max(0.0), fade_out),
    ] {
        if fade > 0.0 {
            let corner = [[edge, BAND], [inner, BAND], [edge, CLIP]];
            shape = shape.fill(corner, Color::BLACK.alpha(0.5));
            empty = false;
        }
    }
    let drawn = el()
        .key(format!("{}-sound", clip.id))
        .absolute(0.0, 0.0)
        .size(width, CLIP)
        .shape(shape);
    (!empty).then_some(drawn)
}

fn on_drag(s: &mut Studio, drag: &mut Drag, tx: &mut Tx) {
    tx.instant();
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
            let add = mods.cmd || mods.shift;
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
            if past != 0.0 {
                s.timeline.pan(-past.clamp(-60.0, 60.0) / 4.0, 0.0);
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
        let menu = PopupMenu::new().item(PopupItem::new("gap", "Đóng khoảng trống").enabled(can));
        return tx.popup_menu(menu, at.window(), move |s: &mut Studio, picked, _| {
            if picked.is_some() {
                s.close_gap(&track.id, frame);
            }
        });
    };
    if !s.timeline.selected.contains(&clip.id) {
        s.timeline.selected = [clip.id.clone()].into();
    }
    let playhead = s.timeline.playhead();
    let mut selected = s.timeline.selected_clips(&project);
    let cuts = selected.any(|c| c.start < playhead && playhead < c.end());
    let open = !project.is_locked(&clip.track);
    let menu = PopupMenu::new()
        .item(PopupItem::new("split", "Cắt tại vạch phát").enabled(open && cuts))
        .item(PopupItem::new("duplicate", "Nhân bản").enabled(open))
        .item(PopupItem::new("zoom", "Phóng tới vùng chọn"))
        .separator()
        .item(PopupItem::new("delete", "Xóa").enabled(open))
        .item(PopupItem::new("ripple", "Xóa và dồn clip").enabled(open));
    tx.popup_menu(
        menu,
        at.window(),
        |s: &mut Studio, picked, _| match picked {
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
