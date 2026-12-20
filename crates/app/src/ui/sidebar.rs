use rune::{El, col, row, text};
use rune_kit::Kit;

use super::{fold_button, icons};
use crate::layout::{PANEL_HEAD, Panel, Zone};
use crate::studio::Studio;

/// Sits on the page itself, without a card.
pub fn view(s: &Studio, zone: Zone, k: &Kit) -> El {
    let side = col()
        .key("sidebar")
        .role("navigation")
        .label("Dự án")
        .w(zone.size)
        .h_full();
    let head = row().w_full().h(PANEL_HEAD).center_y();
    let button = fold_button(Panel::Sidebar, "dự án", &icons::SIDEBAR, zone.open, k);
    if !zone.open {
        return side.child(head.justify_center().child(button));
    }
    side.child(
        head.pl(12.0)
            .child(
                text("Dự án")
                    .grow(1.0)
                    .font(k.ty.ui_medium)
                    .color(k.c.text_muted),
            )
            .child(button),
    )
    .child(
        row()
            .key("project")
            .w_full()
            .h(36.0)
            .px(12.0)
            .radius(10.0)
            .center_y()
            .fill(k.c.pressed)
            .child(
                text(s.project.title.clone())
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate()
                    .font(k.ty.ui)
                    .color(k.c.text_base),
            ),
    )
}
