use super::*;

fn toggle(s: &Studio, id: &str, name: String, k: &Kit) -> El {
    let excluded = s.dna.excluded.contains(id);
    let id = id.to_owned();
    bar().child(label(name, k).grow(1.).min_w(0.)).child(action(
        format!("review-{id}"),
        if excluded { "Include" } else { "Exclude" },
        k,
        move |s, _| {
            if !s.dna.excluded.remove(&id) {
                s.dna.excluded.insert(id.clone());
            }
        },
    ))
}
fn details(p: &Profile) -> String {
    [
        &p.name,
        &p.language,
        &p.description,
        &p.tags.join(", "),
        &p.briefs.join(" · "),
    ]
    .into_iter()
    .filter(|t| !t.is_empty())
    .cloned()
    .collect::<Vec<_>>()
    .join(" · ")
}

pub(super) fn view(s: &Studio, k: &Kit) -> El {
    let Some(proposal) = &s.dna.proposal else {
        return section(k)
            .child(heading("No pending changes", k))
            .child(muted(
                "Suggestions from Chat, selected sources and base updates appear here.",
                k,
            ));
    };
    let (a, b) = (&proposal.before, &proposal.after);
    let mut list = lines()
        .child(label(
            if proposal.variant {
                "Create a variant"
            } else {
                "Review changes"
            },
            k,
        ))
        .child(muted(&proposal.reason, k));
    if let Some(last) = s.dna_chat.history.last()
        && last.current(a)
        && !last.variants.is_empty()
        && let Some(cost) = &last.charge
    {
        list = list.child(muted(cost.label(), k).key("dna-review-cost"));
    }
    if a.base != b.base
        && let Some(pin) = &b.base
    {
        list = list.child(muted(format!("Update base to version {}", pin.revision), k));
    }
    if details(a) != details(b) {
        list = list.child(
            section(k)
                .child(toggle(s, "$details", "Details".into(), k))
                .child(muted(format!("Before · {}", details(a)), k))
                .child(label(format!("After · {}", details(b)), k)),
        )
    }
    for old in &a.groups {
        if !b.groups.iter().any(|g| g.id == old.id) {
            list = list.child(
                section(k)
                    .child(toggle(
                        s,
                        &old.id,
                        format!("Remove group · {}", old.name),
                        k,
                    ))
                    .children(old.rules.iter().map(|r| rule(r, k))),
            );
        }
    }
    for (i, g) in b.groups.iter().enumerate() {
        let prev = a.groups.iter().enumerate().find(|(_, x)| x.id == g.id);
        if prev == Some((i, g)) {
            continue;
        }
        let title = match prev {
            Some((j, old)) if old.name != g.name || j != i => {
                format!("{} · {} → {} · {}", j + 1, old.name, i + 1, g.name)
            }
            None => format!("Add group · {}", g.name),
            _ => g.name.clone(),
        };
        let mut group = section(k).child(toggle(s, &g.id, title, k));
        if let Some((_, old)) = prev {
            for r in &old.rules {
                if !b.groups.iter().flat_map(|g| &g.rules).any(|v| v.id == r.id) {
                    group = group
                        .child(toggle(s, &r.id, "Remove rule".into(), k))
                        .child(rule(r, k));
                }
            }
        }
        for (j, r) in g.rules.iter().enumerate() {
            let previous =
                prev.and_then(|(_, old)| old.rules.iter().enumerate().find(|(_, v)| v.id == r.id));
            if previous == Some((j, r)) {
                continue;
            }
            if let Some((n, old)) = previous {
                group = group
                    .child(toggle(
                        s,
                        &r.id,
                        format!("Rule {} → {} · Before", n + 1, j + 1),
                        k,
                    ))
                    .child(rule(old, k))
                    .child(small("After", k));
            } else if let Some((from, old)) = a
                .groups
                .iter()
                .find_map(|from| from.rules.iter().find(|v| v.id == r.id).map(|v| (from, v)))
            {
                group = group
                    .child(toggle(
                        s,
                        &r.id,
                        format!("Move from {} · Before", from.name),
                        k,
                    ))
                    .child(rule(old, k))
                    .child(small("After", k));
            } else {
                group = group.child(toggle(s, &r.id, format!("Add rule {}", j + 1), k))
            }
            group = group.child(rule(r, k));
        }
        list = list.child(group)
    }
    let preview = proposal.partial(&s.dna.excluded);
    let stale = s.dna.current.as_ref() != Some(a);
    if stale {
        list = list.child(muted(
            "The draft has changed. Discard this proposal and try again.",
            k,
        ))
    }
    if let Err(e) = &preview {
        list = list.child(muted(e, k))
    }
    if proposal.variant && a.revision == 0 {
        list = list.child(muted(
            "Save the original version before requesting a variant.",
            k,
        ))
    }
    if let Ok(p) = &preview {
        for case in &p.briefs {
            if let Ok(ctx) = crate::dna::context(case) {
                let old = resolve(a, &ctx);
                let new = resolve(p, &ctx);
                list = list.child(muted(
                    format!(
                        "{case} · {} → {} matched · {} conflicts",
                        old.matched.len(),
                        new.matched.len(),
                        new.conflicts.len()
                    ),
                    k,
                ));
            }
        }
    }
    list.child(
        bar()
            .child(
                primary(
                    "dna-accept",
                    if proposal.variant {
                        "Create variant"
                    } else {
                        "Apply to draft"
                    },
                    k,
                    |s, _| s.accept_dna(),
                )
                .disabled(stale || preview.is_err() || (proposal.variant && a.revision == 0)),
            )
            .child(action("dna-discard", "Discard", k, |s, _| {
                s.dna.proposal = None;
                s.dna.tab = Tab::Rules
            })),
    )
}

