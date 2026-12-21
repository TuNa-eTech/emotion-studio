//! Track controls, drag preview, and confirmation of destructive actions.
use crate::studio::Studio;
use crate::timeline::Camera;
use crate::ui::icons;
use emotion_project::{Project, Track};
use rune::{
    Color, Drag, El, Icon, Key, Phase, PopupItem, PopupMenu, Tx, col, el, row, text, text_input,
};
use rune_kit::{IconButton, IconButtonVariant, Kit};

// Track names

pub(super) fn headers(
    s: &Studio,
    project: &Project,
    camera: Camera,
    header: f32,
    bar: f32,
    k: &Kit,
) -> El {
    let rows = project.tracks.iter().rev().enumerate();
    let names = rows
        .filter(|(row, track)| {
            let top = camera.y(*row);
            top < camera.size[1] && top + camera.row > 0.
                || s.timeline
                    .reordering
                    .as_ref()
                    .is_some_and(|(id, _)| *id == track.id)
        })
        .map(|(row, track)| track_header(s, track, camera.y(row), header, camera.row, k));
    let add = IconButton::new(&icons::PLUS)
        .variant(IconButtonVariant::Ghost)
        .side(28.0)
        .help("Add track")
        .on_press(Studio::add_track)
        .build(k)
        .key("add-track")
        .absolute(10.0, camera.y(project.tracks.len()) + 8.0);
    col()
        .w(header)
        .h_full()
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_weak)
        .child(
            row()
                .w_full()
                .h(bar)
                .center_y()
                .px(6.)
                .gap(2.)
                .child(
                    k.interactive(row())
                        .key("density")
                        .role("button")
                        .center_y()
                        .h(26.)
                        .help("Cycle track height")
                        .on_press(|s: &mut Studio| s.switch(|v| v.density = v.density.next()))
                        .child(rune::icon(&icons::RULES, 13.).color(k.c.text_muted))
                        .gap(4.)
                        .child(
                            text(format!("{:?}", s.timeline.switches.density))
                                .font(k.ty.small)
                                .color(k.c.text_muted),
                        ),
                )
                .child(el().grow(1.))
                .children(s.timeline.region.as_ref().map(|_| {
                    k.interactive(row())
                        .key("clear-loop")
                        .role("button")
                        .center()
                        .h(26.)
                        .help("Clear loop")
                        .on_press(|s: &mut Studio| s.set_region(None))
                        .child(text("I/O ×").font(k.ty.small).color(k.c.icon_accent))
                })),
        )
        .child(
            el().key("headers")
                .size(header, camera.size[1])
                .clip_soft(0.0)
                .on_wheel(|s: &mut Studio, event, tx| {
                    s.timeline.pan(0.0, event.dy);
                    tx.instant();
                    true
                })
                .children(names)
                .child(add),
        )
}

fn track_header(s: &Studio, track: &Track, y: f32, header: f32, height: f32, k: &Kit) -> El {
    let id = &track.id;
    let base = row()
        .key(format!("track-{id}"))
        .label(track.name.clone())
        .absolute(0.0, y)
        .size(header, height)
        .pl(10.0)
        .pr(2.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_weak);
    if let Some((_, edit)) = s.timeline.renaming.as_ref().filter(|(r, _)| r == id) {
        return base.child(
            text_input(edit, k.ty.ui_compact)
                .single_line()
                .key("rename-track")
                .label("Track name")
                .grow(1.0)
                .min_w(0.0)
                .color(k.c.text_base)
                .caret(k.c.text_base, k.selection())
                .on_edit_opt(|s: &mut Studio| s.timeline.renaming.as_mut().map(|(_, e)| e))
                .on_submit(|s: &mut Studio, _: &mut Tx| s.finish_renaming_track())
                .on_focus_change(|s: &mut Studio, focused, _: &mut Tx| {
                    if !focused {
                        s.finish_renaming_track();
                    }
                })
                .on_input_key(|s: &mut Studio, event, _: &mut Tx| {
                    let cancel = event.key == Key::Escape;
                    if cancel {
                        s.timeline.renaming = None;
                    }
                    cancel
                }),
        );
    }
    let (eye, eye_help) = match track.hidden {
        true => (&icons::EYE_OFF, "Show track"),
        false => (&icons::EYE, "Hide track"),
    };
    let (sound, sound_help) = match track.muted {
        true => (&icons::SILENT, "Unmute track"),
        false => (&icons::SOUND, "Mute track"),
    };
    let lock = (
        &icons::LOCK,
        if track.locked {
            "Unlock track"
        } else {
            "Lock track"
        },
    );
    let color = project_color(s.history.project(), track, k);
    base.child(
        el().absolute(3., height / 2. - 9.)
            .size(3., 18.)
            .radius(1.5)
            .fill(color),
    )
    .on_drag({
        let id = id.clone();
        move |s: &mut Studio, d: &mut Drag, tx: &mut Tx| reorder(s, d, tx, &id)
    })
    .on_secondary_press({
        let track = track.clone();
        move |_: &mut Studio, press, tx: &mut Tx| track_menu(&track, press, tx)
    })
    .child(
        text(track.name.clone())
            .grow(1.0)
            .min_w(0.0)
            .truncate()
            .font(k.ty.ui_compact)
            .color(if track.hidden {
                k.c.text_muted
            } else {
                k.c.text_base
            }),
    )
    .child({
        let b = track_button(id, "lock", lock, |t| t.locked ^= true, k).checked(track.locked);
        if track.locked { b.fill(k.c.pressed) } else { b }
    })
    .child(track_button(
        id,
        "hide",
        (eye, eye_help),
        |t| t.hidden ^= true,
        k,
    ))
    .child(track_button(
        id,
        "mute",
        (sound, sound_help),
        |t| t.muted ^= true,
        k,
    ))
}

