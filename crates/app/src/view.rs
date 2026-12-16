use rune::{Cx, El, SurfaceFit, col, el, row, text};
use rune_kit::Kit;
use rune_kit::timeline::Timeline;

use crate::studio::Studio;

const HEADER: f32 = 40.0;
const TRANSPORT: f32 = 44.0;
const TIMELINE: f32 = 260.0;

pub fn view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    let k = Kit::neutral(true);
    let (width, height) = cx.window_size();
    let timeline_height = TIMELINE.min(height * 0.45);
    col()
        .w_full()
        .h_full()
        .fill(k.c.bg_base)
        .child(header(s, &k))
        .child(preview(s, &k))
        .child(transport(s, &k))
        .child(
            Timeline::new(|s: &mut Studio| &mut s.timeline)
                .label("Project timeline")
                .header_width(180.0)
                .on_playhead(|s, frame, _| s.seek(frame))
                .on_transaction(|s, transaction, _| s.on_transaction(transaction))
                .build(&s.timeline, [width, timeline_height], &k),
        )
}

fn header(s: &Studio, k: &Kit) -> El {
    row()
        .h(HEADER)
        .px(16.0)
        .gap(8.0)
        .center()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
        .child(
            text("Emotion Studio")
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
        .child(
            text(s.project.title.clone())
                .font(k.ty.small)
                .color(k.c.text_base),
        )
}

fn preview(s: &Studio, k: &Kit) -> El {
    let stage = el()
        .key("stage")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(12.0)
        .center()
        .fill(k.c.layer_01);
    match &s.error {
        Some(error) => stage.child(text(format!("Preview stopped: {error}")).color(k.c.text_base)),
        None => stage.child(
            el().key("picture")
                .role("image")
                .label("Preview")
                .w_full()
                .h_full()
                .native_surface(&s.picture, SurfaceFit::Fit),
        ),
    }
}

fn transport(s: &Studio, k: &Kit) -> El {
    let playing = s.engine.is_playing();
    let button = |key: &'static str, title: &'static str, label: &'static str| {
        el().key(key)
            .role("button")
            .label(label)
            .px(10.0)
            .py(5.0)
            .radius(6.0)
            .fill(k.c.layer_01)
            .child(text(title).font(k.ty.small).color(k.c.text_base))
    };
    let stats = format!(
        "{} played, {} dropped, last frame {:.1} ms",
        s.stats.played,
        s.stats.dropped,
        s.stats.last_cost.as_secs_f64() * 1000.0,
    );
    row()
        .h(TRANSPORT)
        .px(16.0)
        .gap(8.0)
        .items_center()
        .child(button("back", "-1", "Previous frame").on_press(|s: &mut Studio| s.step(-1)))
        .child(
            button(
                "play",
                if playing { "Pause" } else { "Play" },
                "Play or pause",
            )
            .on_press(Studio::toggle),
        )
        .child(button("forward", "+1", "Next frame").on_press(|s: &mut Studio| s.step(1)))
        .child(
            text(stats)
                .key("stats")
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
}
