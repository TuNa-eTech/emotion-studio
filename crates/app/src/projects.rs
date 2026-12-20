//! The project list: what the sidebar shows and does.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use emotion_library::{Entry, Library};
use emotion_project::{Files, Project};
use rune::TextEdit;
use rune::image::{Pixels, png_rgba_bytes};

use crate::saver::{Done, Saver};
use crate::shelf::{self, Shelf};

/// Puts the library somewhere else, for tests.
const FOLDER: &str = "EMOTION_STUDIO_LIBRARY";

pub struct Projects {
    library: Library,
    pub saver: Saver,
    /// The last changed first.
    pub entries: Vec<Entry>,
    pub shelf: Shelf,
    /// Id of the project in the editor.
    pub open: String,
    /// The project or folder whose name is being typed.
    pub renaming: Option<(String, TextEdit)>,
    thumbnails: HashMap<String, Pixels>,
    /// The last thing that went wrong, until something works again.
    pub problem: Option<String>,
}

impl Projects {
    /// Opens the library and a project in it: `last` if it still works, else the newest that
    /// does, else a new one.
    pub fn open(last: Option<String>, shelf: Shelf) -> emotion_library::Result<(Self, Project)> {
        let library = Library::open(folder())?;
        if library.list()?.is_empty() {
            library.create(&Project::demo())?;
        }
        let entries = library.list()?;
        let first = last
            .into_iter()
            .chain(entries.iter().map(|e| e.id.clone()))
            .find_map(|id| Some((library.load(&id).ok()?, id)));
        let (project, open) = match first {
            Some(found) => found,
            None => {
                let project = Project::new(NEW);
                let id = library.create(&project)?;
                (project, id)
            }
        };
        let mut projects = Self {
            saver: Saver::spawn(library.clone()),
            library,
            entries: Vec::new(),
            shelf,
            open,
            renaming: None,
            thumbnails: HashMap::new(),
            problem: None,
        };
        projects.refresh();
        for entry in &projects.entries {
            let id = &entry.id;
            if !projects.thumbnails.contains_key(id) && entry.title.is_some() {
                projects.saver.draw_thumbnail(id);
            }
        }
        Ok((projects, project))
    }

    /// Reads the list again.
    fn refresh(&mut self) {
        match self.library.list() {
            Ok(entries) => self.entries = entries,
            Err(error) => self.problem = Some(error.to_string()),
        }
        self.thumbnails
            .retain(|id, _| self.entries.iter().any(|e| &e.id == id));
        let missing: Vec<_> = self
            .entries
            .iter()
            .filter(|e| !self.thumbnails.contains_key(&e.id))
            .map(|e| e.id.clone())
            .collect();
        for id in missing {
            self.load_thumbnail(&id);
        }
    }

    fn load_thumbnail(&mut self, id: &str) {
        let png = std::fs::read(self.library.thumbnail(id)).ok();
        if let Some((width, height, rgba)) = png.as_deref().and_then(png_rgba_bytes) {
            self.thumbnails
                .insert(id.into(), Pixels::from_rgba(width, height, rgba));
        }
    }

    pub fn thumbnail(&self, id: &str) -> Option<&Pixels> {
        self.thumbnails.get(id)
    }

    /// Lists projects that were just copied into the library.
    pub fn take_in(&mut self, new: &[String]) {
        self.refresh();
        for id in new {
            if !self.thumbnails.contains_key(id) {
                self.saver.draw_thumbnail(id);
            }
        }
    }

    /// Saves the open project in the background. Its row moves to the top at once.
    pub fn save(&mut self, project: Arc<Project>) {
        self.saver.save(&self.open, project.clone());
        if let Some(index) = self.entries.iter().position(|e| e.id == self.open) {
            let mut entry = self.entries.remove(index);
            entry.title = Some(project.title.clone());
            entry.modified = SystemTime::now();
            self.entries.insert(0, entry);
        }
    }

    /// Writes a file beside the open project's document, in the background.
    pub fn save_beside(&self, name: &str, bytes: Vec<u8>) {
        let path = self.library.folder(&self.open).join(name);
        self.saver.write(path, bytes);
    }

    /// Takes in what the saver finished. Returns whether something on screen changed.
    pub fn poll(&mut self) -> bool {
        let done: Vec<_> = self.saver.done().collect();
        let mut changed = false;
        for done in done {
            match done {
                Done::Saved(Ok(())) => changed |= self.problem.take().is_some(),
                Done::Saved(Err(error)) => {
                    self.problem = Some(format!("Couldn't save: {error}"));
                    changed = true;
                }
                Done::Thumbnail(id) => {
                    self.load_thumbnail(&id);
                    changed = true;
                }
            }
        }
        changed
    }

    /// Makes `id` the open project and returns it, unless it cannot be read.
    pub fn switch(&mut self, id: &str) -> Option<Project> {
        let project = self.library.load(id);
        let project = self.tell("Couldn't open the project", project)?;
        self.open = id.into();
        self.shelf.opened(id, shelf::now());
        Some(project)
    }

    /// Creates an empty project and returns its id.
    pub fn create(&mut self, title: &str) -> Option<String> {
        let titles = self.entries.iter().filter_map(|e| e.title.as_deref());
        let project = Project::new(free_title(title, titles));
        let id = self.library.create(&project);
        let id = self.tell("Couldn't create a project", id)?;
        self.refresh();
        self.saver.draw_thumbnail(&id);
        Some(id)
    }

