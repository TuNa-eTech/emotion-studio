//! A profile directory contains immutable published versions, at most one
//! live draft, and a small head used to list profiles without parsing rules.
//! Publishing stages the version first. Only the new head makes it visible.
use super::{Pin, Profile, Result, Selection, Summary, files, uid};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

const FORMAT: u32 = 1;
const HEAD: &str = "head.json";
const PINS: &str = "pins.json";
const CHAT: &str = "chat.json";
const SOURCES: &str = "sources.json";

#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    format: u32,
    summary: Summary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    saved: Option<Summary>,
    draft: u64,
    published: bool,
}

impl Head {
    fn read(dir: &Path, id: &str) -> Result<Self> {
        let head: Self = files::read(&dir.join(HEAD))?;
        if head.format != FORMAT
            || head.summary.id != id
            || head.draft == 0
            || (head.published && head.summary.revision == 0)
        {
            return Err("Cannot read this Creative DNA version. Original data retained.".into());
        }
        Ok(head)
    }

    fn current(&self, dir: &Path) -> PathBuf {
        if self.published {
            version_path(dir, self.summary.revision)
        } else {
            dir.join(format!("draft-{}.json", self.draft))
        }
    }
}

fn version_path(dir: &Path, revision: u64) -> PathBuf {
    dir.join(format!("v{revision}.json"))
}

impl Store {
    pub fn new(library_root: &Path) -> Self {
        Self {
            root: library_root.join(".creative-dna"),
        }
    }

    pub fn dir(&self, id: &str) -> Result<PathBuf> {
        files::validate_id(id)?;
        files::directory(&self.root, false)?;
        let dir = self.root.join(id);
        files::directory(&dir, false)?;
        Ok(dir)
    }

    pub fn list(&self) -> Result<Vec<Summary>> {
        Ok(self.catalog()?.0)
    }

