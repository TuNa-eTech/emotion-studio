//! The timeline's title row: tools, switches, time and zoom.

use rune::{El, Icon, el, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit, Slider, glyphs};

use super::{fold_button, icons};
use crate::layout::{PANEL_HEAD, Panel, STRIP};
use crate::studio::Studio;
use crate::timeline::{Tool, ZOOM, timecode};

/// Below this width the less needed parts go.
const WIDE: f32 = 760.0;

pub fn view(s: &Studio, width: f32, k: &Kit) -> El {
    let wide = width >= WIDE;
    let t = &s.timeline;
    let none = s.history.project().clips.is_empty();
    let idle = t.selected.is_empty();
    let ripple = t.switches.ripple;
    // An agent at work has the timeline to itself.
    let locked = s.chat.is_working();
    let why = |help: String| match locked {
        true => "The agent is editing the project".into(),
        false => help,
    };
    let trash = if ripple {
        "Delete selected clips and close the gap"
    } else {
        "Delete selected clips"
    };
    row()
        .key("toolbar")
        .w_full()
        .h(PANEL_HEAD)
        .pl(16.0)
        .pr((STRIP - 28.0) / 2.0)
        .gap(2.0)
        .center_y()
        .children(wide.then(|| {
            text("Timeline")
                .pr(12.0)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
        }))
        .child(toggle(
            "tool-select",
            &icons::SELECT,
            "Select tool (V)",
            t.tool == Tool::Select,
            |s| s.timeline.tool = Tool::Select,
            k,
        ))
        .child(toggle(
            "tool-cut",
            &icons::BLADE,
            "Split tool (B)",
            t.tool == Tool::Cut,
            |s| s.timeline.tool = Tool::Cut,
            k,
        ))
        .child(divider(k))
        .child(button(
            "split",
            &icons::SPLIT,
            why("Split at playhead (S)".into()),
            none || locked,
            Studio::split_at_playhead,
            k,
        ))
        .child(button(
            "delete",
            &icons::TRASH,
            why(format!("{trash} (⌫)")),
            idle || locked,
            |s| s.delete_selected(s.timeline.switches.ripple),
            k,
        ))
        .child(
            button(
                "mix",
                &icons::SOUND,
                why("Volume and fades".into()),
                super::mix::clip(s).is_none(),
                |s| s.media.mixing ^= true,
                k,
            )
            .expanded(s.media.mixing),
        )
        .child(divider(k))
        .child(toggle(
            "snapping",
            &icons::MAGNET,
            "Snapping (N)",
            t.switches.snapping,
            |s| s.switch(|s| s.snapping ^= true),
            k,
        ))
        .child(toggle(
            "ripple",
            &icons::RIPPLE,
            "Ripple when trimming and deleting",
            ripple,
            |s| s.switch(|s| s.ripple ^= true),
            k,
        ))
        .child(el().grow(1.0))
        .child(clock(s, k))
        .child(el().grow(1.0))
        .child(button(
            "zoom-out",
            &glyphs::MINUS,
            "Zoom out",
            false,
            |s| s.timeline.zoom_by(1.0 / 1.5),
            k,
        ))
        .children(wide.then(|| zoom(s, k)))
        .child(button(
            "zoom-in",
            &glyphs::PLUS,
            "Zoom in",
            false,
            |s| s.timeline.zoom_by(1.5),
            k,
        ))
        .child(button(
            "zoom-fit",
            &glyphs::FIT,
            "Zoom to fit",
            false,
            |s| s.timeline.zoom_to_fit(),
            k,
        ))
        .child(fold_button(
            Panel::Timeline,
            "Timeline",
            &glyphs::CHEVRON_DOWN,
            true,
            k,
        ))
}

/// The playhead's time, live, and the length of the video.
fn clock(s: &Studio, k: &Kit) -> El {
    let project = s.history.project();
    let font = k.ty.small;
    row()
        .key("clock")
        .gap(6.0)
        .center_y()
        .child(
            text(timecode(s.timeline.playhead(), project.fps))
                .w(58.0)
                .font(font)
                .color(k.c.text_base)
                .live_text(&s.timeline.clock),
        )
        .child(
            text(timecode(project.duration, project.fps))
                .w(58.0)
                .font(font)
                .color(k.c.text_muted),
        )
}

/// Even steps of the slider are even factors.
fn zoom(s: &Studio, k: &Kit) -> El {
    let range = (ZOOM.end / ZOOM.start).ln();
    let zoom = s.timeline.camera().zoom.max(ZOOM.start);
    let value = ((zoom / ZOOM.start).ln() / range) as f32;
    Slider::new("zoom", value)
        .label("Zoom")
        .hide_label()
        .width(100.0)
        .on_change(move |s: &mut Studio, value, _| {
            let zoom = ZOOM.start * (f64::from(value) * range).exp();
            s.timeline.zoom_by(zoom / s.timeline.camera().zoom);
        })
        .build(k)
}

fn divider(k: &Kit) -> El {
    el().w(13.0)
        .h(16.0)
        .px(6.0)
        .child(el().w(1.0).h_full().fill(k.c.border_base))
}

fn button(
    key: &'static str,
    glyph: &'static Icon,
    help: impl Into<String>,
    disabled: bool,
    press: impl Fn(&mut Studio) + 'static,
    k: &Kit,
) -> El {
    IconButton::new(glyph)
        .variant(IconButtonVariant::Ghost)
        .side(28.0)
        .help(help)
        .disabled(disabled)
        .on_press(press)
        .build(k)
        .key(key)
}

/// A button that stays lit while `on`.
fn toggle(
    key: &'static str,
    glyph: &'static Icon,
    help: &'static str,
    on: bool,
    press: impl Fn(&mut Studio) + 'static,
    k: &Kit,
) -> El {
    let button = button(key, glyph, help, false, press, k).checked(on);
    if on { button.fill(k.c.pressed) } else { button }
}
