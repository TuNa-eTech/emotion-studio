//! Export is a modal over the editor. Its worker outlives the dialog.
use super::icons;
use crate::canvas::timecode;
use crate::export::{End, Level, QUALITIES, SIZES, audio_in, megabytes};
use crate::studio::Studio;
use rune::{El, PopupItem, PopupMenu, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Dialog, IconButton, IconButtonVariant, Kit, Progress,
};

fn small(words: impl Into<String>, k: &Kit) -> El {
    text(words.into()).font(k.ty.small).color(k.c.text_muted)
}
fn label(words: impl Into<String>, k: &Kit) -> El {
    text(words.into())
        .font(k.ty.ui_compact)
        .color(k.c.text_base)
}
fn button(
    key: &'static str,
    title: &'static str,
    k: &Kit,
    primary: bool,
    press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    Button::new(title)
        .variant(if primary {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Ghost
        })
        .control_size(ControlSize::Large)
        .on_press(press)
        .build(k)
        .key(key)
}
fn line(k: &Kit) -> El {
    el().h(1.).w_full().fill(k.c.border_base)
}
fn space() -> El {
    el().grow(1.).min_w(0.)
}

pub fn view(s: &Studio, (w, h): (f32, f32), k: &Kit, over: &mut Vec<El>) {
    let e = &s.exporter;
    if !e.open {
        return;
    }
    let width = (w - 32.).min(846.);
    let height = (h - 40.).min(586.);
    let short = height < 565.;
    let narrow = width < 730.;
    let head = row()
        .w_full()
        .h(if short { 48. } else { 58. })
        .px(19.)
        .gap(11.)
        .center_y()
        .child(icon(&icons::EXPORT, 18.).color(k.c.icon_accent))
        .child(
            text("Export video")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(space())
        .child(
            IconButton::new(&icons::CLOSE)
                .side(28.)
                .variant(IconButtonVariant::Ghost)
                .help(if e.status().is_some() {
                    "Run in background"
                } else {
                    "Close"
                })
                .on_press(Studio::close_export)
                .build(k)
                .key("close-export"),
        );
    let editing = e.status().is_none() && e.end.is_none() && !e.quitting;
    let mut main = if narrow { col() } else { row() };
    let left = if narrow {
        width
    } else {
        (width * 0.46).round()
    };
    let pad = if short { 16. } else { 23. };
    let middle_h = height - if short { 110. } else { 132. };
    let side = summary(s, k, left - 2. * pad, short, narrow, editing)
        .w(left)
        .min_h(if narrow { 0. } else { middle_h })
        .padding(pad)
        .fill(k.c.page);
    let mut right = if editing {
        form(s, k, short).key("export-options")
    } else {
        result(s, k).key("export-result")
    };
    right = right.padding(pad).fill(k.c.bg_base);
    if narrow {
        right = right.w_full()
    } else {
        right = right.grow(1.).min_w(0.);
        if !editing {
            right = right.min_h(middle_h).center_y()
        }
    }
    main = main.w_full().child(side).child(right);
    let middle = col()
        .key("export-body")
        .grow(1.)
        .w_full()
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .child(main);
    let body = col()
        .key("export-panel")
        .radius(10.)
        .clip_rounded(10.)
        .fill(k.c.bg_base)
        .w_full()
        .h_full()
        .child(head)
        .child(line(k))
        .child(middle)
        .child(line(k))
        .child(footer(s, k, editing).h(if short { 60. } else { 72. }));
    Dialog::new("export-dialog", "Export video")
        .open(true)
        .header(false)
        .body_padded(false)
        .body_scrollable(false)
        .layer_margin(12.)
        .width(width)
        .height(height)
        .on_close_tx(Studio::close_export)
        .child(body)
        .build(k, over);
}

fn summary(s: &Studio, k: &Kit, width: f32, short: bool, narrow: bool, editing: bool) -> El {
    let e = &s.exporter;
    let doc = e.doc(s.history.project());
    let [w, h] = e.choice.how().dimensions(doc);
    let frames = e.range(doc);
    let audio = audio_in(doc, &frames);
    let ratio = doc.size.name();
    let meta = |left: String, right: String| {
        row()
            .center_y()
            .w_full()
            .gap(6.)
            .child(small(left, k))
            .child(space())
            .child(small(right, k))
    };
    let preview = el()
        .key("export-picture")
        .w_full()
        .h(if narrow { 115. } else { width * 9. / 16. })
        .radius(10.)
        .clip_rounded(10.)
        .fill(super::super::theme::STAGE)
        .native_surface(&e.picture, SurfaceFit::Fit);
    let mut side = col()
        .gap(if short { 9. } else { 13. })
        .child(preview)
        .child(
            text(doc.title.clone())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .w_full()
                .truncate_middle(),
        )
        .child(meta(
            format!("{w} × {h}  ·  {ratio}"),
            format!(
                "{} fps  ·  {}",
                doc.fps,
                timecode(frames.len() as u32, doc.fps)
            ),
        ))
        .child(meta(
            emotion_render::EXPORT_FORMAT.into(),
            if audio { "AAC · 48 kHz" } else { "No audio" }.into(),
        ))
        .child(line(k));
    let range = if e.draft.range.is_some() {
        format!(
            "In / Out · {}–{}",
            timecode(frames.start, doc.fps),
            timecode(frames.end, doc.fps)
        )
    } else {
        "Entire timeline".into()
    };
    let can_pick = editing && (s.timeline.region.is_some() || e.draft.range.is_some());
    let pick = Button::new(range)
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Large)
        .disabled(!can_pick);
    let pick = if can_pick {
        pick.trailing(icon(&icons::SMALL_DOWN, 10.).color(k.c.text_muted))
    } else {
        pick
    };
    let pick = pick
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            let part = s.exporter.draft.range.is_some();
            let menu = PopupMenu::new()
                .item(PopupItem::new("all", "Entire timeline").checked(!part))
                .item(
                    PopupItem::new("part", "In / Out")
                        .checked(part)
                        .enabled(s.timeline.region.is_some()),
                );
            tx.popup_menu(menu, "export-range", |s: &mut Studio, id, _| {
                s.exporter.draft.range = match id {
                    Some("all") => None,
                    Some("part") => s.timeline.region.clone(),
                    _ => return,
                };
                s.export_picture();
            });
        })
        .build(k)
        .key("export-range");
    side = side.child(
        row()
            .w_full()
            .center_y()
            .child(label("Range", k))
            .child(space())
            .child(pick),
    );
    if e.draft.range.is_some() {
        side = side.child(
            small(
                format!(
                    "{} frames · {} to {} (exclusive)",
                    frames.len(),
                    frames.start,
                    frames.end
                ),
                k,
            )
            .wrap(),
        )
    } else if editing && !can_pick {
        side = side.child(
            small("Set In and Out on the timeline to export a section.", k)
                .w_full()
                .wrap(),
        )
    }
    if editing && let Some(error) = s.export_error().or(e.note.as_deref()) {
        side = side.child(
            small(error, k)
                .key("export-error")
                .role("alert")
                .color(k.c.danger.fg)
                .wrap()
                .w_full(),
        )
    } else if editing && e.choice.resolution > 1080 {
        side = side.child(
            small(
                "Upscaling from the project size. Raster media may look soft.",
                k,
            )
            .wrap()
            .w_full(),
        )
    }
    side
}

