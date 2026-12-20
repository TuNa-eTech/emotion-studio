//! The export panel, in the place of the media panel while it is open.

use std::time::Duration;

use rune::{El, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Progress,
    SegmentedControl,
};

use super::card;
use super::icons;
use crate::canvas::minutes;
use crate::export::{End, QUALITIES, SIZES, Status, megabytes};
use crate::layout::{PANEL_HEAD, STRIP, Zone};
use crate::studio::Studio;

pub fn view(s: &Studio, zone: Zone, k: &Kit) -> El {
    let head = row()
        .w_full()
        .h(PANEL_HEAD)
        .pl(16.0)
        .pr((STRIP - 28.0) / 2.0)
        .center_y()
        .child(
            text("Export video")
                .grow(1.0)
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            IconButton::new(&icons::CLOSE)
                .variant(IconButtonVariant::Ghost)
                .side(28.0)
                .help("Close")
                .on_press(Studio::toggle_export)
                .build(k)
                .key("close-export"),
        );
    card("export-panel", k)
        .label("Export video")
        .w(zone.size)
        .h_full()
        .child(head)
        .child(content(s, k))
}

fn content(s: &Studio, k: &Kit) -> El {
    let project = s.history.project();
    let choice = s.exporter.choice;
    let status = s.exporter.status();
    let busy = status.is_some();
    let [width, height] = project
        .size
        .pixels()
        .map(|side| (f64::from(side) * SIZES[choice.size].1).round());
    let facts = format!(
        "{} · {width} × {height} · {} fps · {}",
        project.size.name(),
        project.fps,
        minutes(project.duration, project.fps),
    );
    let sizes = pick(
        "Resolution",
        SIZES.map(|s| s.0),
        choice.size,
        busy,
        |s, i| s.set_choice(|c| c.size = i),
        k,
    );
    let qualities = pick(
        "Quality",
        QUALITIES.map(|q| q.0),
        choice.quality,
        busy,
        |s, i| s.set_choice(|c| c.quality = i),
        k,
    );
    let empty = project.clips.is_empty();
    let body = col()
        .w_full()
        .px(16.0)
        .pb(16.0)
        .gap(16.0)
        .child(note(facts, k))
        .child(sizes)
        .child(qualities);
    match status {
        Some(status) => body.child(running(&status, k)),
        None => body
            .child(
                Button::new("Choose location and export…")
                    .variant(ButtonVariant::Contrast)
                    .control_size(ControlSize::Large)
                    .disabled(empty)
                    .on_press(|s: &mut Studio, tx: &mut Tx| s.choose_export(tx))
                    .build(k)
                    .key("start-export")
                    .w_full(),
            )
            .children(empty.then(|| note("This project has no clips to export yet.".into(), k)))
            .children(s.exporter.end.as_ref().map(|end| ended(end, k))),
    }
}

/// A labelled choice between a few names.
fn pick<const N: usize>(
    label: &'static str,
    names: [&'static str; N],
    now: usize,
    disabled: bool,
    change: fn(&mut Studio, usize),
    k: &Kit,
) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(text(label).font(k.ty.small).color(k.c.text_muted))
        .child(
            SegmentedControl::new(&names, Some(now))
                .key(label)
                .label(label)
                .width(None)
                .aria_disabled(disabled)
                .on_pick(move |s: &mut Studio, i, _| change(s, i))
                .build(k),
        )
}

fn running(status: &Status, k: &Kit) -> El {
    let Status { done, frames, left } = status;
    let left = match left {
        Some(left) => format!(" · {} left", spoken(*left)),
        None => String::new(),
    };
    let what = match done == frames {
        true => "Finishing the file…".to_owned(),
        false => format!("{done} / {frames} frames{left}"),
    };
    col()
        .key("export-running")
        .w_full()
        .gap(10.0)
        .child(
            Progress::new(Some(status.share()))
                .label("Export progress")
                .color(k.c.icon_accent)
                .build(k),
        )
        .child(note(what, k))
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut Studio| s.exporter.cancel())
                .build(k)
                .key("cancel-export")
                .w_full(),
        )
}

fn ended(end: &End, k: &Kit) -> El {
    let shown = col().key("export-end").w_full().gap(10.0);
    let (file, bytes) = match end {
        End::Done { file, bytes } => (file.clone(), *bytes),
        End::Cancelled => {
            return shown.child(note("Cancelled. No file was written.".into(), k));
        }
        End::Failed(error) => {
            return shown.child(
                note(format!("Couldn't export: {error}"), k)
                    .role("alert")
                    .color(k.c.danger.fg),
            );
        }
    };
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let button = |key: &'static str, name: &'static str| {
        Button::new(name)
            .variant(ButtonVariant::Neutral)
            .on_press({
                let file = file.clone();
                move |s: &mut Studio, tx: &mut Tx| s.show_export(&file, key == "reveal", tx)
            })
            .build(k)
            .key(key)
    };
    shown
        .child(note(format!("Exported {name} ({})", megabytes(bytes)), k))
        .child(
            row()
                .gap(8.0)
                .child(button("reveal", "Show in Finder"))
                .child(button("play-file", "Play")),
        )
}

fn note(words: String, k: &Kit) -> El {
    text(words)
        .w_full()
        .wrap()
        .font(k.ty.small)
        .color(k.c.text_muted)
}

fn spoken(left: Duration) -> String {
    match left.as_secs() {
        s if s < 60 => format!("{} s", s.max(1)),
        s => format!("{} min", s.div_ceil(60)),
    }
}