    /// Read the working and published names together. A renamed draft must
    /// not change what Home and the Editor promise to attach.
    pub fn catalog(&self) -> Result<(Vec<Summary>, Vec<Summary>)> {
        if !self.root.try_exists().map_err(|e| e.to_string())? {
            return Ok((vec![], vec![]));
        }
        let mut saved = Vec::new();
        files::directory(&self.root, false)?;
        let mut rows = Vec::new();
        for entry in fs::read_dir(&self.root).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Ok(id) = entry.file_name().into_string() else {
                continue;
            };
            // One unreadable or newer profile must not hide the rest.
            if files::validate_id(&id).is_ok()
                && let Ok(head) = Head::read(&entry.path(), &id)
            {
                if head.published {
                    saved.push(head.summary.clone())
                } else if let Some(mut last) = head.saved
                    && last.id == id
                    && last.revision == head.summary.revision
                {
                    last.archived = head.summary.archived;
                    saved.push(last)
                }
                rows.push(head.summary);
            }
        }
        rows.sort_by_cached_key(|s| (fold(&s.name), s.id.clone()));
        saved.sort_by_cached_key(|s| (fold(&s.name), s.id.clone()));
        Ok((rows, saved))
    }

    pub fn search(&self, term: &str) -> Result<Vec<Summary>> {
        let term = fold(term.trim());
        let mut all = self.list()?;
        if !term.is_empty() {
            let matches = |s: &str| fold(s).contains(&term);
            all.retain(|s| {
                matches(&s.name)
                    || matches(&s.description)
                    || matches(&s.language)
                    || s.tags.iter().any(|t| matches(t))
                    || self.load(&s.id).is_ok_and(|p| {
                        p.groups.iter().any(|g| {
                            matches(&g.name)
                                || g.rules.iter().any(|r| {
                                    matches(&r.instruction)
                                        || matches(&r.example)
                                        || matches(&r.key)
                                        || matches(&r.value)
                                })
                        })
                    })
            });
        }
        Ok(all)
    }

    pub fn load(&self, id: &str) -> Result<Profile> {
        let dir = self.dir(id)?;
        let head = Head::read(&dir, id)?;
        let profile: Profile = files::read(&head.current(&dir))?;
        if profile.draft != head.draft || Summary::from(&profile) != head.summary {
            return Err("Creative DNA changed. Reopen it and try again.".into());
        }
        profile.validate()?;
        Ok(profile)
    }

    pub fn version(&self, pin: &Pin) -> Result<Profile> {
        let dir = self.dir(&pin.id)?;
        let head = Head::read(&dir, &pin.id)?;
        if pin.revision == 0 || pin.revision > head.summary.revision {
            return Err("Choose an existing published DNA version.".into());
        }
        let profile: Profile = files::read(&version_path(&dir, pin.revision))?;
        if profile.id != pin.id || profile.revision != pin.revision || profile.draft > head.draft {
            return Err("This DNA version does not match the selected profile.".into());
        }
        profile.validate()?;
        Ok(profile)
    }

    pub fn save(&self, profile: &mut Profile) -> Result<()> {
        self.store(profile, false, false)
    }

    pub fn publish(&self, profile: &mut Profile) -> Result<()> {
        self.store(profile, true, false)
    }

    pub fn restore(&self, profile: &mut Profile, revision: u64) -> Result<()> {
        let mut old = self.version(&Pin {
            id: profile.id.clone(),
            revision,
        })?;
        old.revision = profile.revision;
        old.draft = profile.draft;
        // Restoring style never grants consent to learn from future edits.
        if profile.base.is_none() {
            old.base = None;
        }
        old.learning = profile.learning;
        old.archived = profile.archived;
        self.store(&mut old, true, true)?;
        *profile = old;
        Ok(())
    }

    fn store(&self, p: &mut Profile, publish: bool, restore: bool) -> Result<()> {
        p.validate()?;
        let _lock = files::lock(&self.root)?;
        self.validate_base(p)?;
        let fresh = p.draft == 0 && p.revision == 0;
        let dir = self.root.join(&p.id);
        let old_draft = if fresh {
            fs::create_dir(&dir).map_err(|e| e.to_string())?;
            None
        } else {
            let old = self.load(&p.id)?;
            if (old.revision, old.draft) != (p.revision, p.draft) {
                return Err(
                    "The draft changed since it was opened. Reopen the DNA to compare.".into(),
                );
            }
            if !restore && !p.respects_locks(&old) {
                return Err("Unlock the rule before changing or removing it.".into());
            }
            Some(dir.join(format!("draft-{}.json", old.draft)))
        };
        let mut next = p.clone();
        next.draft = next.draft.checked_add(1).ok_or("Too many drafts.")?;
        if publish {
            next.revision = next.revision.checked_add(1).ok_or("Too many versions.")?;
        }
        let head = Head {
            format: FORMAT,
            summary: Summary::from(&next),
            saved: if !publish && next.revision > 0 {
                let prior = Head::read(&dir, &p.id)?;
                Some(if prior.published {
                    prior.summary
                } else {
                    prior
                        .saved
                        .ok_or("The saved version metadata is missing.")?
                })
            } else {
                None
            },
            draft: next.draft,
            published: publish,
        };
        let staged = head.current(&dir);
        let write = files::write(&staged, &next).and_then(|()| {
            files::write(&dir.join(HEAD), &head).inspect_err(|_| {
                // Only remove the file staged by this write.
                let _ = fs::remove_file(&staged);
            })
        });
        if let Err(e) = write {
            if fresh {
                let _ = fs::remove_dir(dir);
            }
            return Err(e);
        }
        *p = next;
        if let Some(old) = old_draft {
            let _ = fs::remove_file(old);
        }
        Ok(())
    }

    pub fn copy(&self, profile: &Profile, variant: bool) -> Result<Profile> {
        let mut new = self.prepare_copy(profile, variant)?;
        self.save(&mut new)?;
        Ok(new)
    }

    /// Build a standalone copy or a pinned variant without writing it until confirmed.
    pub fn prepare_copy(&self, profile: &Profile, variant: bool) -> Result<Profile> {
        let pin = Pin {
            id: profile.id.clone(),
            revision: profile.revision,
        };
        let mut new = if variant {
            self.version(&pin)?
        } else {
            profile.clone()
        };
        new.id = uid();
        new.revision = 0;
        new.draft = 0;
        new.base = variant.then_some(pin);
        new.archived = false;
        new.learning = false;
        new.name
            .push_str(if variant { " · Variant" } else { " · Copy" });
        Ok(new)
    }

    fn pins(&self) -> Result<BTreeMap<String, Selection>> {
        let path = self.root.join(PINS);
        if !self.root.try_exists().map_err(|e| e.to_string())? {
            return Ok(BTreeMap::new());
        }
        files::directory(&self.root, false)?;
        if !files::regular_or_absent(&path)? {
            return Ok(BTreeMap::new());
        }
        files::read(&path)
    }

    pub fn pin(&self, project: &str) -> Result<Option<Pin>> {
        Ok(self.selection(project)?.map(|s| s.pin))
    }
    pub fn selection(&self, project: &str) -> Result<Option<Selection>> {
        self.pins().map(|mut p| p.remove(project))
    }

    pub fn set_pin(&self, project: &str, pin: Option<&Pin>) -> Result<()> {
        self.set_selection(
            project,
            pin.map(|pin| Selection {
                pin: pin.clone(),
                ..Default::default()
            }),
        )
    }
    pub fn set_selection(&self, project: &str, pin: Option<Selection>) -> Result<()> {
        let _lock = files::lock(&self.root)?;
        let mut pins = self.pins()?;
        if let Some(pin) = pin {
            if project.is_empty() {
                return Err("Choose a project first.".into());
            }
            self.version(&pin.pin)?;
            pins.insert(project.into(), pin);
        } else {
            pins.remove(project);
        }
        files::write(&self.root.join(PINS), &pins)
    }

    pub fn projects(&self, id: &str) -> Result<Vec<String>> {
        Ok(self
            .pins()?
            .into_iter()
            .filter(|(_, pin)| pin.pin.id == id)
            .map(|(project, _)| project)
            .collect())
    }

    #[cfg(test)]
    pub(super) fn delete(&self, id: &str) -> Result<()> {
        self.delete_reviewed(id, &self.projects(id)?, self.load(id)?.draft)
    }

    pub fn delete_reviewed(&self, id: &str, projects: &[String], draft: u64) -> Result<()> {
        let _lock = files::lock(&self.root)?;
        let dir = self.dir(id)?;
        if Head::read(&dir, id)?.draft != draft || self.projects(id)? != projects {
            return Err("The draft or linked projects changed. Review deletion again.".into());
        }
        if self
            .list()?
            .iter()
            .any(|s| s.base.as_ref().is_some_and(|b| b.id == id))
        {
            return Err("Detach linked variants before deleting this DNA.".into());
        }
        let mut pins = self.pins()?;
        pins.retain(|_, pin| pin.pin.id != id);
        // Hide the profile, then forget pins. A failed pins write rolls the
        // rename back rather than destroying the only live copy.
        let removed = self.root.join(format!(".removed-{}", uid()));
        fs::rename(&dir, &removed).map_err(|e| e.to_string())?;
        if let Err(e) = files::write(&self.root.join(PINS), &pins) {
            fs::rename(removed, dir).map_err(|err| err.to_string())?;
            return Err(e);
        }
        fs::remove_dir_all(removed).map_err(|e| e.to_string())
    }

    pub fn read_chat<T: DeserializeOwned + Default>(&self, id: &str) -> Result<T> {
        self.read_aux(id, CHAT)
    }

    pub fn write_chat<T: Serialize>(&self, id: &str, value: &T) -> Result<()> {
        self.write_aux(id, CHAT, value)
    }

    pub fn read_sources<T: DeserializeOwned + Default>(&self, id: &str) -> Result<T> {
        self.read_aux(id, SOURCES)
    }

    /// Reject stale writes, including a failed read followed by an import.
    pub fn replace_sources(
        &self,
        id: &str,
        before: &[super::Rule],
        after: &[super::Rule],
    ) -> Result<()> {
        let _lock = files::lock(&self.root)?;
        let current: Vec<super::Rule> = self.read_sources(id)?;
        if before != current {
            return Err("The sources changed. Reopen this DNA before editing them.".into());
        }
        files::write(&self.dir(id)?.join(SOURCES), &after)
    }

    #[cfg(test)]
    pub(super) fn write_sources<T: Serialize>(&self, id: &str, value: &T) -> Result<()> {
        self.write_aux(id, SOURCES, value)
    }

    fn read_aux<T: DeserializeOwned + Default>(&self, id: &str, name: &str) -> Result<T> {
        let dir = self.dir(id)?;
        Head::read(&dir, id)?;
        let path = dir.join(name);
        if files::regular_or_absent(&path)? {
            files::read(&path)
        } else {
            Ok(T::default())
        }
    }

    fn write_aux<T: Serialize>(&self, id: &str, name: &str, value: &T) -> Result<()> {
        let _lock = files::lock(&self.root)?;
        let dir = self.dir(id)?;
        Head::read(&dir, id)?;
        files::write(&dir.join(name), value)
    }
}

fn fold(value: &str) -> String {
    value
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c == 'đ' { 'd' } else { c })
        .collect()
}
