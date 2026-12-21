//! Clip rendering, mix envelopes and inserting project media after a clip.
use super::PAD;
use crate::media::loudest;
use crate::studio::Studio;
use crate::timeline::{Camera, Tool, handle, timecode};
use crate::ui::icons;
use emotion_project::{Clip, Track};
use rune::{Color, Cursor, Drag, El, Phase, PopupItem, PopupMenu, Shape, TextStyle, Tx, el, text};
use rune_kit::Kit;

/// Height of a clip's name band.
const BAND: f32 = 16.0;

/// Width of a bar of a waveform with the space after it.
const WAVE: f32 = 3.0;
pub(super) fn draw_clip(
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
    let missing = clip
        .content
        .asset()
        .is_some_and(|id| s.media.is_missing(id));
    let picture_height = camera.row - 2. * PAD - BAND;
    let picture_width = (picture_height * across / down).max(24.);
    let first = (-left / picture_width).floor().max(0.0) as usize;
    let last = ((lane - left).min(width) / picture_width).ceil().max(0.0) as usize;
    let tiles = (width / picture_width).ceil() as usize;
    let video = matches!(clip.content, emotion_project::Content::Video { .. })
        && width > picture_width
        && camera.row > 36.
        && !track.hidden
        && s.timeline.drag.is_none()
        && !missing;
    let cover = s.pictures.get(key).filter(|_| !missing);
    let mut strip = vec![];
    if clip.content.is_drawn()
        && !matches!(
            clip.content,
            emotion_project::Content::Text { .. } | emotion_project::Content::FrameCounter { .. }
        )
    {
        let mut cache = s.pictures.strip.borrow_mut();
        for i in first.saturating_sub(usize::from(video))..(last + usize::from(video)).min(tiles) {
            let visible = (first..last).contains(&i);
            let tile = if video {
                let frame = crate::pictures::sample(
                    from,
                    clip.duration,
                    i,
                    f64::from(picture_width) / camera.zoom,
                );
                cache.tile(key, frame, visible)
            } else {
                None
            };
            if visible && let Some(picture) = tile.as_ref().or(cover) {
                strip.push(
                    el().key(format!("{key}-{i}"))
                        .absolute(i as f32 * picture_width, BAND)
                        .size(picture_width, picture_height)
                        .pixels(picture),
                );
            }
        }
    }
    let mut drawn = el()
        .key(key)
        .label(clip.label.clone())
        .help(format!(
            "{} · {} – {} · {}f",
            clip.label,
            timecode(clip.start, s.history.project().fps),
            timecode(clip.end(), s.history.project().fps),
            clip.duration
        ))
        .absolute(left, top)
        .size(width, camera.row - 2. * PAD)
        .radius(8.0_f32.min(width / 2.0))
        .clip_rounded(8.0_f32.min(width / 2.0))
        .fill(match &clip.content {
            emotion_project::Content::Text { .. } => Color::srgb(0x57402f),
            emotion_project::Content::Video { .. } | emotion_project::Content::Image { .. } => {
                Color::srgb(0x24435a)
            }
            emotion_project::Content::Audio { .. } => {
                if track.name.to_lowercase().contains("music") {
                    Color::srgb(0x49315c)
                } else {
                    Color::srgb(0x204b41)
                }
            }
            _ => Color::srgb(0x37344e),
        })
        .children(strip)
        .children(sound(s, clip, track, [left, width], from, camera));
    if width > 28.0 {
        // The name stays in view while the clip is scrolled past the left edge. The clip cuts it
        // off: `truncate` would lay the text out again at every zoom step.
        let inset = (-left).max(0.0) + 8.0;
        let gain = clip.content.volume().filter(|_| {
            width > 122.
                && clip
                    .content
                    .asset()
                    .and_then(|id| s.history.project().asset(id))
                    .is_some_and(|a| a.media.has_sound())
        });
        drawn = drawn.child(
            text(if missing {
                format!("Missing · {}", clip.label)
            } else if let Some(volume) = gain {
                format!("{}   {:.0}%", clip.label, volume * 100.)
            } else {
                clip.label.clone()
            })
            .key(format!("{key}-name"))
            .absolute(
                inset,
                if matches!(
                    clip.content,
                    emotion_project::Content::Text { .. }
                        | emotion_project::Content::FrameCounter { .. }
                ) {
                    (camera.row - 2. * PAD - BAND) / 2.
                } else {
                    1.
                },
            )
            .font(TextStyle::new(10.0, 600.0))
            .color(Color::WHITE),
        );
    }
    if track.hidden && clip.content.is_drawn() || track.muted && !clip.content.is_drawn() {
        // A cover, as clips that let each other through are hard to read.
        let cover = el().absolute(0.0, 0.0).size(width, camera.row - 2. * PAD);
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
            let edge = el()
                .absolute(x, 0.0)
                .size(grip, camera.row - 2. * PAD)
                .cursor(Cursor::ResizeEw);
            if s.timeline.selected.contains(key) {
                edge.fill(k.c.icon_accent.alpha(0.55))
            } else {
                edge
            }
        };
        drawn = drawn.child(edge(0.0)).child(edge(width - grip));
    }
    if width > 62.
        && camera.row >= 46.
        && s.timeline.tool == Tool::Select
        && s.timeline.selected.len() == 1
        && s.timeline.selected.contains(key)
        && !track.locked
        && s.timeline.drag.is_none()
    {
        let draft = s
            .mixing_draft
            .as_ref()
            .filter(|d| d.id == clip.id)
            .unwrap_or(clip);
        for side in 0..2 {
            let frames = draft.fade[side];
            let delta = (f64::from(frames) * camera.zoom) as f32;
            let x = if side == 0 { delta } else { width - delta };
            let y = BAND
                + if side == 1
                    && (width - (draft.fade[0] as f64 * camera.zoom) as f32 - delta).abs() < 13.
                {
                    11.
                } else {
                    0.
                };
            let label = if side == 0 { "Fade in" } else { "Fade out" };
            let id = clip.id.clone();
            drawn = drawn.child(
                el().key(format!("fade-{side}-{id}"))
                    .role("slider")
                    .label(label)
                    .help(format!("{label} · {frames} frames"))
                    .absolute(x.clamp(12., width - 12.) - 6., y)
                    .size(12., 12.)
                    .radius(6.)
                    .fill(Color::WHITE)
                    .border(2., Color::srgb(0x24435a))
                    .cursor(Cursor::ResizeEw)
                    .on_drag(move |s: &mut Studio, d: &mut Drag, tx: &mut Tx| {
                        tx.instant();
                        if d.phase == Phase::Down {
                            s.pause();
                            d.data = frames as f32;
                            return;
                        }
                        if d.cancelled()
                            || s.chat.is_working()
                            || !s.timeline.selected.contains(&id)
                        {
                            s.mixing_draft = None;
                            return;
                        }
                        let dx = if side == 0 { d.dx } else { -d.dx };
                        let n =
                            (d.data + (f64::from(dx) / camera.zoom).round() as f32).max(0.) as u32;
                        // Only the envelope moves during drag. Reopening the audio engine for
                        // every pointer sample is costly and the transport is already paused.
                        if d.phase == Phase::Up {
                            s.mixing_draft = None;
                            s.mix(true, |c| c.fade[side] = n.min(c.duration));
                        } else if let Some(mut draft) = s.selected_clip().cloned() {
                            draft.fade[side] = n.min(draft.duration);
                            s.mixing_draft = Some(draft);
                        }
                    }),
            );
        }
    }
    if s.timeline.selected.len() == 1
        && s.timeline.selected.contains(key)
        && !track.locked
        && s.timeline.tool == Tool::Select
        && width > 58.
        && s.timeline.drag.is_none()
    {
        let id = clip.id.clone();
        drawn = drawn.child(
            el().key(format!("after-{id}"))
                .role("button")
                .label("Add media after clip")
                .help("Add media after clip")
                .absolute(width - 28., 2.)
                .size(18., 16.)
                .center()
                .radius(4.)
                .fill(Color::BLACK.alpha(0.64))
                .child(rune::icon(&icons::PLUS, 13.).color(Color::WHITE))
                .on_press(move |s: &mut Studio, tx: &mut Tx| after_menu(s, &id, tx)),
        );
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
            false => (camera.row - 2. * PAD) - BAND - 4.0,
        };
        let floor = (camera.row - 2. * PAD) - 2.0;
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
            let at = clip
                .start
                .saturating_add((f64::from(x) / camera.zoom) as u32);
            let loud = loudest(peaks, second(x), second(x + WAVE)) * volume * clip.opacity_at(at);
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
            let corner = [[edge, BAND], [inner, BAND], [edge, (camera.row - 2. * PAD)]];
            shape = shape.fill(corner, Color::BLACK.alpha(0.5)).stroke(
                vec![corner[1], corner[2]],
                1.2,
                Color::WHITE.alpha(0.65),
            );
            empty = false;
        }
    }
    let drawn = el()
        .key(format!("{}-sound", clip.id))
        .absolute(0.0, 0.0)
        .size(width, camera.row - 2. * PAD)
        .shape(shape);
    (!empty).then_some(drawn)
}

