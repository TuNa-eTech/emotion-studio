//! The volume and the fades of the selected clip, over the toolbar.

use emotion_project::Clip;
use rune::{El, col, row, text};
use rune_kit::{Kit, Placement, Popover, Slider};

use crate::studio::Studio;

/// The loudest, as a factor.
const LOUDEST: f32 = 2.0;
/// The longest fade, in seconds.
const FADE: f32 = 5.0;
const WIDTH: f32 = 236.0;

/// The clip the panel is about, as it looks while a slider moves.
pub fn clip(s: &Studio) -> Option<&Clip> {
    let project = s.history.project();
    if s.chat.is_working() {
        return None;
    }
    let clip = s.selected_clip().filter(|c| !project.is_locked(&c.track))?;
    let draft = s.mixing_draft.as_ref().filter(|d| d.id == clip.id);
    Some(draft.unwrap_or(clip))
}

pub fn view(s: &Studio, k: &Kit, over: &mut Vec<El>) {
    let Some(clip) = clip(s).filter(|_| s.media.mixing && s.panels.timeline_open) else {
        return;
    };
    let project = s.history.project();
    let fps = project.fps as f32;
    let asset = clip.content.asset().and_then(|a| project.asset(a));
    let heard = asset.is_some_and(|a| a.media.has_sound());
    let volume = clip.content.volume().filter(|_| heard).map(|volume| {
        setting(
            Slider::new("volume", volume)
                .range(0.0..=LOUDEST)
                .keyboard_step(0.05)
                .on_change(|s: &mut Studio, to, done| {
                    // Its own volume is easy to find again.
                    let to = if (to - 1.0).abs() < 0.03 { 1.0 } else { to };
                    s.mix(done, |clip| clip.content.set_volume(to));
                }),
            "Âm lượng",
            format!("{:.0}%", volume * 100.0),
            k,
        )
    });
    let longest = FADE.min(clip.duration as f32 / fps);
    let fade = |key: &'static str, name: &'static str, side: usize| {
        let seconds = clip.fade[side] as f32 / fps;
        setting(
            Slider::new(key, seconds.min(longest))
                .range(0.0..=longest)
                .keyboard_step(0.1)
                .on_change(move |s: &mut Studio, to, done| {
                    let frames = (to * fps).round() as u32;
                    s.mix(done, |clip| clip.fade[side] = frames);
                }),
            name,
            format!("{seconds:.1} s").replace('.', ","),
            k,
        )
    };
    let body = col()
        .gap(12.0)
        .children(volume)
        .child(fade("fade-in", "Hiện dần", 0))
        .child(fade("fade-out", "Tắt dần", 1));
    Popover::new("mixer")
        .anchor_key("mix")
        .label("Âm lượng và fade")
        .width(WIDTH)
        .placement(Placement::Top)
        .open(true)
        .non_blocking_dismiss(true)
        .on_close(|s: &mut Studio| s.media.mixing = false)
        .child(body)
        .build_overlay(k, over);
}

fn setting(slider: Slider, name: &'static str, value: String, k: &Kit) -> El {
    let slider = slider
        .label(name)
        .hide_label()
        .value_text(value.clone())
        .fill()
        .on_cancel(Studio::cancel_mix);
    col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .child(text(name).grow(1.0).font(k.ty.small).color(k.c.text_muted))
                .child(text(value).font(k.ty.small).color(k.c.text_base)),
        )
        .child(slider.build(k))
}
