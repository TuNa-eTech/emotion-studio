use super::*;

impl Proposal {
    /// Each exclusion restores its exact prior value and position. Group
    /// additions/removals contain their dependent rules. Invalid combinations
    /// (e.g. a moved rule in both groups) fail validation before any write.
    pub fn partial(&self, excluded: &BTreeSet<String>) -> Result<Profile, String> {
        let old = &self.before;
        let mut next = self.after.clone();
        if (
            old.id.as_str(),
            old.revision,
            old.draft,
            old.learning,
            old.archived,
        ) != (
            next.id.as_str(),
            next.revision,
            next.draft,
            next.learning,
            next.archived,
        ) {
            return Err("The proposal does not belong to this draft.".into());
        }
        if !next.respects_locks(old)
            || old
                .groups
                .iter()
                .flat_map(|g| &g.rules)
                .filter(|r| r.locked)
                .any(|r| {
                    !next
                        .groups
                        .iter()
                        .flat_map(|g| &g.rules)
                        .any(|item| r == item)
                })
        {
            return Err("Unlock the affected rule before proposing a change.".into());
        }
        if excluded.contains("$details") {
            next.name = old.name.clone();
            next.language = old.language.clone();
            next.tags = old.tags.clone();
            next.description = old.description.clone();
            next.briefs = old.briefs.clone();
        }
        // A move is one change. Excluding either group keeps the original rule
        // in its starting group. If the proposal removes that group, require
        // the user to exclude its removal as well.
        let mut omitted = excluded.clone();
        for g in old.groups.iter().chain(&next.groups) {
            if excluded.contains(&g.id) {
                omitted.extend(g.rules.iter().map(|r| r.id.clone()));
            }
        }
        next.groups.retain(|g| !excluded.contains(&g.id));
        for g in &mut next.groups {
            g.rules.retain(|r| !omitted.contains(&r.id))
        }
        for (i, g) in old.groups.iter().enumerate() {
            if excluded.contains(&g.id) {
                next.groups.insert(i.min(next.groups.len()), g.clone());
            } else if let Some(group) = next.groups.iter_mut().find(|e| e.id == g.id) {
                for (j, r) in g.rules.iter().enumerate() {
                    if omitted.contains(&r.id) {
                        group.rules.insert(j.min(group.rules.len()), r.clone());
                    }
                }
            } else if g.rules.iter().any(|r| omitted.contains(&r.id)) {
                return Err("Keep the original group to exclude this rule move.".into());
            }
        }
        next.validate()?;
        Ok(next)
    }
}
impl Studio {
    pub fn dna_propose(&mut self, proposal: Proposal) {
        if self.dna.current.as_ref() != Some(&proposal.before) {
            self.dna.error = Some("This draft has changed. Ask for a new proposal.".into());
        } else if self.dna.proposal.is_some() {
            self.dna.error = Some("Review or discard the pending changes first.".into());
        } else if let Err(e) = proposal.partial(&Default::default()) {
            self.dna.error = Some(e);
        } else {
            self.dna.error = None;
            self.dna.excluded.clear();
            self.dna.proposal = Some(proposal);
            self.dna.tab = Tab::Review;
        }
    }
    pub fn accept_dna(&mut self) {
        let Some(proposal) = &self.dna.proposal else {
            return;
        };
        if self.dna.current.as_ref() != Some(&proposal.before) {
            self.dna.error =
                Some("This draft has changed. Discard this proposal and compare again.".into());
            return;
        }
        let mut next = match proposal.partial(&self.dna.excluded) {
            Ok(p) => p,
            Err(e) => {
                self.dna.error = Some(e);
                return;
            }
        };
        let variant = proposal.variant;
        if variant {
            if next.revision == 0 {
                self.dna.error = Some("Save a version of the original DNA first.".into());
                return;
            }
            next.base = Some(Pin {
                id: next.id,
                revision: next.revision,
            });
            next.id = uid();
            next.revision = 0;
            next.draft = 0;
            next.learning = false;
            if let Err(e) = self.dna_store().save(&mut next) {
                self.dna.error = Some(e);
                return;
            }
            self.refresh_dna();
            self.show_dna(next);
        } else if self.dna_write(next, false) {
            self.dna.proposal = None;
            self.dna.tab = Tab::Rules;
        }
    }
}
