use rune::El;
use rune_kit::Kit;
use rune_kit::timeline::Timeline;

use super::{card, panel_head};
use crate::layout::{PANEL_HEAD, Panel, Zone};
use crate::studio::Studio;

pub fn view(s: &Studio, width: f32, zone: Zone, k: &Kit) -> El {
    let card = card("timeline-panel", k)
        .label("Timeline")
        .w(width)
        .h(zone.size)
        .child(panel_head(Panel::Timeline, "Timeline", zone.open, k));
    if !zone.open {
        return card;
    }
    // The widget replaces the alpha of these two, which turns our translucent lines solid black.
    let mut k = k.clone();
    k.c.border_muted = k.c.border_weak;
    k.c.border_strong = k.c.std_border;
    card.child(
        Timeline::new(|s: &mut Studio| &mut s.timeline)
            .label("Timeline của dự án")
            .header_width(140.0)
            .on_playhead(|s, frame, _| s.seek(frame))
            .on_transaction(|s, transaction, _| s.on_transaction(transaction))
            .build(&s.timeline, [width, zone.size - PANEL_HEAD], &k),
    )
}
