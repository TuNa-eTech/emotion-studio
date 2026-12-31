//! Video templates: the saved ones, one of them closely, the review of a new one and the form
//! for new videos.

mod form;
mod review;

pub(super) use review::waiting;

use emotion_library::templates::Summary;
use emotion_project::template::Problem;
use rune::image::Pixels;
use rune::{Color, El, PopupItem, PopupMenu, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, TextInput};

use super::page::{grid, heading, muted, nothing, small, tile, title};
use super::{brand, card, icons};
use crate::studio::Studio;
use crate::templates::{View, takes};

const SIDE: f32 = 22.0;
const WIDEST: f32 = 980.0;

pub fn view(s: &Studio, width: f32, k: &Kit) -> El {
    let room = (width - 2.0 * SIDE).min(WIDEST);
    let t = &s.templates;
    match (t.view, &t.review, &t.form, &t.details) {
        (View::Review, Some(review), _, _) => review::view(s, review, width, room, k),
        (View::Form, _, Some(form), _) => form::view(s, form, width, room, k),
        (View::Details, _, _, Some(_)) => details(s, width, room, k),
        (View::Trash, ..) => trash(s, width, room, k),
        _ => list(s, width, room, k),
    }
}

/// A screen of the page. Its head with the main button stays while the rest scrolls.
fn screen(
    s: &Studio,
    key: &'static str,
    head: Vec<El>,
    parts: Vec<El>,
    (width, room): (f32, f32),
    k: &Kit,
) -> El {
    let t = &s.templates;
    let note = t.error.as_ref().map(|e| (e, true));
    let note = note.or(t.notice.as_ref().map(|n| (n, false)));
    let note = note.map(|(words, bad)| {
        let line = muted(words.clone(), k).grow(1.0).min_w(0.0);
        row()
            .key("template-note")
            .role(if bad { "alert" } else { "status" })
            .w_full()
            .gap(8.0)
            .center_y()
            .child(if bad { line.color(k.c.danger.fg) } else { line })
            .child(quiet("template-dismiss", "Dismiss", k, |s, _| {
                s.templates.error = None;
                s.templates.notice = None;
            }))
    });
    card("page", k)
        .label("Video templates")
        .w(width)
        .h_full()
        .px((width - room) / 2.0)
        .pt(18.0)
        .gap(12.0)
        .child(row().w_full().gap(8.0).center_y().children(head))
        .child(el().w_full().h(1.0).fill(k.c.border_muted).a11y_hidden())
        .children(note)
        .child(
            col()
                .key(format!("templates-{key}"))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .pb(24.0)
                .gap(20.0)
                .scroll(ScrollSpec::default())
                .children(parts),
        )
}

fn name(words: impl Into<String>, k: &Kit) -> El {
    text(words.into())
        .font(title(k))
        .color(k.c.text_base)
        .truncate()
        .grow(1.0)
        .min_w(0.0)
}

fn back(k: &Kit) -> El {
    Button::new("Back")
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .icon(&icons::LEFT)
        .on_press(|s: &mut Studio, _: &mut Tx| {
            s.templates_back();
        })
        .build(k)
        .key("template-back")
}

fn action(
    key: impl Into<String>,
    words: impl Into<String>,
    k: &Kit,
    press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    Button::new(words.into())
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Large)
        .on_press(press)
        .build(k)
        .key(key.into())
}

fn quiet(
    key: impl Into<String>,
    words: impl Into<String>,
    k: &Kit,
    press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    Button::new(words.into())
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .on_press(press)
        .build(k)
        .key(key.into())
}

fn primary(
    key: impl Into<String>,
    words: impl Into<String>,
    enabled: bool,
    k: &Kit,
    press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let button = Button::new(words.into()).control_size(ControlSize::Large);
    brand::accent(button, k)
        .disabled(!enabled)
        .on_press(press)
        .build(k)
        .key(key.into())
}

/// A field with its name above it.
fn field(
    key: impl Into<String>,
    label: &str,
    hint: &str,
    value: &rune::TextEdit,
    k: &Kit,
    edit: impl Fn(&mut Studio) -> Option<&mut rune::TextEdit> + 'static,
) -> El {
    let key = key.into();
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(small(label, k))
        .child(
            TextInput::new(value)
                .width(None)
                .label(label.to_owned())
                .placeholder(hint.to_owned())
                .on_edit_opt(edit)
                .build(k)
                .key(key)
                .fill(k.c.page)
                .radius(7.0)
                .border(1.0, k.c.border_base),
        )
}

/// What a check says about one thing. What stops the work is red.
fn problem(p: &Problem, k: &Kit) -> El {
    let stops = p.code.stops();
    let color = if stops { k.c.danger.fg } else { k.c.text_muted };
    let glyph = if stops { &icons::FAILED } else { &icons::EYE };
    row()
        .w_full()
        .gap(6.0)
        .items_start()
        .child(icon(glyph, 14.0).color(color).a11y_hidden())
        .child(
            muted(capital(&p.words), k)
                .color(color)
                .grow(1.0)
                .min_w(0.0),
        )
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}

