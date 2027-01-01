//! The volume, the fades and the numbers of a scene of the selected clip, over the toolbar.

use emotion_project::{Clip, Project, Prop};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Placement, Popover, Slider};

use crate::fonts::picker::Target;
use crate::studio::Studio;

/// The loudest, as a factor.
const LOUDEST: f32 = 2.0;
/// The longest fade, in seconds.
const FADE: f32 = 5.0;
const WIDTH: f32 = 236.0;
/// More sliders do not fit over the timeline of the smallest window.
const NUMBERS: usize = 5;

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

/// What the toolbar calls the panel.
pub fn title(s: &Studio) -> &'static str {
    match clip(s).and_then(|clip| clip.content.scene()) {
        Some(_) => "Scene settings and fades",
        None => "Volume and fades",
    }
}

/// The numbers a clip hands to its scene, where the code says how far they can go.
fn numbers(project: &Project, clip: &Clip) -> Vec<(String, f64, [f64; 2])> {
    let Some((scene, props)) = clip.content.scene() else {
        return Vec::new();
    };
    let source = project.scenes.get(scene).map_or("", |source| source);
    let ranges = crate::scenes::ranges(source).into_iter();
    let known = ranges.filter_map(|(name, range)| match props.get(&name) {
        Some(Prop::Number(value)) => Some((name, *value, range)),
        _ => None,
    });
    known.take(NUMBERS).collect()
}

/// The settings of a scene that are fonts, with the asset of each.
fn fonts(project: &Project, clip: &Clip) -> Vec<(String, String)> {
    let Some((scene, props)) = clip.content.scene() else {
        return Vec::new();
    };
    let source = project.scenes.get(scene).map_or("", |source| source);
    let asset = |name: &str| match props.get(name) {
        Some(Prop::Text(asset)) => asset.clone(),
        _ => String::new(),
    };
    let names = crate::scenes::font_props(source).into_iter().take(NUMBERS);
    names.map(|name| (asset(&name), name)).collect()
}

/// `title_font` as people read it.
fn readable(name: &str) -> String {
    let mut title = name.replace('_', " ");
    if let Some(first) = title.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    title
}

/// A value between two others that is easy to read.
fn rounded(value: f64, [least, most]: [f64; 2]) -> f64 {
    let step = if most - least >= 20.0 { 1.0 } else { 0.05 };
    let value = (value / step).round() * step;
    ((value * 100.0).round() / 100.0).clamp(least, most)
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
            "Volume",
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
            format!("{seconds:.1} s"),
            k,
        )
    };
    let numbers = numbers(project, clip)
        .into_iter()
        .map(|(name, value, range)| {
            let [least, most] = range.map(|n| n as f32);
            let title = readable(&name);
            let slider = Slider::new(format!("scene-{name}"), (value as f32).clamp(least, most))
                .range(least..=most)
                .keyboard_step(if most - least >= 20.0 { 1.0 } else { 0.05 })
                .on_change(move |s: &mut Studio, to, done| {
                    let to = rounded(f64::from(to), range);
                    s.mix(done, |clip| {
                        clip.content.set_prop(&name, Prop::Number(to));
                    });
                });
            setting(slider, title, format!("{}", rounded(value, range)), k)
        });
    let fonts = fonts(project, clip).into_iter().map(|(asset, prop)| {
        let name = project.asset(&asset).map_or("Inter", |asset| &asset.name);
        let (title, key) = (readable(&prop), format!("scene-{prop}"));
        let target = Target::Scene {
            clip: clip.id.clone(),
            prop,
        };
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                text(title.clone())
                    .grow(1.0)
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            )
            .child(
                Button::new(name.to_owned())
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut Studio, tx: &mut Tx| s.pick_font(target.clone(), tx))
                    .build(k)
                    .key(key)
                    .label(format!("{title}: {name}"))
                    .max_w(140.0),
            )
    });
    let body = col()
        .gap(12.0)
        .children(fonts)
        .children(numbers)
        .children(volume)
        .child(fade("fade-in", "Fade in", 0))
        .child(fade("fade-out", "Fade out", 1));
    Popover::new("mixer")
        .anchor_key("mix")
        .label(title(s))
        .width(WIDTH)
        .placement(Placement::Top)
        .open(true)
        .non_blocking_dismiss(true)
        .on_close(|s: &mut Studio| s.media.mixing = false)
        .child(body)
        .build_overlay(k, over);
}

fn setting(slider: Slider, name: impl Into<String>, value: String, k: &Kit) -> El {
    let name = name.into();
    let slider = slider
        .label(name.clone())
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
