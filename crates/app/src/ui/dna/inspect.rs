use super::*;
use crate::dna::video::Measure;

pub(super) fn view(s: &Studio, p: &Profile, k: &Kit) -> El {
    let refs = &s.dna.refs;
    let selection = s.timeline.region.is_some();
    let mut list=lines().child(section(k)
       .child(label(format!("Open project · {}",s.history.project().title),k))
       .child(muted("Capture visible clip lengths, layout, colors, text sizes and audio levels. Checks use this draft and the timeline range if selected.",k))
       .child(bar().child(action("dna-entire","Capture project",k,|s,_|s.capture_dna_project(false)))
         .child(action("dna-region","Capture range",k,|s,_|s.capture_dna_project(true)).disabled(!selection))
         .child(action("dna-check","Check against rules",k,|s,_|s.check_dna()))));
    if let Some(report) = &refs.review {
        let mut panel=section(k).child(label(format!("Frames {}–{} · {} rules",report.range.start,report.range.end.saturating_sub(1),report.rows.len()),k))
           .child(muted("Checks use authored values, including explicit line breaks. Automatic fixes are limited to full, unlocked clips and exact font size, color or volume.",k));
        for (i, r) in report.rows.iter().enumerate() {
            panel = panel.child(
                bar()
                    .child(muted(&r.description, k).grow(1.).min_w(0.))
                    .children((!r.edits.is_empty()).then(|| {
                        action(
                            format!("dna-fix-{i}"),
                            if report.selected.contains(&i) {
                                "Unselect".to_owned()
                            } else {
                                format!("Fix {} clips", r.edits.len())
                            },
                            k,
                            move |s, _| {
                                if let Some(report) = s.dna.refs.review.as_mut()
                                    && !report.selected.remove(&i)
                                {
                                    report.selected.insert(i);
                                }
                            },
                        )
                    })),
            );
        }
        list = list.child(
            panel
                .children(report.skipped.iter().map(|m| muted(m, k)))
                .child(
                    bar()
                        .child(
                            primary("dna-fix", "Apply selected fixes to project", k, |s, _| {
                                s.fix_dna()
                            })
                            .disabled(report.selected.is_empty()),
                        )
                        .child(action("dna-uncheck", "Close", k, |s, _| {
                            s.dna.refs.review = None
                        })),
                ),
        );
    }
    let mut video=section(k).child(heading("Compare videos",k))
       .child(muted("Choose one or more local videos. Estimate cuts and average color from the first five minutes of each file. No upload.",k));
    if let Some(job) = &s.dna.job {
        video = video.child(
            bar()
                .child(muted(
                    format!("Analyzing · {} of {} complete", job.done, job.total),
                    k,
                ))
                .child(action("dna-cancel-video", "Stop", k, |s, _| {
                    s.dna.job = None
                })),
        );
    } else {
        video = video.child(
            bar().children(
                [
                    ("Rhythm", Measure::Rhythm),
                    ("Color", Measure::Palette),
                    ("Both", Measure::Both),
                ]
                .into_iter()
                .map(|(label, mode)| {
                    action(format!("dna-video-{label}"), label, k, move |s, tx| {
                        s.choose_dna_video(tx, mode)
                    })
                }),
            ),
        );
    }
    let skip = s.dna.skip_learning.as_ref() == Some(&s.projects.open);
    let mut learning = bar().child(action(
        "dna-learn",
        if p.learning {
            "Turn off suggestions"
        } else {
            "Turn on suggestions"
        },
        k,
        |s, _| s.dna_update(|p| p.learning = !p.learning),
    ));
    if p.learning
        && s.dna_editor
            .pinned
            .as_ref()
            .is_some_and(|pin| pin.id == p.id)
    {
        learning = learning.child(action(
            "dna-skip-next",
            if skip {
                "Resume suggestions"
            } else {
                "Ignore next edit"
            },
            k,
            move |s, _| {
                s.dna.skip_learning = (!skip).then(|| s.projects.open.clone());
            },
        ));
    }
    let note = "While enabled, record manual changes to colors, font size, volume and aspect in pinned projects. Suggestions stay local until you choose to share or use them.";
    list = list.child(video).child(
        section(k)
            .child(heading("Suggestions from edits", k))
            .child(muted(note, k))
            .child(learning),
    );
    let tools = list;
    let count = refs.checked.len();
    let mut list = lines().child(
        bar()
            .child(
                column()
                    .child(label(format!("Observations ({})", refs.items.len()), k))
                    .child(muted(
                        if count == 0 {
                            "Select observations to propose rules or discuss them in Chat.".into()
                        } else {
                            format!("{count} selected")
                        },
                        k,
                    )),
            )
            .child(action("dna-add-source", "Add note", k, |s, tx| {
                s.dna_form(Form::Source(None));
                tx.focus("dna-field-0", false)
            })),
    );
    if refs.items.is_empty() {
        return list.child(tools);
    }
    if count > 0 {
        list = list.child(
            bar()
                .child(primary("dna-promote", "Propose rules", k, |s, _| {
                    s.propose_sources()
                }))
                .child(action(
                    "dna-compare",
                    if count >= 2 {
                        "Compare in Chat"
                    } else {
                        "Ask in Chat"
                    },
                    k,
                    |s, tx| {
                        s.dna_chat.sources = s.dna.sources.clone();
                        s.dna_chat.goal =
                            (s.dna.sources.len() >= 2).then_some("Compare references");
                        s.dna.tab = Tab::Chat;
                        tx.focus("dna-message", false);
                    },
                ))
                .child(action("dna-clear-sources", "Clear selection", k, |s, _| {
                    s.dna.refs.checked.clear();
                    s.source_selection();
                })),
        );
    }
    for (i, r) in refs.items.iter().enumerate() {
        let id = r.id.clone();
        list = list
            .child(
                bar()
                    .py(4.)
                    .child(
                        column()
                            .child(label(&r.instruction, k))
                            .children(
                                (!r.key.is_empty())
                                    .then(|| muted(format!("{} = {}", r.key, r.value), k)),
                            )
                            .child(small(&r.source, k).wrap()),
                    )
                    .child(action(
                        format!("dna-source-{i}"),
                        if refs.checked.contains(&id) {
                            "Unselect"
                        } else {
                            "Select"
                        },
                        k,
                        move |s, _| {
                            if !s.dna.refs.checked.remove(&id) {
                                s.dna.refs.checked.insert(id.clone());
                            }
                            s.source_selection();
                        },
                    ))
                    .child(action(format!("dna-edit-source-{i}"), "Edit", k, {
                        let id = r.id.clone();
                        move |s, tx| {
                            s.dna_form(Form::Source(Some(id.clone())));
                            tx.focus("dna-field-0", false)
                        }
                    }))
                    .child(action(format!("dna-drop-{i}"), "Remove", k, {
                        let id = r.id.clone();
                        move |s, _| s.dna_form(Form::RemoveSource(id.clone()))
                    })),
            )
            .child(separator(k));
    }
    list.child(tools)
}
