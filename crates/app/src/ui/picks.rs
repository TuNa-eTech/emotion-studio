//! The elements a message is about, as small labels: over the field of the chat, in what was
//! sent, and as numbers on the preview.

use rune::{El, Icon, col, icon, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit};

use super::icons;
use crate::request::{Kind, Pick, Request};
use crate::studio::Studio;
use crate::theme::{STAGE, on_stage};

/// More than these are counted.
const SHOWN: usize = 4;
const GAP: f32 = 4.0;

fn glyph(kind: Kind) -> &'static Icon {
    match kind {
        Kind::Text | Kind::Counter => &icons::TEXT,
        Kind::Shape | Kind::Glow => &icons::LOGO,
        Kind::Image => &icons::MEDIA,
        Kind::Video => &icons::DEMO,
        Kind::Audio => &icons::MUSIC,
        Kind::Scene => &icons::CODE,
    }
}

/// The number a message can name an element by.
pub fn number(number: usize, k: &Kit) -> El {
    row()
        .h(16.0)
        .min_w(16.0)
        .px(4.0)
        .radius(8.0)
        .center()
        .fill(on_stage())
        .child(
            text(number.to_string())
                .font(k.ty.small)
                .color(STAGE)
                .a11y_hidden(),
        )
}

/// What is selected now and goes with the next message.
pub fn selected(s: &Studio, width: f32, k: &Kit) -> Option<El> {
    let project = s.history.project();
    let clips = s.timeline.selected.iter().filter_map(|id| project.clip(id));
    let picks: Vec<_> = clips.map(|clip| Pick::new(clip, None, None)).collect();
    lines(&picks, width, k, |chip, pick| {
        let clip = pick.clip.clone();
        let close = IconButton::new(&icons::CLOSE)
            .variant(IconButtonVariant::Ghost)
            .side(20.0)
            .help("Leave out")
            .on_press(move |s: &mut Studio| {
                s.timeline.selected.shift_remove(&clip);
            })
            .build(k)
            .key("leave-out");
        chip.pr(2.0).child(close)
    })
}

/// What a message that was sent is about. A press shows the element.
pub fn sent(s: &Studio, request: &Request, width: f32, k: &Kit) -> Option<El> {
    let clips = lines(&request.picks, width, k, |chip, pick| {
        let (clip, frame) = (pick.clip.clone(), request.frame);
        k.interactive(chip)
            .role("button")
            .label(format!("Show {}", pick.label))
            .on_press(move |s: &mut Studio| s.show_pick(&clip, frame))
    });
    if request.attachments.is_empty() {
        return clips;
    }
    let marks = request.attachments.iter().filter_map(|a| match a {
        crate::request::Attachment::Mark(mark) => Some(super::review::chip(s, mark, None, k)),
        crate::request::Attachment::Timeline(t) => Some(time_card(s, t, None, k)),
        _ => None,
    });
    let names = request
        .attachments
        .iter()
        .filter(|a| {
            !matches!(
                a,
                crate::request::Attachment::Mark(_) | crate::request::Attachment::Timeline(_)
            )
        })
        .map(|a| a.name())
        .collect::<Vec<_>>()
        .join(" · ");
    Some(
        col()
            .w(width)
            .gap(3.)
            .children(clips)
            .children(marks)
            .children((!names.is_empty()).then(|| {
                text(names)
                    .w(width)
                    .wrap()
                    .font(k.ty.small)
                    .color(k.c.text_muted)
            })),
    )
}

