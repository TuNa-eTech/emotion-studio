//! The pinned version is the common ancestor. A rebase is a preview that
//! returns new content with the current draft's freshness token.
use super::{Group, Pin, Profile, Result, Rule, Store};
use std::collections::{BTreeMap, HashSet};

impl Store {
    pub(super) fn validate_base(&self, profile: &Profile) -> Result<()> {
        // Versions store complete rules. A grandparent can have been
        // detached and removed since the parent was published, so only the
        // direct snapshot and the live inheritance graph are dependencies.
        let Some(parent) = &profile.base else {
            return Ok(());
        };
        self.version(parent)?;
        let mut base = Some(parent.clone());
        let mut visited = HashSet::from([profile.id.clone()]);
        while let Some(pin) = base {
            if !visited.insert(pin.id.clone()) {
                return Err("A DNA cannot inherit from itself or one of its variants.".into());
            }
            base = self.load(&pin.id)?.base;
        }
        Ok(())
    }

    pub fn rebase(&self, profile: &Profile) -> Result<Profile> {
        let pin = profile
            .base
            .as_ref()
            .ok_or("Choose a variant to compare.")?;
        let old = self.version(pin)?;
        let latest = Pin {
            id: pin.id.clone(),
            revision: self.load(&pin.id)?.revision,
        };
        if latest == *pin {
            return Ok(profile.clone());
        }
        let new = self.version(&latest)?;
        let mut next = profile.clone();
        next.base = Some(latest);
        if profile.language == old.language {
            next.language = new.language.clone();
        }
        if profile.description == old.description {
            next.description = new.description.clone();
        }
        if profile.tags == old.tags {
            next.tags = new.tags.clone();
        }
        if profile.briefs == old.briefs {
            next.briefs = new.briefs.clone();
        }
        next.groups = merge_groups(profile, &old, &new);
        next.validate()?;
        self.validate_base(&next)?;
        Ok(next)
    }
}

fn rules(p: &Profile) -> BTreeMap<&str, (&str, &Rule)> {
    p.groups
        .iter()
        .flat_map(|g| g.rules.iter().map(|r| (r.id.as_str(), (g.id.as_str(), r))))
        .collect()
}

fn merge_groups(local: &Profile, old: &Profile, new: &Profile) -> Vec<Group> {
    if local.groups == old.groups && !local.groups.iter().flat_map(|g| &g.rules).any(|r| r.locked) {
        return new.groups.clone();
    }
    let base = rules(old);
    let upstream = rules(new);
    let local_rules = rules(local);
    let group_ids = |p: &Profile| {
        p.groups
            .iter()
            .map(|g| g.id.clone())
            .collect::<HashSet<_>>()
    };
    let old_ids = group_ids(old);
    let local_ids = group_ids(local);
    let mut output = local.groups.clone();
    output.extend(
        new.groups
            .iter()
            .filter(|g| !old_ids.contains(&g.id) && !local_ids.contains(&g.id))
            .map(|g| Group {
                id: g.id.clone(),
                name: g.name.clone(),
                rules: vec![],
            }),
    );
    let kept = output.iter().map(|g| g.id.clone()).collect::<HashSet<_>>();
    let mut moved = HashSet::new();
    for group in &mut output {
        group.rules.retain_mut(|rule| {
            if rule.locked || base.get(rule.id.as_str()) != Some(&(group.id.as_str(), rule)) {
                return true; // local edit, move, lock or addition
            }
            match upstream.get(rule.id.as_str()) {
                None => false,
                Some((destination, next)) if *destination == group.id => {
                    *rule = (*next).clone();
                    true
                }
                Some((destination, _)) if kept.contains(*destination) => {
                    moved.insert(rule.id.clone());
                    false
                }
                _ => true, // upstream moved this rule into a locally removed group
            }
        });
    }
    output.retain_mut(|group| {
        let previous = old.groups.iter().find(|g| g.id == group.id);
        let same_name = previous.is_some_and(|g| g.name == group.name);
        let Some(updated) = new.groups.iter().find(|g| g.id == group.id) else {
            return !same_name || !group.rules.is_empty();
        };
        if same_name {
            group.name = updated.name.clone();
        }
        group.rules.extend(
            updated
                .rules
                .iter()
                .filter(|rule| {
                    moved.contains(&rule.id)
                        || (!base.contains_key(rule.id.as_str())
                            && !local_rules.contains_key(rule.id.as_str()))
                })
                .cloned(),
        );
        true
    });
    output
}
