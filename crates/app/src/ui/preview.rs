use rune::{El, Icon, SurfaceFit, el, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit};

use super::{card, icons};
use crate::studio::Studio;
use crate::theme::STAGE;

const TRANSPORT: f32 = 44.0;

pub fn view(s: &Studio, width: f32, k: &Kit) -> El {
    card("preview", k)
        .label("Xem trước")
        .w(width)
        .h_full()
        .child(stage(s, k))
        .child(transport(s, k))
}

fn stage(s: &Studio, k: &Kit) -> El {
    let stage = el()
        .key("stage")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .fill(STAGE);
    match &s.error {
        Some(error) => stage.padding(16.0).child(
            text(format!("Xem trước đã dừng: {error}"))
                .wrap()
                .font(k.ty.ui)
                .color(k.c.white),
        ),
        None => stage.child(
            el().key("picture")
                .role("image")
                .label("Khung hình xem trước")
                .w_full()
                .h_full()
                .native_surface(&s.picture, SurfaceFit::Fit),
        ),
    }
}

fn transport(s: &Studio, k: &Kit) -> El {
    let button = |key: &'static str, glyph: &'static Icon, label: &'static str, shortcut| {
        IconButton::new(glyph)
            .variant(IconButtonVariant::Ghost)
            .side(28.0)
            .help(format!("{label} ({shortcut})"))
            .label(label)
            .on_press(move |s: &mut Studio| match key {
                "back" => s.step(-1),
                "forward" => s.step(1),
                _ => s.toggle(),
            })
            .build(k)
            .key(key)
    };
    let play = if s.engine.is_playing() {
        button("play", &icons::PAUSE, "Dừng", "Space")
    } else {
        button("play", &icons::PLAY, "Phát", "Space")
    };
    let stats = format!(
        "{} khung hình, rớt {}, {:.1} ms",
        s.stats.played,
        s.stats.dropped,
        s.stats.last_cost.as_secs_f64() * 1000.0,
    );
    row()
        .key("transport")
        .w_full()
        .h(TRANSPORT)
        .px(8.0)
        .gap(4.0)
        .center_y()
        .child(button("back", &icons::PREVIOUS, "Lùi một khung hình", ","))
        .child(play)
        .child(button("forward", &icons::NEXT, "Tới một khung hình", "."))
        .child(
            text(stats)
                .key("stats")
                .pl(4.0)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
}
