//! How the selected text is set: its lines, weight, outline and shadow.

use emotion_project::{Align, Outline, Shadow, TextStyle};
use rune::{El, col, el, row, text};
use rune_kit::{Kit, Placement, Popover, SegmentedControl, Slider, Switch};

use super::stage::{COLORS, swatch};
use crate::studio::Studio;

const WIDTH: f32 = 310.0;
/// Low enough for all of it to show in the smallest window.
const ROW: f32 = 22.0;
const ALIGN: [(Align, &str); 3] = [
    (Align::Left, "Left"),
    (Align::Center, "Center"),
    (Align::Right, "Right"),
];
/// What a new outline and shadow are like.
const OUTLINE: f32 = 0.05;
const SHADOW: Shadow = Shadow {
    color: String::new(),
    x: 0.0,
    y: 0.05,
    blur: 0.2,
    opacity: 0.6,
};

pub fn view(s: &Studio, k: &Kit, over: &mut Vec<El>) {
    let Some(panel) = s
        .canvas
        .typography
        .as_ref()
        .filter(|_| !s.chat.is_working())
    else {
        return;
    };
    let content = s.selected_content();
    let Some(style) = content.and_then(|(_, content)| content.style()) else {
        return;
    };
    let style = panel.draft.as_ref().unwrap_or(style);
    let align = ALIGN.iter().position(|(align, _)| *align == style.align);
    let align = SegmentedControl::new(&ALIGN.map(|(_, name)| name), align)
        .label("Alignment")
        .key("text-align")
        .width(None)
        .on_pick(|s: &mut Studio, i, _| s.restyle(true, |style| style.align = ALIGN[i].0))
        .build(k)
        .w(200.0);
    let wraps = Switch::new(style.width.is_some())
        .label("Wrap lines")
        .hide_label()
        .on_toggle(Studio::toggle_wrapping)
        .build(k)
        .key("text-wrap");
    let weight = panel.weights.map(|[least, most]| {
        let now = f32::from(style.weight.unwrap_or(panel.usual));
        let slider = Slider::new("text-weight", now.clamp(f32::from(least), f32::from(most)))
            .range(f32::from(least)..=f32::from(most))
            .keyboard_step(50.0)
            .on_change(|s: &mut Studio, to, done| {
                let to = (to / 10.0).round() as u16 * 10;
                s.restyle(done, |style| style.weight = Some(to));
            });
        number(slider, "Weight", format!("{now:.0}"), k)
    });
    let spacing = Slider::new("text-spacing", style.spacing.clamp(-0.1, 0.5))
        .range(-0.1..=0.5)
        .keyboard_step(0.01)
        .on_change(|s: &mut Studio, to, done| {
            // The usual is easy to find again.
            let to = if to.abs() < 0.008 {
                0.0
            } else {
                hundredths(to)
            };
            s.restyle(done, |style| style.spacing = to);
        });
    let line = Slider::new("text-line", style.line.clamp(0.7, 2.5))
        .range(0.7..=2.5)
        .keyboard_step(0.05)
        .on_change(|s: &mut Studio, to, done| {
            s.restyle(done, |style| style.line = hundredths(to));
        });
    let body = col()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(align)
                .child(el().grow(1.0))
                .child(text("Wrap").font(k.ty.small).color(k.c.text_muted))
                .child(wraps),
        )
        .child(number(spacing, "Letter spacing", percent(style.spacing), k))
        .child(number(
            line,
            "Line spacing",
            format!("{:.2}", style.line),
            k,
        ))
        .children(weight)
        .child(el().w_full().h(1.0).fill(k.c.border_muted))
        .children(outline(style, k))
        .child(el().w_full().h(1.0).fill(k.c.border_muted))
        .children(shadow(style, k));
    // Away from the text, to see what changes.
    let placement = match s.canvas.bar_above.get() {
        true => Placement::Top,
        false => Placement::Bottom,
    };
    Popover::new("typography-panel")
        .anchor_key("element-bar")
        .label("Typography")
        .width(WIDTH)
        .placement(placement)
        .open(true)
        .non_blocking_dismiss(true)
        .on_close(|s: &mut Studio| s.canvas.typography = None)
        .child(body)
        .build_overlay(k, over);
}

