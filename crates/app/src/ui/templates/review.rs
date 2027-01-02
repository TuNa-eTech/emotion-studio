//! The review of a new template: what will be asked for, what stays and what the try found.

use emotion_project::template::{Follow, Kind, Length, Role, clock};
use rune::{El, PopupItem, PopupMenu, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Spinner};

use super::{about_slot, action, back, field, name, primary, problem, quiet, sample, screen};
use crate::studio::Studio;
use crate::templates::review::{Review, Row};
use crate::templates::takes;
use crate::ui::icons;
use crate::ui::page::{GAP, heading, muted, small, tile};

pub(super) fn view(s: &Studio, r: &Review, width: f32, room: f32, k: &Kit) -> El {
    let current = s.review_is_current();
    let mut head = vec![
        back(k),
        name("Save as video template", k),
        quiet("review-discard", "Discard", k, |s, _| s.drop_review()),
    ];
    head.push(match current {
        true => primary(
            "review-save",
            match (&r.update, r.saving) {
                (_, true) => "Saving…".to_owned(),
                (Some((_, n)), _) => format!("Save version {}", n + 1),
                (None, _) => "Save template".into(),
            },
            r.can_save(),
            k,
            |s, _| s.save_template(),
        ),
        false => primary("review-again", "Check again", true, k, |s, _| {
            s.check_again()
        }),
    });
    if r.reading {
        let wait = row()
            .gap(10.0)
            .center_y()
            .child(Spinner::new().build(k))
            .child(muted("Looking at the parts of this video…", k));
        return screen(s, "review", head, vec![wait], (width, room), k);
    }
    let mut parts = Vec::new();
    if !current {
        parts.push(
            muted(crate::templates::review::CHANGED, k)
                .role("alert")
                .color(k.c.danger.fg),
        );
    }
    parts.push(names(s, r, k));
    parts.push(result(r, k));
    parts.push(slots(r, room, k));
    let of = |role: Role| {
        let rows = r.rows.iter().enumerate();
        rows.filter(move |(_, row)| row.role == role)
    };
    for (role, title, hint) in [
        (
            Role::Keep,
            "Stays in every video",
            "Copied into the template as it is.",
        ),
        (
            Role::Remake,
            "Made again for each video",
            "Not copied, because it only fits the old footage. An agent sees a sample of its look.",
        ),
    ] {
        let rows: Vec<El> = of(role).map(|(i, row)| part(r, i, row, k)).collect();
        if !rows.is_empty() {
            parts.push(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(heading(title, k))
                    .child(muted(hint, k))
                    .children(rows),
            );
        }
    }
    screen(s, "review", head, parts, (width, room), k)
}

fn names(s: &Studio, r: &Review, k: &Kit) -> El {
    let update = r.update.as_ref();
    let old = update.and_then(|(id, _)| {
        let mut all = s.templates.catalog.templates.iter();
        all.find(|t| &t.id == id)
    });
    let save_as = match old {
        Some(old) => format!("New version of “{}”", old.name),
        None => "New template".into(),
    };
    let length = match &r.length {
        Length::Fixed => "Always the same length".to_owned(),
        Length::Follows(id) => {
            let slot = r.rows.iter().find(|row| &row.slot == id);
            let slot = slot.map(|row| row.name.text.trim()).unwrap_or_default();
            format!("As long as “{slot}”")
        }
    };
    let menu =
        |key: &'static str, label: &'static str, words: String, press: fn(&mut Studio, &mut Tx)| {
            col()
                .gap(4.0)
                .min_w(0.0)
                .child(small(label, k))
                .child(choice(key, words, k, press))
        };
    col()
        .w_full()
        .gap(10.0)
        .child(field(
            "review-name",
            "Name",
            "What kind of video it makes",
            &r.name,
            k,
            |s| s.templates.review.as_mut().map(|r| &mut r.name),
        ))
        .child(field(
            "review-about",
            "Note",
            "When to use it, for you and your agent",
            &r.about,
            k,
            |s| s.templates.review.as_mut().map(|r| &mut r.about),
        ))
        .child(
            row()
                .w_full()
                .gap(GAP)
                .child(menu(
                    "review-length",
                    "Length of new videos",
                    length,
                    length_menu,
                ))
                .child(menu("review-update", "Save as", save_as, update_menu)),
        )
}

