//! Paths here are labels. They never participate in filesystem access.
use crate::DocumentError;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaFolders {
    pub paths: BTreeSet<String>,
    pub members: BTreeMap<String, String>,
}

impl MediaFolders {
    pub fn parent(path: &str) -> &str {
        path.rsplit_once('/').map_or("", |(p, _)| p)
    }
    pub fn path(parent: &str, name: &str) -> String {
        if parent.is_empty() {
            name.into()
        } else {
            format!("{parent}/{name}")
        }
    }
    pub fn contains(&self, path: &str) -> bool {
        path.is_empty() || self.paths.contains(path)
    }
    pub fn location(&self, id: &str) -> &str {
        self.members.get(id).map_or("", String::as_str)
    }
    pub fn assign(&mut self, id: &str, to: &str) {
        if to.is_empty() {
            self.members.remove(id);
        } else {
            self.members.insert(id.into(), to.into());
        }
    }

    pub(crate) fn check(&self, assets: &HashSet<&str>) -> Result<(), DocumentError> {
        for p in &self.paths {
            if p.starts_with('/')
                || !self.contains(Self::parent(p))
                || !valid_name(p.rsplit('/').next().unwrap_or(""))
            {
                return Err(DocumentError::Folder(p.clone()));
            }
        }
        for (id, p) in &self.members {
            if !assets.contains(id.as_str()) || !self.paths.contains(p) {
                return Err(DocumentError::Folder(id.clone()));
            }
        }
        Ok(())
    }

    /// Rename, reparent, or remove a directory, lifting its children on removal.
    /// Construct a new tree before committing, so collisions never lose a subtree.
    pub fn change(
        &self,
        from: Option<&str>,
        parent: &str,
        name: Option<&str>,
    ) -> Result<Self, String> {
        if !self.contains(parent) || name.is_some_and(|n| !valid_name(n)) {
            return Err("Choose a valid folder name and destination.".into());
        }
        let to = name.map_or_else(|| parent.into(), |n| Self::path(parent, n));
        let Some(old) = from else {
            let mut new = self.clone();
            if name.is_none() || !new.paths.insert(to) {
                return Err("Folder already exists.".into());
            }
            return Ok(new);
        };
        let prefix = format!("{old}/");
        if !self.paths.contains(old) || parent == old || parent.starts_with(&prefix) {
            return Err("A folder cannot move inside itself.".into());
        }
        let replace = |path: &str| {
            if path == old {
                to.clone()
            } else if let Some(rest) = path.strip_prefix(&prefix) {
                Self::path(&to, rest)
            } else {
                path.into()
            }
        };
        let mut new = Self::default();
        for path in &self.paths {
            if path == old && name.is_none() {
                continue;
            }
            if !new.paths.insert(replace(path)) {
                return Err("A folder with this name already exists.".into());
            }
        }
        for (id, path) in &self.members {
            new.assign(id, &replace(path));
        }
        Ok(new)
    }
}
fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && !matches!(name, "." | "..")
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use crate::{Asset, Author, Edit, History, Media, Project};
    #[test]
    fn removing_a_folder_cannot_overwrite_its_sibling() {
        let tree = super::MediaFolders::default()
            .change(None, "", Some("A"))
            .unwrap()
            .change(None, "", Some("B"))
            .unwrap()
            .change(None, "A", Some("B"))
            .unwrap();
        assert!(tree.change(Some("A"), "", None).is_err());
        assert!(tree.change(Some("A/B"), "", Some("B")).is_err());
        assert!(tree.change(None, "A", Some("../B")).is_err());
        let moved = tree.change(Some("A/B"), "B", Some("Nested")).unwrap();
        assert!(moved.contains("B/Nested"));
        assert!(!moved.contains("A/B"));
    }

    #[test]
    fn folders_are_atomic_and_do_not_move_files() {
        let mut p = Project::new("test");
        p.assets.push(Asset {
            id: "id".into(),
            name: "cat".into(),
            file: "id.png".into(),
            media: Media::Image {
                width: 1,
                height: 1,
            },
        });
        let f = p.folders.change(None, "", Some("A")).unwrap();
        let mut f = f.change(None, "A", Some("B")).unwrap();
        f.assign("id", "A/B");
        assert!(f.change(Some("A"), "A/B", Some("C")).is_err());
        let f = f.change(Some("A"), "", Some("D")).unwrap();
        assert_eq!(f.location("id"), "D/B");
        let f = f.change(Some("D"), "", None).unwrap();
        assert_eq!(f.location("id"), "B");
        let mut h = History::new(p.into());
        h.edit("folders", Author::You, [Edit::SetFolders(f)])
            .unwrap();
        h.edit(
            "delete",
            Author::You,
            [Edit::RemoveAsset { asset: "id".into() }],
        )
        .unwrap();
        assert!(h.project().folders.members.is_empty());
        assert!(h.undo());
        assert_eq!(h.project().folders.location("id"), "B");
        assert_eq!(h.project().assets[0].file, "id.png");
        assert!(h.redo());
    }
}
