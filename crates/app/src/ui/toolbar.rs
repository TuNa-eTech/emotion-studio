//! The timeline's title row: tools, switches, time and zoom.

use rune::{El, Icon, PopupItem, PopupMenu, Tx, el, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit, Slider};

use super::{fold_button, icons};
use crate::layout::{Panel, STRIP};
use crate::studio::Studio;
use crate::timeline::{Tool, ZOOM, timecode};

/// Below this width the less needed parts go.
const WIDE: f32 = 960.;

pub fn view(s: &Studio, width: f32, height: f32, k: &Kit) -> El {
    let wide = width >= WIDE && (s.timeline.selected.len() < 2 || width >= 1030.);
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
        .h(height)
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
        .child(toggle(
            "tool-ink",
            &icons::PENCIL,
            "Draw on tracks (P)",
            t.tool == Tool::Ink,
            |s| s.timeline.tool = Tool::Ink,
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
        .child(button(
            "timeline-undo",
            &icons::UNDO,
            "Undo",
            locked || s.history.next_undo().is_none(),
            Studio::undo,
            k,
        ))
        .children((width >= 820.).then(|| {
            button(
                "timeline-redo",
                &icons::REDO,
                "Redo",
                locked || s.history.next_redo().is_none(),
                Studio::redo,
                k,
            )
        }))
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
        .child(clock(s, width >= 900. && (idle || width >= 1030.), k))
        .child(el().grow(1.0))
        .children((t.selected.len() > 1).then(|| {
            text(format!("{} selected", t.selected.len()))
                .font(k.ty.small)
                .color(k.c.text_muted)
        }))
        .child({
            let help = if t.region.is_none() && idle {
                "Add current frame to chat".into()
            } else {
                format!("Add to chat · {}", s.timeline_reference().help())
            };
            let b = k
                .interactive(row())
                .key("timeline-chat")
                .role("button")
                .label("Add to chat")
                .center()
                .h(28.)
                .px(7.)
                .gap(4.)
                .radius(6.)
                .fill(k.c.pressed)
                .help(help)
                .on_press(Studio::attach_time)
                .child(rune::icon(&icons::PLUS, 16.).color(k.c.icon_accent));
            if width >= 820. {
                b.child(text("Add to chat").font(k.ty.small).color(k.c.icon_accent))
            } else {
                b
            }
        })
        .child(
            IconButton::new(&icons::CHAT)
                .variant(IconButtonVariant::Ghost)
                .side(28.)
                .help("Comment on frame or I/O range")
                .on_press(|s: &mut Studio, tx: &mut Tx| s.comment_time(tx))
                .build(k)
                .key("timeline-comment"),
        )
        .child(divider(k))
        .child(button(
            "zoom-out",
            &icons::MINUS,
            "Zoom out",
            false,
            |s| s.timeline.zoom_by(1.0 / 1.5),
            k,
        ))
        .children(wide.then(|| zoom(s, k)))
        .child(button(
            "zoom-in",
            &icons::PLUS,
            "Zoom in",
            false,
            |s| s.timeline.zoom_by(1.5),
            k,
        ))
        .child(button(
            "zoom-fit",
            &icons::FIT,
            "Zoom to fit",
            false,
            |s| s.timeline.zoom_to_fit(),
            k,
        ))
        .child(button(
            "expand-timeline",
            if s.panels.timeline_expanded {
                &icons::SHRINK
            } else {
                &icons::EXPAND
            },
            "Expand or restore timeline",
            false,
            |s| {
                s.panels.timeline_expanded ^= true;
                s.save_panels();
            },
            k,
        ))
        .child(
            IconButton::new(&icons::MORE)
                .variant(IconButtonVariant::Ghost)
                .side(28.)
                .help("Timeline actions and shortcuts")
                .on_press(actions)
                .build(k)
                .key("timeline-actions"),
        )
        .child(fold_button(
            Panel::Timeline,
            "Timeline",
            &icons::DOWN,
            true,
            k,
        ))
}

/// The playhead's time, live, and the length of the video.
fn clock(s: &Studio, total: bool, k: &Kit) -> El {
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
        .children(total.then(|| {
            text(timecode(project.duration, project.fps))
                .w(58.0)
                .font(font)
                .color(k.c.text_muted)
        }))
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

fn actions(s: &mut Studio, tx: &mut Tx) {
    let can_edit = !s.chat.is_working();
    let selection = can_edit && !s.timeline.selected.is_empty();
    let menu = PopupMenu::new()
        .item(
            PopupItem::new("undo", "Undo   ⌘Z")
                .enabled(can_edit && s.history.next_undo().is_some()),
        )
        .item(
            PopupItem::new("redo", "Redo   ⇧⌘Z")
                .enabled(can_edit && s.history.next_redo().is_some()),
        )
        .separator()
        .item(PopupItem::new("copy", "Copy clips   ⌘C").enabled(selection))
        .item(PopupItem::new("cut", "Cut clips   ⌘X").enabled(selection))
        .item(
            PopupItem::new("paste", "Paste at playhead   ⌘V")
                .enabled(can_edit && !s.timeline.clipboard.is_empty()),
        )
        .item(
            PopupItem::new("group", "Group   ⌘G")
                .enabled(selection && s.timeline.selected.len() > 1),
        )
        .item(
            PopupItem::new("ungroup", "Ungroup   ⇧⌘G").enabled(
                selection
                    && s.history
                        .project()
                        .groups
                        .iter()
                        .flatten()
                        .any(|id| s.timeline.selected.contains(id)),
            ),
        )
        .separator()
        .item(PopupItem::new("in", "Set loop start   I"))
        .item(PopupItem::new("out", "Set loop end   O"))
        .item(PopupItem::new("clear", "Clear loop").enabled(s.timeline.region.is_some()))
        .item(PopupItem::new("zoom", "Zoom to selection   Z"))
        .item(PopupItem::new("follow", "Return to playhead"))
        .item(PopupItem::new("add", "Add track").enabled(can_edit))
        .item(PopupItem::new("reset", "Reset timeline height"));
    tx.popup_menu(
        menu,
        "timeline-actions",
        |s: &mut Studio, key, _| match key {
            Some("undo") => s.undo(),
            Some("redo") => s.redo(),
            Some("copy") => s.copy_clips(false),
            Some("cut") => s.copy_clips(true),
            Some("paste") => s.paste_clips(),
            Some("group") => s.group(true),
            Some("ungroup") => s.group(false),
            Some("in") => s.mark_in(),
            Some("out") => s.mark_out(),
            Some("clear") => s.set_region(None),
            Some("zoom") => s.timeline.zoom_to_selection(s.history.project()),
            Some("follow") => {
                s.timeline.browsing.set(false);
                s.timeline.follow(false);
            }
            Some("add") => s.add_track(),
            Some("reset") => {
                s.panels.timeline_height = None;
                s.panels.timeline_expanded = false;
                s.save_panels();
            }
            _ => {}
        },
    );
}