pub(super) fn confirm_delete(s: &mut Studio) {
    let Some(p) = &s.dna.current else { return };
    match s.dna_store().projects(&p.id) {
        Ok(ids) => {
            let names = ids
                .iter()
                .map(|id| {
                    s.projects
                        .entries
                        .iter()
                        .find(|e| &e.id == id)
                        .and_then(|e| e.title.as_ref())
                        .unwrap_or(id)
                        .clone()
                })
                .collect::<Vec<_>>()
                .join(", ");
            let pins = if names.is_empty() {
                "No projects pinned.".into()
            } else {
                format!("Affected projects · {names}.")
            };
            s.dna.affected = ids;
            let warning = "Delete all versions, sources and Chat for this style? Project pins will be removed. Sent messages in projects and external services remain. This cannot be undone.";
            s.dna.confirm = Some(format!("{warning} {pins}"));
        }
        Err(e) => s.dna.error = Some(e),
    }
}
pub(super) fn history(s: &Studio, p: &Profile, k: &Kit) -> El {
    let delete = action("dna-delete", "Delete…", k, |s, _| confirm_delete(s));
    let mut list = lines().child(
        bar()
            .child(action("dna-copy", "Duplicate", k, |s, _| s.dna_copy(false)))
            .child(
                action("dna-variant", "New variant", k, |s, _| s.dna_copy(true))
                    .disabled(p.revision == 0),
            )
            .child(action(
                "dna-toggle-archive",
                if p.archived { "Unarchive" } else { "Archive" },
                k,
                |s, _| s.dna_update(|p| p.archived = !p.archived),
            ))
            .child(delete),
    );
    if let Some(confirm) = &s.dna.confirm {
        return section(k)
            .child(heading("Delete this Creative DNA?", k))
            .child(muted(confirm, k))
            .child(
                bar()
                    .child(action("dna-cancel-delete", "Cancel", k, |s, _| {
                        s.dna.confirm = None
                    }))
                    .child(action("dna-do-delete", "Delete permanently", k, |s, _| {
                        s.dna_delete()
                    })),
            );
    }
    if let Some(pin) = &p.base {
        let name = s
            .dna
            .profiles
            .iter()
            .find(|v| v.id == pin.id)
            .map_or("Original", |v| &v.name);
        list = list.child(
            section(k)
                .child(label(format!("Based on {name} · v{}", pin.revision), k))
                .child(
                    bar()
                        .child(action("dna-rebase", "Compare latest", k, |s, _| {
                            s.dna_rebase()
                        }))
                        .child(action("dna-detach", "Make independent", k, |s, _| {
                            s.dna_update(|p| p.base = None)
                        })),
                ),
        );
    }
    list=list.child(heading("Saved versions",k)).child(muted("Each version is a snapshot. Project pins stay on their chosen version. Restoring creates a new version and replaces the current draft.",k));
    if let Some(saved) = &s.dna.preview {
        let mut item = section(k)
            .child(label(
                format!("v{} · {}", saved.revision, details(saved)),
                k,
            ))
            .child(
                bar()
                    .child(action("dna-close-version", "Close", k, |s, _| {
                        s.dna.preview = None
                    }))
                    .child(primary(
                        "dna-restore",
                        "Restore as new version",
                        k,
                        |s, _| s.dna_restore(),
                    )),
            );
        for g in &saved.groups {
            item = item
                .child(label(&g.name, k))
                .children(g.rules.iter().map(|r| rule(r, k)))
        }
        list = list.child(item);
    }
    for v in (1..=p.revision).rev() {
        list = list.child(
            bar()
                .child(muted(format!("Version {v}"), k).grow(1.))
                .child(action(
                    format!("dna-preview-{v}"),
                    "View",
                    k,
                    move |s, _| s.dna_version(v),
                ))
                .child(
                    action(format!("dna-use-{v}"), "Use in project", k, move |s, _| {
                        if let Some(p) = &s.dna.current {
                            s.use_dna_in_editor(Pin {
                                id: p.id.clone(),
                                revision: v,
                            })
                        }
                    })
                    .disabled(p.archived),
                ),
        );
    }
    list
}