fn form(s: &Studio, k: &Kit, short: bool) -> El {
    let e = &s.exporter;
    let input = rune_kit::TextInput::new(&e.draft.name)
        .label("File name")
        .width(None)
        .height(if short { 34. } else { 38. })
        .on_edit(|s: &mut Studio| &mut s.exporter.draft.name)
        .on_submit(|s: &mut Studio, _: &mut Tx| s.start_export());
    let input = if e.draft.has_extension() {
        input
    } else {
        input.trailing(small(".mp4", k))
    };
    let name = input.build(k).key("export-name");
    let path = e
        .draft
        .folder
        .as_ref()
        .map(|d| d.display().to_string())
        .unwrap_or_else(|| "Choose folder".into());
    let folder = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(
            Button::new(path.clone())
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Large)
                .icon(&icons::FOLDER_OPEN)
                .trailing(icon(&icons::SMALL_DOWN, 10.).color(k.c.text_muted))
                .label_with({
                    let path = path.clone();
                    move |font, color| {
                        text(path)
                            .font(font)
                            .color(color)
                            .grow(1.)
                            .min_w(0.)
                            .truncate_middle()
                    }
                })
                .on_press(recent)
                .build(k)
                .key("export-folders")
                .help(path)
                .label("Recent export folders")
                .grow(1.)
                .min_w(0.),
        )
        .child(button(
            "export-browse",
            "Browse…",
            k,
            false,
            Studio::browse_export,
        ));
    let sizes = SIZES.map(|(name, resolution)| {
        if resolution == 2160
            && matches!(
                s.history.project().size,
                emotion_project::Size::Square | emotion_project::Size::Feed
            )
        {
            "2160p"
        } else {
            name
        }
    });
    let selected = SIZES.iter().position(|&(_, r)| r == e.choice.resolution);
    let mut resolution = rune_kit::SegmentedControl::new(&sizes, selected)
        .label("Resolution")
        .key("export-resolution")
        .width(None)
        .on_pick(|s: &mut Studio, i, _| s.set_choice(|c| c.resolution = SIZES[i].1));
    for (i, (_, r)) in SIZES.iter().enumerate() {
        resolution = resolution.segment_key(i, format!("export-size-{r}"));
    }
    let mut options = rune_kit::RadioGroup::new()
        .label("Quality")
        .hide_label()
        .key("export-quality")
        .gap(if short { 7. } else { 12. });
    for (i, &(title, quality)) in QUALITIES.iter().enumerate() {
        let level = Level::ALL[i];
        let active = level == e.choice.quality;
        let how = emotion_render::Export {
            quality,
            ..e.choice.how()
        };
        let rate = format!("{:.1} Mbps", how.bitrate(s.history.project()) as f64 / 1e6);
        let hint = [
            "Small file for review",
            "Balanced size and detail",
            "Higher bitrate for more detail",
        ][i];
        options = options.item(
            rune_kit::RadioItem::new(format!("{title} · {rate}"), active)
                .key(format!("export-quality-{i}"))
                .description(hint)
                .on_select(move |s: &mut Studio| s.set_choice(|c| c.quality = level)),
        );
    }
    let group = |title: &str, control: El| {
        rune_kit::Field::new()
            .label(title.to_owned())
            .control(control)
            .build(k)
    };
    col()
        .gap(if short { 10. } else { 17. })
        .child(group("File name", name))
        .child(group("Save to", folder))
        .child(group("Resolution", resolution.build(k)))
        .child(group("Quality", options.build(k)))
}

