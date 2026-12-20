//! How the person keeps the project list: pins, folders, the archive and the order. Pure; the
//! projects themselves are the library's.

use std::collections::{BTreeMap, BTreeSet};
use std::time::UNIX_EPOCH;

use emotion_library::Entry;
use serde::{Deserialize, Serialize};

/// A folder's id starts with this; a project's never does.
const FOLDER: &str = "folder-";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    Opened,
    #[default]
    Edited,
    Created,
    Name,
    /// As the person dragged them.
    Custom,
}

impl Sort {
    pub const ALL: [Self; 5] = [
        Self::Opened,
        Self::Edited,
        Self::Created,
        Self::Name,
        Self::Custom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Opened => "Last opened",
            Self::Edited => "Last edited",
            Self::Created => "Date created",
            Self::Name => "Name",
            Self::Custom => "Custom order",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub open: bool,
    pub pinned: bool,
    pub projects: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    pub pinned: Vec<String>,
    pub archived: BTreeSet<String>,
    pub folders: Vec<Folder>,
    pub sort: Sort,
    /// The order of [`Sort::Custom`]. Projects it does not know come first.
    order: Vec<String>,
    /// When each project was opened last, in seconds since 1970.
    opened: BTreeMap<String, u64>,
}

/// What the sidebar lists. A pinned project is listed there only, also if it is in a folder.
#[derive(Debug, Default, PartialEq)]
pub struct Sections<'a> {
    pub pinned_folders: Vec<(&'a Folder, Vec<&'a Entry>)>,
    pub pinned: Vec<&'a Entry>,
    pub folders: Vec<(&'a Folder, Vec<&'a Entry>)>,
    pub others: Vec<&'a Entry>,
}

impl Shelf {
    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned.iter().any(|p| p == id)
    }

    pub fn is_archived(&self, id: &str) -> bool {
        self.archived.contains(id)
    }

    pub fn folder(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    /// The folder a project is in.
    pub fn folder_of(&self, project: &str) -> Option<&Folder> {
        self.folders
            .iter()
            .find(|f| f.projects.iter().any(|p| p == project))
    }

    /// Every project, archived or not, in the chosen order.
    pub fn sorted<'a>(&self, entries: &'a [Entry]) -> Vec<&'a Entry> {
        let mut sorted: Vec<_> = entries.iter().collect();
        // Stable, so equal ones stay with the last edited first.
        sorted.sort_by_key(|e| std::cmp::Reverse(e.modified));
        match self.sort {
            Sort::Edited => {}
            Sort::Opened => {
                let opened = |e: &&Entry| self.opened.get(&e.id).copied().unwrap_or(0);
                sorted.sort_by_key(|e| std::cmp::Reverse(opened(e)));
            }
            Sort::Created => sorted.sort_by_key(|e| std::cmp::Reverse(created(&e.id))),
            Sort::Name => sorted.sort_by_key(|e| name(e).to_lowercase()),
            Sort::Custom => {
                let place = |e: &&Entry| self.order.iter().position(|id| *id == e.id);
                sorted.sort_by_key(place);
            }
        }
        sorted
    }

    pub fn sections<'a>(&'a self, entries: &'a [Entry]) -> Sections<'a> {
        let mut sections = Sections::default();
        let mut inside: BTreeMap<&str, Vec<&Entry>> = BTreeMap::new();
        for entry in self.sorted(entries) {
            if self.is_archived(&entry.id) {
                continue;
            }
            if self.is_pinned(&entry.id) {
                sections.pinned.push(entry);
            } else if let Some(folder) = self.folder_of(&entry.id) {
                inside.entry(&folder.id).or_default().push(entry);
            } else {
                sections.others.push(entry);
            }
        }
        for folder in &self.folders {
            let projects = inside.remove(folder.id.as_str()).unwrap_or_default();
            match folder.pinned {
                true => sections.pinned_folders.push((folder, projects)),
                false => sections.folders.push((folder, projects)),
            }
        }
        sections
    }

    pub fn archived<'a>(&self, entries: &'a [Entry]) -> Vec<&'a Entry> {
        let mut sorted = self.sorted(entries);
        sorted.retain(|e| self.is_archived(&e.id));
        sorted
    }

    pub fn toggle_pin(&mut self, id: &str) {
        if let Some(folder) = self.folders.iter_mut().find(|f| f.id == id) {
            folder.pinned ^= true;
        } else if self.is_pinned(id) {
            self.pinned.retain(|p| p != id);
        } else {
            self.pinned.push(id.into());
        }
    }

    /// An archived project keeps its folder but is no longer pinned.
    pub fn toggle_archived(&mut self, id: &str) {
        if !self.archived.remove(id) {
            self.pinned.retain(|p| p != id);
            self.archived.insert(id.into());
        }
    }

    pub fn opened(&mut self, id: &str, seconds: u64) {
        self.opened.insert(id.into(), seconds);
    }

    /// Adds an empty folder and returns its id.
    pub fn add_folder(&mut self, name: &str) -> String {
        let number = |f: &Folder| f.id.strip_prefix(FOLDER)?.parse::<u32>().ok();
        let last = self.folders.iter().filter_map(number).max().unwrap_or(0);
        let id = format!("{FOLDER}{}", last + 1);
        self.folders.insert(
            0,
            Folder {
                id: id.clone(),
                name: name.into(),
                open: true,
                pinned: false,
                projects: Vec::new(),
            },
        );
        id
    }

    /// Takes a folder away. Its projects go back to the list.
    pub fn remove_folder(&mut self, id: &str) {
        self.folders.retain(|f| f.id != id);
    }

    pub fn rename_folder(&mut self, id: &str, name: &str) {
        if let Some(folder) = self.folders.iter_mut().find(|f| f.id == id) {
            folder.name = name.into();
        }
    }

    pub fn toggle_folder(&mut self, id: &str) {
        if let Some(folder) = self.folders.iter_mut().find(|f| f.id == id) {
            folder.open ^= true;
        }
    }

    /// Puts a project into a folder, or back into the list.
    pub fn put(&mut self, project: &str, folder: Option<&str>) {
        for each in &mut self.folders {
            each.projects.retain(|p| p != project);
            if folder == Some(each.id.as_str()) {
                each.projects.push(project.into());
                each.open = true;
            }
        }
    }

    /// Puts a project where `at` is, as a drop on its row does: into the same folder, or among
    /// the pinned ones, and before it. That makes the order the person's own.
    pub fn place(&mut self, project: &str, at: &str, entries: &[Entry]) {
        if project == at {
            return;
        }
        let order = self.sorted(entries).into_iter().map(|e| e.id.clone());
        self.order = order.filter(|id| id != project).collect();
        let place = self.order.iter().position(|id| id == at);
        self.order
            .insert(place.unwrap_or(self.order.len()), project.into());
        self.sort = Sort::Custom;
        if self.is_pinned(at) {
            if !self.is_pinned(project) {
                self.pinned.push(project.into());
            }
        } else {
            self.pinned.retain(|p| p != project);
            let folder = self.folder_of(at).map(|f| f.id.clone());
            self.put(project, folder.as_deref());
        }
    }

    /// Drops what is known about projects that are gone for good.
    pub fn forget(&mut self, id: &str) {
        self.pinned.retain(|p| p != id);
        self.order.retain(|p| p != id);
        self.archived.remove(id);
        self.opened.remove(id);
        self.put(id, None);
    }
}