pub(super) fn after_menu(s: &mut Studio, id: &str, tx: &mut Tx) {
    let p = s.history.project();
    let Some(clip) = p.clip(id) else { return };
    let at = clip.end();
    let track = clip.track.clone();
    let anchor = id.to_string();
    let menu = PopupMenu::new()
        .item(PopupItem::new("import", "Import files…"))
        .separator()
        .items(p.assets.iter().map(|a| {
            PopupItem::new(format!("media-{}", a.id), a.name.clone())
                .enabled(!s.media.is_missing(&a.id))
        }));
    tx.popup_menu(menu, anchor.clone(), move |s: &mut Studio, key, tx| {
        let Some(key) = key else { return };
        if key == "import" {
            return s.choose_media(
                crate::importer::Then::Add {
                    track: Some(track.clone()),
                    at,
                },
                tx,
            );
        }
        let Some(asset) = key.strip_prefix("media-") else {
            return;
        };
        let p = s.history.project();
        let Some(a) = p.asset(asset) else { return };
        let length = crate::media_actions::length(a, p);
        let gap = crate::timeline::next_gap(p, &track, at, length);
        if gap == at {
            return s.add_media(asset, Some(&track), at);
        }
        let id = asset.to_owned();
        let menu = PopupMenu::new()
            .item(PopupItem::new("other", "Occupied · use a free track here"))
            .item(PopupItem::new(
                "later",
                format!("Next gap at {}", timecode(gap, p.fps)),
            ))
            .item(PopupItem::new("cancel", "Cancel"));
        let track = track.clone();
        tx.popup_menu(
            menu,
            anchor.clone(),
            move |s: &mut Studio, key, _| match key {
                Some("other") => s.add_media(&id, None, at),
                Some("later") => s.add_media(&id, Some(&track), gap),
                _ => {}
            },
        );
    });
}