fn outline(style: &TextStyle, k: &Kit) -> Vec<El> {
    let now = style.outline.as_ref();
    let colors = colors(
        "outline",
        now.map(|o| o.color.as_str()),
        k,
        |style, color| {
            style.outline = color.map(|color| Outline {
                color: color.into(),
                width: style.outline.as_ref().map_or(OUTLINE, |o| o.width),
            });
        },
    );
    let width = now.map(|outline| {
        let slider = Slider::new("outline-width", outline.width.clamp(0.0, 0.2))
            .range(0.0..=0.2)
            .keyboard_step(0.01)
            .on_change(|s: &mut Studio, to, done| {
                s.restyle(done, |style| {
                    if let Some(outline) = &mut style.outline {
                        outline.width = hundredths(to);
                    }
                });
            });
        number(slider, "Width", percent(outline.width), k)
    });
    [named("Outline", colors, k)]
        .into_iter()
        .chain(width)
        .collect()
}

fn shadow(style: &TextStyle, k: &Kit) -> Vec<El> {
    let now = style.shadow.as_ref();
    let colors = colors(
        "shadow",
        now.map(|s| s.color.as_str()),
        k,
        |style, color| {
            style.shadow = color.map(|color| Shadow {
                color: color.into(),
                ..style.shadow.clone().unwrap_or(SHADOW)
            });
        },
    );
    let slider = |key: &'static str, name, value: f32, most: f32, set: fn(&mut Shadow, f32)| {
        let slider = Slider::new(key, value.clamp(0.0, most))
            .range(0.0..=most)
            .keyboard_step(most / 20.0)
            .on_change(move |s: &mut Studio, to, done| {
                s.restyle(done, |style| {
                    if let Some(shadow) = &mut style.shadow {
                        set(shadow, hundredths(to));
                    }
                });
            });
        number(slider, name, percent(value), k)
    };
    let more = now.map(|shadow| {
        [
            slider(
                "shadow-distance",
                "Distance",
                shadow.x.hypot(shadow.y),
                0.5,
                |s, to| {
                    // It keeps its direction, which is down for a new one.
                    let far = s.x.hypot(s.y);
                    let [x, y] = if far > 0.0 {
                        [s.x / far, s.y / far]
                    } else {
                        [0.0, 1.0]
                    };
                    (s.x, s.y) = (x * to, y * to);
                },
            ),
            slider("shadow-blur", "Softness", shadow.blur, 1.0, |s, to| {
                s.blur = to
            }),
            slider(
                "shadow-opacity",
                "Strength",
                shadow.opacity,
                1.0,
                |s, to| s.opacity = to,
            ),
        ]
    });
    let more = more.into_iter().flatten();
    [named("Shadow", colors, k)]
        .into_iter()
        .chain(more)
        .collect()
}

/// None, or one of a few colors.
fn colors(
    of: &'static str,
    now: Option<&str>,
    k: &Kit,
    set: fn(&mut TextStyle, Option<&str>),
) -> El {
    let ring = |on: bool| if on { k.c.icon_accent } else { k.c.border_base };
    let round = el().size(18.0, 18.0).radius(9.0).focusable(true);
    let none = k
        .focus_ring(round, 2.0, 1.0)
        .border(1.5, ring(now.is_none()))
        .center()
        .child(
            text("–")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .key(format!("{of}-none"))
        .role("button")
        .help("None")
        .label(format!("No {of}"))
        .on_press(move |s: &mut Studio| s.restyle(true, |style| set(style, None)));
    let some = COLORS.map(|(color, name)| {
        swatch(color, 18.0, k)
            .border(1.5, ring(now == Some(color)))
            .key(format!("{of}-{color}"))
            .help(name)
            .label(format!("{name} {of}"))
            .on_press(move |s: &mut Studio| s.restyle(true, |style| set(style, Some(color))))
    });
    row().gap(5.0).center_y().child(none).children(some)
}

fn named(name: &'static str, control: El, k: &Kit) -> El {
    row()
        .w_full()
        .h(ROW)
        .gap(8.0)
        .center_y()
        .child(
            text(name)
                .grow(1.0)
                .min_w(0.0)
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
        .child(control)
}

fn number(slider: Slider, name: &'static str, value: String, k: &Kit) -> El {
    let slider = slider
        .label(name)
        .hide_label()
        .value_text(value.clone())
        .fill()
        .on_cancel(Studio::cancel_restyle);
    row()
        .w_full()
        .h(ROW)
        .gap(8.0)
        .center_y()
        .child(text(name).w(90.0).font(k.ty.small).color(k.c.text_muted))
        .child(col().grow(1.0).min_w(0.0).child(slider.build(k)))
        .child(
            text(value)
                .w(36.0)
                .align(rune::Align::End)
                .font(k.ty.small)
                .color(k.c.text_base),
        )
}

/// Of the size of the font.
fn percent(value: f32) -> String {
    format!("{:.0}%", value * 100.0)
}

fn hundredths(value: f32) -> f32 {
    (value * 100.0).round() / 100.0
}