fn track_button(
    id: &str,
    name: &str,
    (glyph, help): (&'static Icon, &'static str),
    change: fn(&mut Track),
    k: &Kit,
) -> El {
    let key = format!("{name}-{id}");
    let id = id.to_owned();
    IconButton::new(glyph)
        .variant(IconButtonVariant::Ghost)
        .side(22.0)
        .help(help)
        .on_press(move |s: &mut Studio| s.set_track(&id, help, change))
        .build(k)
        .key(key)
}

fn track_menu(track: &Track, at: rune::PointerPress, tx: &mut Tx) {
    let locked = track.locked;
    let lock = if locked { "Unlock" } else { "Lock" };
    let menu = PopupMenu::new()
        .item(PopupItem::new("rename", "Rename"))
        .item(PopupItem::new("lock", lock))
        .separator()
        .item(PopupItem::new("add", "Add track"))
        .item(PopupItem::new("remove", "Delete track and its clips").enabled(!locked));
    let id = track.id.clone();
    tx.popup_menu(menu, at, move |s: &mut Studio, picked, tx| match picked {
        Some("rename") => s.start_renaming_track(&id),
        Some("lock") => {
            let label = if locked { "Unlock track" } else { "Lock track" };
            s.set_track(&id, label, |t| t.locked ^= true);
        }
        Some("add") => s.add_track(),
        Some("remove") => {
            let n = s.history.project().on_track(&id).count();
            if n == 0 {
                return s.remove_track(&id);
            }
            let confirm = PopupMenu::new()
                .item(PopupItem::new("cancel", "Cancel"))
                .item(PopupItem::new(
                    "delete",
                    format!("Delete track and {n} clips"),
                ));
            tx.popup_menu(
                confirm,
                format!("track-{id}"),
                move |s: &mut Studio, p, _| {
                    if p == Some("delete") {
                        s.remove_track(&id)
                    }
                },
            );
        }
        _ => {}
    });
}

fn reorder(s: &mut Studio, d: &mut Drag, tx: &mut Tx, id: &str) {
    let p = s.history.project().clone();
    let Some(from) = p.track_index(id) else {
        return;
    };
    if p.is_locked(id) || s.chat.is_working() {
        return;
    }
    let change = |to| emotion_project::Edit::MoveTrack {
        track: id.into(),
        to,
    };
    match d.phase {
        Phase::Down => {
            s.timeline.reordering = Some((id.into(), from));
        }
        Phase::Move => {
            let Some((_, previous)) = &s.timeline.reordering else {
                return;
            };
            let c = s.timeline.camera();
            let dy = d.y + c.y(p.tracks.len() - 1 - from);
            let past = dy.min(0.) + (dy - c.size[1]).max(0.);
            if past != 0. {
                s.timeline.pan(0., -past.clamp(-50., 50.) / 4.);
                tx.drag_repeat_after(std::time::Duration::from_millis(16));
            }
            let to = s
                .timeline
                .track_at(dy.clamp(0., c.size[1] - 1.), &p)
                .unwrap_or(0);
            if to != *previous {
                s.timeline.reordering = Some((id.into(), to));
                let mut draft = (*p).clone();
                if draft.apply(change(to)).is_ok() {
                    s.try_out(std::sync::Arc::new(draft));
                }
            }
        }
        Phase::Up => {
            if let Some((_, to)) = s.timeline.reordering.take() {
                if d.cancelled() || from == to {
                    s.try_out(p);
                } else {
                    s.edit("Move track", [change(to)]);
                }
            }
        }
    }
}
fn project_color(p: &Project, t: &Track, k: &Kit) -> Color {
    use emotion_project::Content;
    match p.on_track(&t.id).next().map(|c| &c.content) {
        Some(Content::Text { .. } | Content::FrameCounter { .. }) => Color::srgb(0xeea957),
        Some(Content::Image { .. } | Content::Video { .. }) => Color::srgb(0x65aeed),
        Some(Content::Audio { .. }) => k.c.icon_accent,
        Some(_) => Color::srgb(0xad95e4),
        None => k.c.border_strong,
    }
}
