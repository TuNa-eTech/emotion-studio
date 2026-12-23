use super::{action, detail, key, scroll, section, small};
use crate::{chat_picker::Section, dna_editor::rule_text, studio::Studio};
use rune::{El, Key, Tx, row};
use rune_kit::{Button, ButtonVariant, Checkbox, ControlSize, Kit, TextInput};

pub(super) fn review(s: &Studio, k: &Kit) -> El {
    let e = &s.dna_editor;
    let mut list = scroll();
    let mut valid = false;
    if let Some(p) = &e.selected {
        list = list
            .child(detail(format!("{} · v{}", p.name, p.revision), k))
            .child(
                small(
                    format!(
                        "Project · {} · {:.1} seconds",
                        s.history.project().size.name(),
                        f64::from(s.history.project().duration)
                            / f64::from(s.history.project().fps.max(1))
                    ),
                    k,
                )
                .wrap(),
            )
            .child(
                TextInput::new(&e.labels)
                    .label("Context overrides")
                    .placeholder("language=ja, dish=sauce")
                    .width(None)
                    .on_edit(|s: &mut Studio| &mut s.dna_editor.labels)
                    .on_key(|s: &mut Studio, event, t: &mut Tx| {
                        if event.key == Key::Escape && !s.dna_editor.labels.is_composing() {
                            s.discard_dna_draft(t);
                            return true;
                        }
                        false
                    })
                    .build(k)
                    .key("dna-context"),
            );
    }
    match s.review_dna() {
        Err(error) => list = list.child(detail(error, k)),
        Ok(report) => {
            match report.snapshot() {
                Ok(_) => valid = true,
                Err(e) => list = list.child(detail(e, k)),
            }
            for conflict in report.conflicts {
                list = list.child(detail(conflict, k));
            }
            list = list.child(small("What will be sent", k));
            if !report.language.is_empty() {
                list = list.child(detail(format!("Output language: {}", report.language), k));
            }
            for rule in report.rules.iter().chain(&report.omitted) {
                let id = rule.id.clone();
                let enabled = !e.excluded.contains(&id);
                list = list.child(
                    Checkbox::new(enabled)
                        .label(rule_text(rule))
                        .wrap_anywhere()
                        .on_toggle(move |s: &mut Studio| {
                            if !s.dna_editor.excluded.remove(&id) {
                                s.dna_editor.excluded.insert(id.clone());
                            }
                        })
                        .build(k)
                        .key(format!("dna-include-{}", rule.id))
                        .w_full(),
                );
            }
            for (title, items) in [
                ("Needs context", report.missing),
                ("Skipped", report.skipped),
            ] {
                if !items.is_empty() {
                    list = list
                        .child(small(title, k))
                        .children(items.into_iter().map(|line| detail(line, k)));
                }
            }
        }
    }
    if valid {
        let title = if e.is_pinned() {
            "Save project overrides"
        } else {
            "Use for this project"
        };
        list = list.child(
            Button::new(title)
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut Studio, t: &mut Tx| {
                    s.save_dna_pin();
                    t.focus("composer", false);
                })
                .build(k)
                .key("dna-pin"),
        );
    }
    if e.pinned.is_some() {
        list = list.child(key(
            if e.skip {
                "Use project DNA"
            } else {
                "Skip DNA this time"
            },
            "dna-skip",
            k,
            |s, t| {
                if s.dna_editor.skip {
                    s.chat.chats.now_mut().skip_dna = false;
                    s.discard_dna_draft(t)
                } else {
                    s.skip_dna_once(t)
                }
            },
        ));
    }
    if e.pinned.is_some() || e.unavailable.is_some() {
        list = list.child(key("Unpin from project", "dna-unpin", k, |s, t| {
            s.clear_dna_pin();
            t.focus("composer", false);
        }));
    }
    list = list.child(key("Choose another DNA", "dna-change", k, |s, t| {
        s.discard_dna_draft(t);
        s.chat.local.add_open = true;
        s.select_section(Section::Dna, t);
    }));
    let back = if s.chat.chats.now().dna_draft.is_some() {
        "Remove"
    } else {
        "Cancel"
    };
    section("Creative DNA", k).child(list).child(
        row()
            .w_full()
            .center_y()
            .gap(6.)
            .child(key(back, "dna-cancel", k, Studio::discard_dna_draft))
            .child(rune::el().grow(1.))
            .children(valid.then(|| action("Use once", "dna-once", k, Studio::confirm_dna_draft))),
    )
}
