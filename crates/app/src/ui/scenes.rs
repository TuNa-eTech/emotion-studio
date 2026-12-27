//! What there is to know about the code of scenes, at the top of the preview.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use super::icons;
use crate::studio::Studio;

pub fn status(s: &Studio, width: f32, k: &Kit) -> Option<El> {
    let scenes = &s.scenes;
    let mistake = scenes.error.as_deref().filter(|_| !scenes.working);
    if s.on_cover() || !(scenes.working || mistake.is_some()) {
        return None;
    }
    let words = match mistake {
        None => "Compiling scenes…",
        Some(_) => "The scene code has an error. The preview shows the last version that worked.",
    };
    let title = text(words)
        .grow(1.)
        .min_w(0.)
        .wrap()
        .font(k.ty.small)
        .color(k.c.text_base);
    let card = col()
        .key("scene-status")
        .absolute(6., 6.)
        .radius(9.)
        .px(10.)
        .py(6.)
        .gap(4.)
        .fill(k.c.bg_base)
        .border(1., k.c.border_base)
        .on_background_press(|_: &mut Studio| {});
    let Some(mistake) = mistake else {
        return Some(card.child(title));
    };
    let fix = Button::new("Ask agent to fix")
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Small)
        .icon(&icons::SPARKLE)
        .disabled(s.chat.is_working())
        .on_press(|s: &mut Studio| s.ask_to_fix_scenes())
        .build(k)
        .key("fix-scenes");
    // Where it is and what it is. The agent gets the rest.
    let short: Vec<_> = mistake.lines().filter(|l| !l.trim().is_empty()).collect();
    let short = short[..short.len().min(2)].join("\n");
    Some(
        card.w((width - 12.).min(460.))
            .child(row().w_full().gap(8.).center_y().child(title).child(fix))
            .child(
                text(short)
                    .key("scene-error")
                    .selectable(true)
                    .wrap()
                    .font(k.ty.small)
                    .color(k.c.danger.fg),
            ),
    )
}