fn recent(s: &mut Studio, tx: &mut Tx) {
    let mut dirs = s.exporter.recent.clone();
    if let Some(dir) = crate::export::movies()
        && s.exporter.draft.folder.as_ref() == Some(&dir)
        && !dirs.contains(&dir)
    {
        dirs.push(dir)
    }
    let mut menu = PopupMenu::new().items(dirs.iter().enumerate().map(|(i, d)| {
        PopupItem::new(i.to_string(), d.display().to_string())
            .checked(s.exporter.draft.folder.as_ref() == Some(d))
    }));
    if !dirs.is_empty() {
        menu = menu.separator()
    }
    tx.popup_menu(
        menu.item(PopupItem::new("browse", "Choose folder…")),
        "export-folders",
        move |s: &mut Studio, pick, tx| {
            if pick == Some("browse") {
                s.browse_export(tx)
            } else if let Some(dir) = pick
                .and_then(|v| v.parse::<usize>().ok())
                .and_then(|i| dirs.get(i))
            {
                s.exporter.manual_folder = true;
                s.exporter.draft.folder = Some(dir.clone());
                s.exporter.note = None;
            }
        },
    )
}

fn result(s: &Studio, k: &Kit) -> El {
    let e = &s.exporter;
    let mut body = col().gap(14.);
    let title = |t: &str| {
        text(t.to_owned())
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .w_full()
            .wrap()
    };
    if e.quitting {
        if e.status().is_none() {
            return body.child(title("Export stopped running. Quit Studio?"));
        }
        return body.child(title("Quit and cancel export?")).child(
            small(
                "The current export will be discarded. Keep Studio open to finish the video.",
                k,
            )
            .w_full()
            .wrap(),
        );
    }
    let file = match &e.end {
        Some(End::Done { file, .. }) => Some(file.as_path()),
        _ => e.output(),
    };
    let path = file.map_or_else(String::new, |f| f.display().to_string());
    if let Some(status) = e.status() {
        let stage = if status.cancelling {
            "Cancelling…"
        } else if status.done == 0 {
            "Preparing video…"
        } else if status.done == status.frames {
            "Finishing the file…"
        } else {
            "Exporting video…"
        };
        let left = status
            .left
            .map(|d| format!(" · {} s left", d.as_secs().max(1)))
            .unwrap_or_default();
        return body
            .child(title(stage))
            .child(small(path.clone(), k).help(path).w_full().truncate_middle())
            .child(
                Progress::new(Some(status.share()))
                    .build(k)
                    .key("export-running")
                    .w_full(),
            )
            .child(
                row()
                    .w_full()
                    .child(label(format!("{:.0}%", status.share() * 100.), k))
                    .child(space())
                    .child(small(
                        format!("{} / {} frames{left}", status.done, status.frames),
                        k,
                    )),
            )
            .child(
                small(
                    "Keep editing while this version renders. Leave Studio open until it finishes.",
                    k,
                )
                .w_full()
                .wrap(),
            );
    }
    let heading = match &e.end {
        Some(End::Done { .. }) => "Export complete",
        Some(End::Conflict(_)) => "A file with this name already exists",
        Some(End::Cancelled) => "Export cancelled",
        _ => "Export failed",
    };
    body = body
        .child(title(heading))
        .child(small(path.clone(), k).help(path).w_full().truncate_middle());
    match &e.end {
        Some(End::Done { file, bytes }) => {
            let show = |reveal| {
                let file = file.clone();
                let (key, title) = if reveal {
                    ("reveal", "Show in Finder")
                } else {
                    ("play-file", "Open video")
                };
                button(key, title, k, false, move |s, tx| {
                    s.show_export(&file, reveal, tx)
                })
            };
            body = body
                .child(label(
                    format!(
                        "{} · {:.1} s elapsed",
                        megabytes(*bytes),
                        e.elapsed.as_secs_f32()
                    ),
                    k,
                ))
                .child(row().gap(6.).child(show(false)).child(show(true)))
        }
        Some(End::Conflict(_)) => {
            let hint = "Keep both adds a number to the new file. Replace overwrites the existing video only after export succeeds.";
            body = body.child(small(hint, k).w_full().wrap());
        }
        Some(End::Failed(error)) => {
            body = body.child(
                small(error, k)
                    .role("alert")
                    .w_full()
                    .wrap()
                    .color(k.c.danger.fg),
            )
        }
        _ => {}
    }
    body.children(e.note.as_ref().map(|n| small(n, k).w_full().wrap()))
}