    /// Copies a project that has no unsaved changes.
    pub fn duplicate(&mut self, id: &str) {
        let Some(title) = self.title(id) else { return };
        let titles = self.entries.iter().filter_map(|e| e.title.as_deref());
        let copy = self.library.duplicate(id, free_title(&title, titles));
        self.tell("Couldn't duplicate the project", copy);
        self.refresh();
    }

    /// Changes the title of a project that is not open.
    pub fn rename(&mut self, id: &str, title: &str) {
        let renamed = self.library.load(id).and_then(|mut project| {
            project.title = title.into();
            self.library.save(id, &project)
        });
        self.tell("Couldn't rename the project", renamed);
        self.refresh();
    }

    pub fn library(&self) -> &Library {
        &self.library
    }

    /// Where the files of the open project are.
    pub fn files(&self) -> Files {
        self.library.files(&self.open)
    }

    /// Moves a project to the Trash. Returns whether it is gone.
    pub fn trash(&mut self, id: &str) -> bool {
        let trashed = self.library.trash(id);
        let gone = self
            .tell("Couldn't move the project to the Trash", trashed)
            .is_some();
        if gone {
            self.shelf.forget(id);
        }
        self.refresh();
        gone
    }

    pub fn title(&self, id: &str) -> Option<String> {
        self.entries.iter().find(|e| e.id == id)?.title.clone()
    }

    /// Shows a failure in the header.
    fn tell<T>(&mut self, what: &str, result: emotion_library::Result<T>) -> Option<T> {
        match result {
            Ok(value) => {
                self.problem = None;
                Some(value)
            }
            Err(error) => {
                tracing::warn!(%error, what);
                self.problem = Some(format!("{what}: {error}"));
                None
            }
        }
    }
}

pub const NEW: &str = "New project";

fn folder() -> PathBuf {
    if let Some(folder) = std::env::var_os(FOLDER) {
        return folder.into();
    }
    if rune::is_headless() {
        // Snapshots must not show or change this machine's projects.
        let name = format!("emotion-studio-{}", std::process::id());
        return std::env::temp_dir().join(name);
    }
    let home = std::env::home_dir().unwrap_or_default();
    home.join("Movies").join("Emotion Studio")
}

/// `title`, or `title 2`, `title 3`... when it is taken.
fn free_title<'a>(title: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: Vec<_> = taken.collect();
    let base = match title.rsplit_once(' ') {
        Some((base, number)) if number.parse::<u32>().is_ok() => base,
        _ => title,
    };
    std::iter::once(title.to_owned())
        .chain((2..).map(|n| format!("{base} {n}")))
        .find(|t| !taken.contains(&t.as_str()))
        .unwrap_or_default()
}

/// "1 step", "2 steps".
pub fn count(number: u64, name: &str) -> String {
    let end = if number == 1 { "" } else { "s" };
    format!("{number} {name}{end}")
}

/// How long ago, in one unit: "15 hours ago".
pub fn age(since: SystemTime, now: SystemTime) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let passed = now.duration_since(since).unwrap_or(Duration::ZERO);
    let passed = passed.as_secs();
    let units = [
        (365 * DAY, "year"),
        (30 * DAY, "month"),
        (DAY, "day"),
        (HOUR, "hour"),
        (MINUTE, "minute"),
    ];
    match units.iter().find(|(unit, _)| passed >= *unit) {
        Some((unit, name)) => format!("{} ago", count(passed / unit, name)),
        None => "Just now".into(),
    }
}

/// The same where there is little room: "15h", or "now".
pub fn short_age(since: SystemTime, now: SystemTime) -> String {
    let long = age(since, now);
    let mut words = long.split(' ');
    match (words.next(), words.next()) {
        (Some(number), Some(unit)) if number.parse::<u32>().is_ok() => {
            let unit = if unit.starts_with("mo") {
                "mo"
            } else {
                &unit[..1]
            };
            format!("{number}{unit}")
        }
        _ => "now".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_use_one_unit() {
        let now = SystemTime::now();
        let ago = |seconds| age(now - Duration::from_secs(seconds), now);
        assert_eq!(ago(59), "Just now");
        assert_eq!(ago(60), "1 minute ago");
        assert_eq!(ago(15 * 3600), "15 hours ago");
        assert_eq!(ago(29 * 86400), "29 days ago");
        assert_eq!(ago(364 * 86400), "12 months ago");
        assert_eq!(ago(800 * 86400), "2 years ago");
        let short = |seconds| short_age(now - Duration::from_secs(seconds), now);
        assert_eq!(short(5), "now");
        assert_eq!(short(90), "1m");
        assert_eq!(short(15 * 3600), "15h");
        assert_eq!(short(70 * 86400), "2mo");
        assert_eq!(age(now + Duration::from_secs(5), now), "Just now");
    }

    #[test]
    fn a_taken_title_gets_the_next_free_number() {
        let free = |title, taken: &[&'static str]| free_title(title, taken.iter().copied());
        assert_eq!(free("Demo", &[]), "Demo");
        assert_eq!(free("Demo", &["Demo"]), "Demo 2");
        assert_eq!(free("Demo 2", &["Demo", "Demo 2"]), "Demo 3");
        assert_eq!(
            free("New project", &["New project", "New project 3"]),
            "New project 2"
        );
    }
}