/// The old video, whole in a box of its own ground.
fn sample(picture: Option<&Pixels>, frame: [u32; 2], [w, h]: [f32; 2], k: &Kit) -> El {
    let by = (w / frame[0].max(1) as f32).min(h / frame[1].max(1) as f32);
    let shown = picture.map(|p| {
        el().size(frame[0] as f32 * by, frame[1] as f32 * by)
            .pixels(p)
            .a11y_hidden()
    });
    let shown = shown.unwrap_or_else(|| icon(&icons::TEMPLATE, 20.0).color(k.c.icon_faint));
    col()
        .w(w)
        .h(h)
        .center()
        .clip_rounded(8.0)
        .fill(Color::srgb(0x15171c))
        .child(shown)
}

fn facts(t: &Summary) -> String {
    let slots = t.slots.len();
    let length = match t.follows {
        true => format!("about {:.0} s", t.seconds),
        false => format!("{:.0} s", t.seconds),
    };
    format!("{} · {length} · {slots} to fill", t.size.name())
}

// The saved ones

fn list(s: &Studio, width: f32, room: f32, k: &Kit) -> El {
    let t = &s.templates;
    let all: Vec<&Summary> = t.catalog.templates.iter().filter(|t| !t.trashed).collect();
    let trashed = t.catalog.templates.len() - all.len();
    let mut head = vec![
        icon(&icons::TEMPLATE, 26.0)
            .color(k.c.icon_accent)
            .a11y_hidden(),
        name("Video templates", k),
    ];
    if trashed > 0 {
        head.push(quiet(
            "template-trash",
            format!("Trash ({trashed})"),
            k,
            |s, _| {
                s.templates.view = View::Trash;
            },
        ));
    }
    let open = !s.history.project().clips.is_empty();
    head.push(
        primary("template-new", "Save open video", open, k, |s, _| {
            s.template_from_project();
        })
        .help(match open {
            true => "Make a template of the video in the editor",
            false => "The video in the editor is empty",
        }),
    );
    let mut parts = vec![muted(
        "Save a finished video once, then make the next one by putting in new footage and words.",
        k,
    )];
    parts.extend(t.review.as_ref().map(|r| unsaved(r, k)));
    if all.is_empty() {
        parts.push(nothing(
            &icons::TEMPLATE,
            "No video templates yet",
            "Open a video you like and press Save open video. You choose what stays and what changes.",
            k,
        ));
    } else {
        parts.push(grid(room, 210.0, all.len(), |i, w| one(s, all[i], w, k)));
    }
    if t.catalog.newer > 0 {
        parts.push(small(
            format!(
                "{} more need a newer Emotion Studio. They are kept as they are.",
                t.catalog.newer
            ),
            k,
        ));
    }
    screen(s, "list", head, parts, (width, room), k)
}

/// A template that is not saved yet.
fn unsaved(review: &crate::templates::review::Review, k: &Kit) -> El {
    let from = match review.agent {
        true => "Your agent prepared this template. Look at it before it is saved.",
        false => "This template is not saved yet.",
    };
    tile(k)
        .key("template-unsaved")
        .w_full()
        .padding(12.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(review.name.text.clone())
                                .font(k.ty.ui_medium)
                                .color(k.c.text_base)
                                .truncate(),
                        )
                        .child(small(from, k).wrap()),
                )
                .child(quiet("template-discard", "Discard", k, |s, _| {
                    s.drop_review()
                }))
                .child(primary("template-continue", "Review", true, k, |s, _| {
                    s.show_review();
                })),
        )
}

fn first(s: &Studio, t: &Summary) -> Option<Pixels> {
    let pictures = s.templates.pictures.iter();
    let mut own = pictures.filter(|((id, revision, _), _)| *id == t.id && *revision == t.revision);
    own.next().map(|(_, pixels)| pixels.clone())
}

fn one(s: &Studio, t: &Summary, width: f32, k: &Kit) -> El {
    let (id, menu_id) = (t.id.clone(), t.id.clone());
    let more = format!("template-more-{}", t.id);
    let picture = first(s, t);
    tile(k)
        .key(format!("template-{}", t.id))
        .role("group")
        .label(t.name.clone())
        .w(width)
        .padding(10.0)
        .gap(8.0)
        .child(sample(
            picture.as_ref(),
            t.size.pixels(),
            [width - 20.0, ((width - 20.0) * 0.62).round()],
            k,
        ))
        .child(
            row()
                .w_full()
                .gap(4.0)
                .center_y()
                .child(
                    text(t.name.clone())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0)
                        .help(match t.about.is_empty() {
                            true => t.name.clone(),
                            false => t.about.clone(),
                        }),
                )
                .child(
                    IconButton::new(&icons::MORE)
                        .variant(IconButtonVariant::Ghost)
                        .side(26.0)
                        .help("Details and trash")
                        .on_press({
                            let more = more.clone();
                            move |_: &mut Studio, tx: &mut Tx| more_menu(&menu_id, &more, tx)
                        })
                        .build(k)
                        .key(more),
                ),
        )
        .child(small(facts(t), k).truncate())
        .child(
            action(format!("template-use-{id}"), "New video", k, move |s, _| {
                s.use_template(&id);
            })
            .w_full(),
        )
}

