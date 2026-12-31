//! Local Creative DNA profiles. Published rules and in-progress changes live
//! outside project folders. No editor, agent or provider is needed to try rules.
pub mod cuts;
pub(crate) mod files;
mod resolve;
mod store;
#[cfg(test)]
mod tests;
mod variants;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub use resolve::resolve;
pub use store::Store;

type Result<T> = std::result::Result<T, String>;
pub type Context = BTreeMap<String, String>;

/// IDs are opaque. They are never derived from user names, paths or translations.
pub fn uid() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let clock = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{clock:x}-{:x}-{:x}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub revision: u64,
    pub draft: u64,
    pub language: String,
    pub tags: Vec<String>,
    pub briefs: Vec<String>,
    pub learning: bool,
    pub groups: Vec<Group>,
    pub archived: bool,
    pub base: Option<Pin>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Summary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub revision: u64,
    pub language: String,
    pub tags: Vec<String>,
    pub archived: bool,
    pub base: Option<Pin>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pin {
    pub id: String,
    pub revision: u64,
}

/// Binding and reviewed overrides are persisted in one atomic write.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub pin: Pin,
    pub labels: String,
    pub excluded: std::collections::BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub rules: Vec<Rule>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub instruction: String,
    pub priority: String,
    pub enabled: bool,
    pub locked: bool,
    pub when: Vec<Condition>,
    /// Textual provenance, e.g. "Shot 2 at 0:04". Never a file to read.
    pub source: String,
    pub example: String,
    pub key: String,
    pub value: String,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            id: String::new(),
            instruction: String::new(),
            priority: "prefer".into(),
            enabled: true,
            locked: false,
            when: Vec::new(),
            source: String::new(),
            example: String::new(),
            key: String::new(),
            value: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Condition {
    pub key: String,
    pub op: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Resolution {
    pub matched: Vec<Rule>,
    pub skipped: Vec<String>,
    pub missing: Vec<String>,
    pub conflicts: Vec<String>,
}

impl From<&Profile> for Summary {
    fn from(profile: &Profile) -> Self {
        Self {
            id: profile.id.clone(),
            name: profile.name.clone(),
            description: profile.description.clone(),
            revision: profile.revision,
            language: profile.language.clone(),
            tags: profile.tags.clone(),
            archived: profile.archived,
            base: profile.base.clone(),
        }
    }
}

impl Rule {
    /// Sources use the same fields as rules, before they belong to any group.
    pub fn validate_fields(&self) -> Result<()> {
        check_text(&self.instruction, 32_768, "instruction")?;
        if !matches!(self.priority.as_str(), "must" | "prefer" | "avoid") {
            return Err("Choose must, prefer or avoid for the rule priority.".into());
        }
        if self.key.trim().is_empty() != self.value.trim().is_empty() {
            return Err("Specify both the rule key and its value.".into());
        }
        if self.when.len() > 128
            || self.source.len() > 8192
            || self.example.len() > 32768
            || self.key.len() > 1024
            || self.value.len() > 8192
        {
            return Err("Shorten the rule or split it into smaller rules.".into());
        }
        for condition in &self.when {
            condition.validate()?;
        }
        Ok(())
    }
}

impl Profile {
    pub fn validate(&self) -> Result<()> {
        files::validate_id(&self.id)?;
        if let Some(base) = &self.base {
            files::validate_id(&base.id)?;
            if base.id == self.id || base.revision == 0 {
                return Err("Choose another published DNA as the base.".into());
            }
        }
        check_text(&self.name, 1024, "DNA name")?;
        if self.briefs.len() > 1024 || self.briefs.iter().any(|v| v.len() > 32_768) {
            return Err("Shorten the trial briefs.".into());
        }
        if self.description.len() > 16_384
            || self.language.len() > 128
            || self.tags.len() > 128
            || self.tags.iter().any(|t| t.len() > 1024)
        {
            return Err("Shorten the description, language or tags.".into());
        }
        let mut ids = HashSet::new();
        for group in &self.groups {
            check_id(&group.id, &mut ids)?;
            check_text(&group.name, 1024, "group name")?;
            for rule in &group.rules {
                check_id(&rule.id, &mut ids)?;
                rule.validate_fields()?;
            }
        }
        Ok(())
    }

    /// Unlocking is an explicit edit on its own. Auto-proposed changes cannot
    /// bypass a lock by removing the group, moving a rule or replacing its ID.
    pub fn respects_locks(&self, before: &Self) -> bool {
        let after: BTreeMap<_, _> = self
            .groups
            .iter()
            .flat_map(|g| g.rules.iter().map(|r| (&r.id, (&g.id, r))))
            .collect();
        before.groups.iter().all(|g| {
            g.rules.iter().filter(|r| r.locked).all(|r| {
                after.get(&r.id).is_some_and(|&(group, now)| {
                    let mut expected = r.clone();
                    expected.locked = now.locked;
                    &g.id == group && &expected == now
                })
            })
        })
    }
}

fn check_id<'a>(id: &'a str, seen: &mut HashSet<&'a str>) -> Result<()> {
    files::validate_id(id)?;
    if !seen.insert(id) {
        return Err("Group and rule identifiers must be unique.".into());
    }
    Ok(())
}

fn check_text(value: &str, max: usize, label: &str) -> Result<()> {
    if value.trim().is_empty() || value.len() > max || value.contains('\0') {
        return Err(format!("Enter a valid {label} up to {max} bytes."));
    }
    Ok(())
}