fn footer(s: &Studio, k: &Kit, editing: bool) -> El {
    let e = &s.exporter;
    let foot = row().w_full().px(18.).gap(8.).center_y();
    let close = |key, title, primary| button(key, title, k, primary, Studio::close_export);
    if e.quitting {
        return foot
            .child(space())
            .child(button(
                "quit-export",
                if e.status().is_some() {
                    "Cancel export and quit"
                } else {
                    "Quit Studio"
                },
                k,
                false,
                |s, tx| {
                    s.exporter.finish();
                    tx.quit()
                },
            ))
            .child(close("stay", "Keep Studio open", true));
    }
    if editing {
        let doc = s.history.project();
        let frames = e.range(doc);
        let bytes = e
            .choice
            .how()
            .target_bytes(doc, frames.len() as u32, audio_in(doc, &frames));
        return foot
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(3.)
                    .child(label(
                        format!("≈ {} at target bitrate", megabytes(bytes)),
                        k,
                    ))
                    .child(small("Actual size varies by content.", k)),
            )
            .child(close("cancel-settings", "Cancel", false))
            .child(
                Button::new("Export video")
                    .variant(ButtonVariant::Contrast)
                    .control_size(ControlSize::Large)
                    .disabled(s.export_error().is_some())
                    .on_press(Studio::start_export)
                    .build(k)
                    .key("start-export"),
            );
    }
    let foot = foot.child(space());
    if e.status().is_some() {
        return foot
            .child(button(
                "cancel-export",
                "Cancel export",
                k,
                false,
                |s, _| s.exporter.cancel(),
            ))
            .child(close("background-export", "Run in background", true));
    }
    if matches!(e.end, Some(End::Conflict(_))) {
        return foot
            .child(button("back-export", "Cancel", k, false, |s, _| {
                s.edit_export()
            }))
            .child(button("replace-export", "Replace", k, false, |s, _| {
                s.resolve_export(true)
            }))
            .child(button("keep-both", "Keep both", k, true, |s, _| {
                s.resolve_export(false)
            }));
    }
    let same = e.project == s.projects.open;
    let failed = matches!(e.end, Some(End::Failed(_)));
    let mut foot = foot.child(button(
        "again-export",
        if !same {
            "Export current project"
        } else if failed {
            "Change folder"
        } else {
            "Export again"
        },
        k,
        false,
        move |s, tx| {
            s.edit_export();
            if failed && same {
                s.browse_export(tx)
            }
        },
    ));
    if failed && same {
        foot = foot.child(button("retry-export", "Retry", k, false, |s, _| {
            s.edit_export();
            s.start_export()
        }));
    }
    foot.child(close("done-export", "Done", true))
}