/// A button with the chosen words that opens a menu.
fn choice(
    key: impl Into<String>,
    words: String,
    k: &Kit,
    press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    Button::new(words.clone())
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Large)
        .trailing(icon(&icons::SMALL_DOWN, 10.0).color(k.c.text_muted))
        .label_with(move |font, color| {
            text(words)
                .font(font)
                .color(color)
                .min_w(0.0)
                .shrink()
                .truncate_middle()
        })
        .on_press(press)
        .build(k)
        .key(key.into())
        .max_w(320.0)
}

fn length_menu(s: &mut Studio, tx: &mut Tx) {
    let Some(r) = &s.templates.review else {
        return;
    };
    let mut menu = PopupMenu::new()
        .item(PopupItem::new("fixed", "Always the same length").checked(r.length == Length::Fixed));
    let mut ids = Vec::new();
    for i in r.slots() {
        let row = &r.rows[i];
        let alone = r
            .rows
            .iter()
            .filter(|o| o.role == Role::Replace && o.slot == row.slot);
        if row.takes() == Some(Kind::Words) || alone.count() > 1 || row.optional {
            continue;
        }
        let name = row.name.text.trim();
        menu = menu.item(
            PopupItem::new(ids.len().to_string(), format!("As long as “{name}”"))
                .checked(r.length == Length::Follows(row.slot.clone())),
        );
        ids.push(row.slot.clone());
    }
    tx.popup_menu(menu, "review-length", move |s: &mut Studio, picked, _| {
        let Some(r) = &mut s.templates.review else {
            return;
        };
        match picked {
            Some("fixed") => r.length = Length::Fixed,
            Some(n) => {
                if let Some(id) = n.parse::<usize>().ok().and_then(|n| ids.get(n)) {
                    r.length = Length::Follows(id.clone());
                    for row in r.rows.iter_mut().filter(|row| &row.slot == id) {
                        row.follow = Follow::Stretch;
                    }
                }
            }
            None => {}
        }
    });
}

fn update_menu(s: &mut Studio, tx: &mut Tx) {
    let Some(r) = &s.templates.review else {
        return;
    };
    let mut menu =
        PopupMenu::new().item(PopupItem::new("new", "New template").checked(r.update.is_none()));
    let all: Vec<_> = s
        .templates
        .catalog
        .templates
        .iter()
        .filter(|t| !t.trashed)
        .map(|t| (t.id.clone(), t.revision, t.name.clone(), t.about.clone()))
        .collect();
    if !all.is_empty() {
        menu = menu.separator();
    }
    for (i, (id, _, name, _)) in all.iter().enumerate() {
        let on = r.update.as_ref().is_some_and(|(old, _)| old == id);
        menu = menu
            .item(PopupItem::new(i.to_string(), format!("New version of “{name}”")).checked(on));
    }
    tx.popup_menu(menu, "review-update", move |s: &mut Studio, picked, _| {
        let Some(r) = &mut s.templates.review else {
            return;
        };
        match picked {
            Some("new") => r.update = None,
            Some(n) => {
                if let Some((id, revision, name, about)) =
                    n.parse::<usize>().ok().and_then(|n| all.get(n))
                {
                    r.update = Some((id.clone(), *revision));
                    r.name = rune::TextEdit::new(name.clone());
                    if r.about.text.trim().is_empty() {
                        r.about = rune::TextEdit::new(about.clone());
                    }
                }
            }
            None => {}
        }
    });
}

/// What the check found that belongs to no slot.
fn result(r: &Review, k: &Kit) -> El {
    let area = tile(k)
        .key("review-result")
        .role("status")
        .w_full()
        .padding(12.0)
        .gap(6.0);
    let Some(report) = r.report().filter(|_| r.is_checked()) else {
        return area.child(
            row()
                .gap(10.0)
                .center_y()
                .child(Spinner::new().build(k))
                .child(muted("Putting the old footage back to try it…", k)),
        );
    };
    let own = |at: &str| r.rows.iter().any(|row| row.slot == at || row.item.id == at);
    let others: Vec<El> = report
        .problems
        .iter()
        .filter(|p| !own(&p.at))
        .map(|p| {
            let mut p = p.clone();
            if !p.at.is_empty() {
                p.words = format!("{}: {}", p.at, p.words);
            }
            problem(&p, k)
        })
        .collect();
    let stops = report.stops();
    let (glyph, color, words) = match (stops, report.problems.is_empty()) {
        (true, _) => (
            &icons::FAILED,
            k.c.danger.fg,
            "This cannot be saved yet. See what is marked in red.",
        ),
        (false, true) => (
            &icons::CHECK,
            k.c.icon_accent,
            "Tried it with the old footage: the result is the same video.",
        ),
        (false, false) => (
            &icons::EYE,
            k.c.text_muted,
            "It works. Some things come out a little different.",
        ),
    };
    area.child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(icon(glyph, 16.0).color(color).a11y_hidden())
            .child(muted(words, k).grow(1.0).min_w(0.0).color(k.c.text_base)),
    )
    .children(others)
}

