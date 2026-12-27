//! Modal source monitor. Its shortcuts and playback belong only to this viewer.
use super::{icons, media_tools::action};
use crate::canvas::minutes;
use crate::importer::Then;
use crate::studio::Studio;
use crate::theme::STAGE;
use rune::{Cursor, Drag, El, SurfaceFit, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, Kit};

pub fn view(s: &Studio, (w, h): (f32, f32), k: &Kit, over: &mut Vec<El>) {
    let Some(v) = &s.media.viewer else { return };
    let width = (w - 96.).min(900.);
    let height = (h - 96.).min(680.);
    let screen = el()
        .key("viewer-picture")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .fill(STAGE)
        .center();
    let screen = if let Some(error) = v.engine.error() {
        screen.child(text(error).wrap().color(k.c.white).font(k.ty.ui))
    } else if v.audio {
        screen.child(icon(&icons::MUSIC, 54.).color(k.c.white))
    } else {
        screen.child(
            el().w_full()
                .h_full()
                .native_surface(&v.surface, SurfaceFit::Fit),
        )
    };
    let screen = screen.children(
        v.needs_engine
            .then(|| super::scenes::get_engine(s, width, k)),
    );
    let head = row()
        .w_full()
        .h(40.)
        .px(10.)
        .center_y()
        .child(
            text(v.title.clone())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .grow(1.)
                .min_w(0.)
                .truncate_middle(),
        )
        .child(action(
            "close-viewer",
            "Close viewer",
            &icons::CLOSE,
            k,
            |s, _| s.media.viewer = None,
        ));
    let frame = v.engine.frame();
    let duration = v.duration;
    let seek_width = width - 32.;
    let seek = el()
        .key("viewer-seek")
        .role("slider")
        .label("Seek source")
        .size(seek_width, 14.)
        .cursor(Cursor::Pointer)
        .on_drag(move |s: &mut Studio, d: &mut Drag, _: &mut Tx| {
            if let Some(v) = &s.media.viewer {
                v.engine
                    .seek(((d.x / seek_width).clamp(0., 1.) * (duration - 1) as f32) as u32);
            }
        })
        .child(
            el().absolute(0., 5.)
                .size(seek_width, 4.)
                .radius(2.)
                .fill(k.c.border_base),
        )
        .child(
            el().absolute(0., 5.)
                .size(seek_width * frame as f32 / duration as f32, 4.)
                .radius(2.)
                .fill(k.c.icon_accent),
        );
    let playing = v.engine.is_playing();
    let foot = row()
        .w_full()
        .h(42.)
        .px(12.)
        .gap(5.)
        .center_y()
        .child(action(
            "prev-media",
            "Previous",
            &icons::PREVIOUS,
            k,
            |s, _| s.next_viewer(-1),
        ))
        .children((!v.still).then(|| {
            action(
                "viewer-play",
                "Play or pause",
                if playing { &icons::PAUSE } else { &icons::PLAY },
                k,
                |s, _| s.viewer_toggle(),
            )
        }))
        .child(action("next-media", "Next", &icons::NEXT, k, |s, _| {
            s.next_viewer(1)
        }))
        .child(
            text(if v.still {
                String::new()
            } else {
                format!("{} / {}", minutes(frame, v.fps), minutes(duration, v.fps))
            })
            .font(k.ty.small)
            .color(k.c.text_muted)
            .grow(1.),
        )
        .children(
            [
                ("Add to chat", Then::Mention),
                (
                    "Add to timeline",
                    Then::Add {
                        track: None,
                        at: s.timeline.playhead(),
                    },
                ),
            ]
            .map(|(name, then)| {
                let id = v.id.clone();
                Button::new(name)
                    .variant(if then == Then::Mention {
                        ButtonVariant::Outline
                    } else {
                        ButtonVariant::Contrast
                    })
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut Studio| {
                        s.media.viewer = None;
                        s.use_media(vec![id.clone()], then.clone());
                    })
                    .build(k)
                    .key(name)
            }),
        );
    let body = col()
        .w_full()
        .h_full()
        .items_center()
        .child(head)
        .child(screen)
        .children((!v.still).then_some(seek))
        .child(foot);
    Dialog::new("media-viewer", "Media preview")
        .open(true)
        .header(false)
        .width(width)
        .height(height)
        .on_key(Studio::media_key)
        .on_close(|s: &mut Studio| s.media.viewer = None)
        .child(body)
        .build(k, over);
}