/// When a project was made, in milliseconds since 1970: its id says so.
fn created(id: &str) -> u64 {
    let number = id.rsplit('-').next().and_then(|n| n.parse().ok());
    number.unwrap_or(0)
}

pub fn name(entry: &Entry) -> &str {
    entry.title.as_deref().unwrap_or(&entry.id)
}

/// Now, in seconds since 1970.
pub fn now() -> u64 {
    UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// Three projects made in the order c, a, b and edited in the order a, b, c.
    fn entries() -> Vec<Entry> {
        let entry = |id: &str, title: &str, edited: u64| Entry {
            id: id.into(),
            title: Some(title.into()),
            modified: UNIX_EPOCH + Duration::from_secs(edited),
        };
        vec![
            entry("project-2", "Apple", 1),
            entry("project-3", "banana", 2),
            entry("project-1", "Cherry", 3),
        ]
    }

    fn names(entries: &[&Entry]) -> String {
        entries.iter().map(|e| &name(e)[..1]).collect()
    }

    #[test]
    fn every_order_has_its_own_first() {
        let entries = entries();
        let mut shelf = Shelf::default();
        shelf.opened("project-3", 9);
        let order = |shelf: &mut Shelf, sort| {
            shelf.sort = sort;
            names(&shelf.sorted(&entries))
        };
        assert_eq!(order(&mut shelf, Sort::Edited), "CbA");
        assert_eq!(order(&mut shelf, Sort::Opened), "bCA");
        assert_eq!(order(&mut shelf, Sort::Created), "bAC");
        assert_eq!(order(&mut shelf, Sort::Name), "AbC");
    }

    #[test]
    fn a_project_is_listed_once() {
        let entries = entries();
        let mut shelf = Shelf::default();
        let folder = shelf.add_folder("Work");
        shelf.put("project-1", Some(&folder));
        shelf.put("project-2", Some(&folder));
        shelf.toggle_pin("project-2");
        let sections = shelf.sections(&entries);
        assert_eq!(names(&sections.pinned), "A");
        assert_eq!(names(&sections.folders[0].1), "C");
        assert_eq!(names(&sections.others), "b");

        shelf.toggle_archived("project-2");
        let sections = shelf.sections(&entries);
        assert!(sections.pinned.is_empty());
        assert_eq!(names(&shelf.archived(&entries)), "A");
        // It comes back to where it was.
        shelf.toggle_archived("project-2");
        assert_eq!(names(&shelf.sections(&entries).folders[0].1), "CA");
    }

    #[test]
    fn a_drop_on_a_row_puts_the_project_before_it() {
        let entries = entries();
        let mut shelf = Shelf::default();
        shelf.place("project-2", "project-3", &entries);
        assert_eq!(shelf.sort, Sort::Custom);
        assert_eq!(names(&shelf.sorted(&entries)), "CAb");

        let folder = shelf.add_folder("Work");
        shelf.put("project-1", Some(&folder));
        shelf.place("project-2", "project-1", &entries);
        assert_eq!(names(&shelf.sections(&entries).folders[0].1), "AC");
        shelf.place("project-2", "project-3", &entries);
        assert_eq!(names(&shelf.sections(&entries).others), "Ab");
    }

    #[test]
    fn projects_outlive_their_folder() {
        let entries = entries();
        let mut shelf = Shelf::default();
        let first = shelf.add_folder("Work");
        let second = shelf.add_folder("Home");
        assert_ne!(first, second);
        shelf.put("project-1", Some(&first));
        shelf.put("project-1", Some(&second));
        assert_eq!(shelf.folder_of("project-1").unwrap().id, second);
        shelf.remove_folder(&second);
        assert_eq!(shelf.sections(&entries).others.len(), 3);
        shelf.forget("project-1");
        assert!(shelf.folder_of("project-1").is_none());
    }
}