fn slots(r: &Review, room: f32, k: &Kit) -> El {
    let rows = r.slots().into_iter().map(|i| slot(r, i, room, k));
    let rows: Vec<El> = rows.collect();
    let none = rows
        .is_empty()
        .then(|| muted("Nothing yet. Set at least one part below to Replace.", k));
    col()
        .w_full()
        .gap(10.0)
        .child(heading("Asked for in every new video", k))
        .children(none)
        .children(rows)
}

fn slot(r: &Review, index: usize, room: f32, k: &Kit) -> El {
    let row_ = &r.rows[index];
    let same = r
        .rows
        .iter()
        .filter(|o| o.role == Role::Replace && o.slot == row_.slot);
    let ids: Vec<&str> = same.clone().map(|o| o.item.id.as_str()).collect();
    let problems = r.report().filter(|_| r.is_checked());
    let problems = problems.into_iter().flat_map(|report| &report.problems);
    let problems = problems.filter(|p| p.at == row_.slot || ids.contains(&p.at.as_str()));
    let saved = r.template().and_then(|t| Some((t, t.slot(&row_.slot)?)));
    let facts = match saved {
        Some((template, slot)) => takes(template, slot),
        None => row_.item.name.clone(),
    };
    let size = r.size();
    let narrow = room < 560.0;
    let fields = [
        field(
            format!("slot-name-{index}"),
            "What to supply",
            "Product shot",
            &row_.name,
            k,
            move |s| edit(s, index).map(|r| &mut r.name),
        ),
        field(
            format!("slot-hint-{index}"),
            "Hint",
            "What makes it work here",
            &row_.hint,
            k,
            move |s| edit(s, index).map(|r| &mut r.hint),
        ),
    ];
    let fields = match narrow {
        true => col().w_full().gap(8.0).children(fields),
        false => row().w_full().gap(10.0).children(fields),
    };
    tile(k)
        .key(format!("slot-{index}"))
        .role("group")
        .label(row_.name.text.clone())
        .w_full()
        .padding(12.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_start()
                .child(sample(r.picture(row_), size, [104.0, 84.0], k))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(8.0)
                        .child(fields)
                        .child(
                            row()
                                .w_full()
                                .gap(8.0)
                                .center_y()
                                .child(
                                    small(format!("Was {} · {facts}", row_.item.name), k)
                                        .wrap()
                                        .grow(1.0)
                                        .min_w(0.0),
                                )
                                .child(choice(
                                    format!("role-{index}"),
                                    match row_.optional {
                                        true => "Replace, optional".into(),
                                        false => "Replace".into(),
                                    },
                                    k,
                                    move |s, tx| role_menu(s, index, tx),
                                )),
                        )
                        .children(problems.map(|p| problem(p, k)).collect::<Vec<_>>()),
                ),
        )
}

fn edit(s: &mut Studio, index: usize) -> Option<&mut Row> {
    s.templates.review.as_mut()?.rows.get_mut(index)
}

fn part(r: &Review, index: usize, row_: &Row, k: &Kit) -> El {
    let fps = r.fps();
    let when = format!(
        "{}–{}{}",
        clock(row_.item.start, fps),
        clock(row_.item.end(), fps),
        match row_.item.elsewhere {
            0 => String::new(),
            1 => " · in 1 other project".into(),
            n => format!(" · in {n} other projects"),
        }
    );
    let follow = (row_.role == Role::Keep && r.length != Length::Fixed).then(|| {
        let words = match row_.follow {
            Follow::Start => "Stays at the start",
            Follow::End => "Moves with the end",
            Follow::Stretch => "Gets longer",
        };
        choice(format!("follow-{index}"), words.into(), k, move |s, tx| {
            follow_menu(s, index, tx);
        })
    });
    let role = match row_.role {
        Role::Keep => "Keep",
        Role::Replace => "Replace",
        Role::Remake => "Make again",
    };
    let problems = r.report().filter(|_| r.is_checked());
    let problems = problems.into_iter().flat_map(|report| &report.problems);
    let problems = problems.filter(|p| p.at == row_.item.id);
    col()
        .key(format!("part-{index}"))
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .min_h(44.0)
                .gap(8.0)
                .center_y()
                .child(about_slot(&row_.item.name, "", when, k))
                .children(follow)
                .child(choice(
                    format!("role-{index}"),
                    role.into(),
                    k,
                    move |s, tx| role_menu(s, index, tx),
                )),
        )
        .children(problems.map(|p| problem(p, k)).collect::<Vec<_>>())
}