/// Two to a line, so that names stay readable in a narrow chat.
fn lines(picks: &[Pick], width: f32, k: &Kit, finish: impl Fn(El, &Pick) -> El) -> Option<El> {
    if picks.is_empty() {
        return None;
    }
    let several = picks.len() > 1;
    let widest = match several {
        true => (width - GAP) / 2.0,
        false => width,
    };
    let chip = |(index, pick): (usize, &Pick)| {
        let chip = row()
            .key(format!("pick-{}", pick.clip))
            .max_w(widest)
            .h(24.0)
            .px(6.0)
            .gap(5.0)
            .radius(8.0)
            .border(1.0, k.c.border_base)
            .fill(k.c.bg_base)
            .center_y()
            .children(several.then(|| number(index + 1, k)))
            .child(icon(glyph(pick.kind), 13.0).color(k.c.icon_muted))
            .child(
                text(pick.label.clone())
                    .min_w(0.0)
                    .truncate()
                    .font(k.ty.small)
                    .color(k.c.text_base),
            );
        finish(chip, pick)
    };
    let chips: Vec<_> = picks.iter().enumerate().take(SHOWN).map(chip).collect();
    let mut chips = chips.into_iter();
    let mut rows = Vec::new();
    while let Some(first) = chips.next() {
        rows.push(row().gap(GAP).child(first).children(chips.next()));
    }
    let more = picks.len().saturating_sub(SHOWN);
    let more = (more > 0).then(|| {
        text(format!("+{more} more"))
            .pl(6.0)
            .font(k.ty.small)
            .color(k.c.text_muted)
    });
    Some(
        col()
            .key("picks")
            .items_start()
            .gap(GAP)
            .children(rows)
            .children(more),
    )
}

/// The names of the elements, for where there is one line.
pub fn names(request: &Request) -> Option<String> {
    if let Some(a) = request.attachments.first() {
        return Some(a.name().to_string());
    }
    let first = request.picks.first()?;
    Some(match request.picks.len() {
        1 => first.label.clone(),
        count => format!("{} +{}", first.label, count - 1),
    })
}

pub fn time_card(
    s: &Studio,
    t: &crate::timeline_refs::Reference,
    index: Option<usize>,
    k: &Kit,
) -> El {
    let status = t
        .status(s.history.project())
        .or_else(|| (index.is_some() && !t.check_input(s.history.project())).then_some("Changed"));
    let label = match status {
        Some(reason) => format!("{reason} · {}", t.label),
        None => t.label.clone(),
    };
    let help = t.help();
    let reference = t.clone();
    let jump = rune_kit::Button::new(label.clone())
        .variant(rune_kit::ButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Small)
        .label_with(move |font, color| {
            text(label)
                .font(font)
                .color(color)
                .truncate()
                .min_w(0.)
                .grow(1.)
        })
        .on_press(move |s: &mut Studio| s.revisit(&reference))
        .build(k)
        .help(help)
        .min_w(0.)
        .grow(1.)
        .h(26.);
    let mut card = row()
        .w_full()
        .h(28.)
        .radius(6.)
        .fill(k.c.pressed)
        .center_y()
        .child(jump);
    if let Some(i) = index {
        card = card.key(format!("time-card-{i}")).child(
            IconButton::new(&icons::SPARKLE)
                .variant(IconButtonVariant::Ghost)
                .side(24.)
                .help("Choose source, Preview and sound for generation")
                .on_press(move |s: &mut Studio| {
                    s.ai.managed.reviewing = Some(i);
                    s.ai.managed.error = None;
                })
                .build(k)
                .key(format!("time-generation-{i}")),
        );

        if status == Some("Changed") {
            card = card.child(
                IconButton::new(&icons::HISTORY)
                    .variant(IconButtonVariant::Ghost)
                    .side(22.)
                    .help("Update to current clip times")
                    .on_press(move |s: &mut Studio| s.refresh_time(i))
                    .build(k)
                    .key(format!("refresh-time-{i}")),
            );
        }
        card = card.child(
            IconButton::new(&icons::CLOSE)
                .variant(IconButtonVariant::Ghost)
                .side(22.)
                .help("Remove time reference")
                .on_press(move |s: &mut Studio| {
                    s.chat.attachments.remove(i);
                    s.save_chats();
                })
                .build(k)
                .key(format!("detach-{i}")),
        );
    }
    card
}