fn more_menu(id: &str, at: &str, tx: &mut Tx) {
    let id = id.to_owned();
    let menu = PopupMenu::new()
        .item(PopupItem::new("details", "Name and versions"))
        .separator()
        .item(PopupItem::new("trash", "Move to trash"));
    tx.popup_menu(
        menu,
        at.to_owned(),
        move |s: &mut Studio, picked, _| match picked {
            Some("details") => s.open_template(&id),
            Some("trash") => s.trash_template(&id, true),
            _ => {}
        },
    );
}

fn trash(s: &Studio, width: f32, room: f32, k: &Kit) -> El {
    let gone = s.templates.catalog.templates.iter().filter(|t| t.trashed);
    let mut parts: Vec<El> = gone
        .map(|t| {
            let id = t.id.clone();
            row()
                .key(format!("trashed-{id}"))
                .w_full()
                .gap(10.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(t.name.clone())
                                .font(k.ty.ui_medium)
                                .color(k.c.text_base)
                                .truncate(),
                        )
                        .child(small(facts(t), k)),
                )
                .child(action(
                    format!("restore-{id}"),
                    "Restore",
                    k,
                    move |s, _| {
                        s.trash_template(&id, false);
                    },
                ))
        })
        .collect();
    if parts.is_empty() {
        parts.push(muted("The trash is empty.", k));
    } else {
        parts.insert(
            0,
            muted("Videos made from these templates are not affected.", k),
        );
    }
    let head = vec![back(k), name("Trash", k)];
    screen(s, "trash", head, parts, (width, room), k)
}

// One of them

fn details(s: &Studio, width: f32, room: f32, k: &Kit) -> El {
    let Some(d) = &s.templates.details else {
        return el();
    };
    let (use_id, trash_id) = (d.summary.id.clone(), d.summary.id.clone());
    let head = vec![
        back(k),
        name(d.summary.name.clone(), k),
        quiet("template-delete", "Move to trash", k, move |s, _| {
            s.trash_template(&trash_id, true);
        }),
        primary("template-use", "New video", true, k, move |s, _| {
            s.use_template(&use_id);
        }),
    ];
    let names = col()
        .w_full()
        .gap(10.0)
        .child(field(
            "template-name",
            "Name",
            "What kind of video it makes",
            &d.name,
            k,
            |s| s.templates.details.as_mut().map(|d| &mut d.name),
        ))
        .child(field(
            "template-about",
            "Note",
            "When to use it",
            &d.about,
            k,
            |s| s.templates.details.as_mut().map(|d| &mut d.about),
        ))
        .children(d.is_renamed().then(|| {
            row().child(primary("template-rename", "Save name", true, k, |s, _| {
                s.rename_template();
            }))
        }));
    let template = &d.version.template;
    let slots = template.slots.iter().map(|slot| {
        let key = (d.summary.id.clone(), d.version.revision, slot.id.clone());
        row()
            .w_full()
            .gap(12.0)
            .center_y()
            .child(sample(
                s.templates.pictures.get(&key),
                template.size.pixels(),
                [84.0, 60.0],
                k,
            ))
            .child(about_slot(&slot.name, &slot.hint, takes(template, slot), k))
    });
    let slots = col()
        .w_full()
        .gap(10.0)
        .child(heading("What it asks for", k))
        .children(slots.collect::<Vec<_>>());
    let last = d.summary.revision;
    let versions = (1..=last).rev().map(|n| {
        let line = row()
            .key(format!("version-{n}"))
            .w_full()
            .h(36.0)
            .gap(10.0)
            .center_y()
            .child(
                text(format!("Version {n}"))
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .grow(1.0),
            );
        match n == last {
            true => line.child(small("In use", k)),
            false => line.child(action(
                format!("use-version-{n}"),
                "Use this version",
                k,
                move |s, _| s.restore_template(n),
            )),
        }
    });
    let versions = col()
        .w_full()
        .gap(4.0)
        .child(heading("Versions", k))
        .child(muted(
            "To add a version, open a video, save it as a template and choose this one.",
            k,
        ))
        .children(versions.collect::<Vec<_>>());
    let mut parts = vec![names, slots];
    if !d.version.made_with.is_empty() {
        parts.push(muted(made_with(&d.version.made_with), k));
    }
    parts.push(versions);
    screen(s, "details", head, parts, (width, room), k)
}

fn about_slot(name: &str, hint: &str, takes: String, k: &Kit) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(name.to_owned())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .wrap(),
        )
        .children((!hint.is_empty()).then(|| muted(hint.to_owned(), k)))
        .child(small(capital(&takes), k).wrap())
}

fn made_with(names: &[String]) -> String {
    format!(
        "The old video used {}. New videos are not linked to it. Pin it in the new project if you \
         want agents to follow it.",
        names.join(" and ")
    )
}