fn role_menu(s: &mut Studio, index: usize, tx: &mut Tx) {
    let Some(r) = &s.templates.review else {
        return;
    };
    let Some(row) = r.rows.get(index) else {
        return;
    };
    let is = |role| row.role == role;
    let mut menu = PopupMenu::new()
        .item(PopupItem::new("keep", "Keep in every video").checked(is(Role::Keep)))
        .item(
            PopupItem::new("replace", "Replace in every video")
                .checked(is(Role::Replace) && !row.optional)
                .enabled(row.takes().is_some()),
        )
        .item(
            PopupItem::new("optional", "Replace, can stay empty")
                .checked(is(Role::Replace) && row.optional)
                .enabled(row.takes().is_some()),
        )
        .item(PopupItem::new("remake", "Make again for each video").checked(is(Role::Remake)));
    let others: Vec<usize> = r
        .slots()
        .into_iter()
        .filter(|&i| i != index && r.rows[i].takes() == row.takes() && row.takes().is_some())
        .collect();
    if !others.is_empty() {
        menu = menu.separator();
    }
    for &i in &others {
        let other = &r.rows[i];
        menu = menu.item(
            PopupItem::new(
                i.to_string(),
                format!("Same as “{}”", other.name.text.trim()),
            )
            .checked(is(Role::Replace) && row.slot == other.slot),
        );
    }
    tx.popup_menu(
        menu,
        format!("role-{index}"),
        move |s: &mut Studio, picked, tx| {
            let Some(r) = &mut s.templates.review else {
                return;
            };
            let role = match picked {
                Some("keep") => Role::Keep,
                Some("replace" | "optional") => Role::Replace,
                Some("remake") => Role::Remake,
                Some(other) => {
                    if let Ok(other) = other.parse() {
                        r.share(index, other);
                    }
                    return;
                }
                None => return,
            };
            let was = r.rows.get(index).map(|r| r.role);
            if was != Some(role) {
                r.set_role(index, role);
            }
            if let Some(row) = r.rows.get_mut(index) {
                row.optional = picked == Some("optional");
                if role == Role::Replace && row.name.text.trim().is_empty() {
                    tx.focus(format!("slot-name-{index}"), false);
                }
            }
        },
    );
}

fn follow_menu(s: &mut Studio, index: usize, tx: &mut Tx) {
    let Some(now) = s
        .templates
        .review
        .as_ref()
        .and_then(|r| Some(r.rows.get(index)?.follow))
    else {
        return;
    };
    let ways = [
        ("start", "Stays at the start", Follow::Start),
        ("end", "Moves with the end", Follow::End),
        ("stretch", "Gets longer with the video", Follow::Stretch),
    ];
    let menu = PopupMenu::new()
        .items(ways.map(|(id, words, way)| PopupItem::new(id, words).checked(way == now)));
    tx.popup_menu(
        menu,
        format!("follow-{index}"),
        move |s: &mut Studio, picked, _| {
            let way = ways.iter().find(|(id, ..)| Some(*id) == picked);
            if let (Some((_, _, way)), Some(row)) = (way, edit(s, index)) {
                row.follow = *way;
            }
        },
    );
}

/// Above the message field: an agent's proposal nobody has looked at.
pub fn waiting(s: &Studio, k: &Kit) -> Option<El> {
    let review = s.templates.waits()?;
    if review.project != s.projects.open {
        return None;
    }
    Some(
        row()
            .key("template-waits")
            .role("status")
            .w_full()
            .px(14.0)
            .py(6.0)
            .gap(8.0)
            .center_y()
            .child(
                icon(&icons::TEMPLATE, 16.0)
                    .color(k.c.icon_accent)
                    .a11y_hidden(),
            )
            .child(
                small(
                    format!("Template “{}” is ready to review", review.name.text),
                    k,
                )
                .wrap()
                .grow(1.0)
                .min_w(0.0),
            )
            .child(
                action("review-template", "Review", k, |s, _| s.show_review())
                    .help("Look at it before it is saved"),
            ),
    )
}
