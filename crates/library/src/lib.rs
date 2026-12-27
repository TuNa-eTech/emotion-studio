//! Projects on disk. Each is a folder:
//!
//! ```text
//! project-1766195000000/
//!   AGENTS.md     editing rules shared by the library
//!   .agents/      links to bundled video editing skills
//!   project.json   the document
//!   Cargo.toml     the project is a crate that uses fframes
//!   src/           its scenes written in Rust
//!   assets/        media the project uses
//!   .cache/        anything that can be made again, such as the thumbnail
//! ```
//!
//! The folder's name is the project's id and never changes; the title is in the document.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use emotion_project::{DocumentError, Files, Project, VERSION};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub mod brand;
pub mod dna;
mod index;
mod review;
pub mod skills;
mod source;
pub use index::{LibraryIndex, LibraryItem};

pub use review::{Problem, keep_before, review};
pub use source::{read_scenes as scenes, write_scenes};

const DOCUMENT: &str = "project.json";
const ASSETS: &str = "assets";
const CACHE: &str = ".cache";
/// Where in the cache compiled scenes are.
const PROGRAMS: &str = "scenes";
/// How many folders deep [`Library::find`] looks, and after how many projects it stops.
const DEPTH: usize = 5;
const FOUND: usize = 500;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{source} ({path})")]
    Io { path: PathBuf, source: io::Error },
    #[error("project.json is broken, {source} ({path})")]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error(transparent)]
    Document(#[from] DocumentError),
    #[error("there is no Trash on this system")]
    NoTrash,
}

pub type Result<T> = std::result::Result<T, Error>;

/// A project in a list.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    /// `None` when the document cannot be read.
    pub title: Option<String>,
    pub modified: SystemTime,
}

/// The part of a document every version has.
#[derive(Deserialize)]
struct Head {
    version: u32,
    title: String,
}

/// A project folder outside the library.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    pub title: String,
    pub modified: SystemTime,
}

/// A file in a project's assets folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    pub id: String,
    pub file: String,
}

#[derive(Clone, Debug)]
pub struct Library {
    root: PathBuf,
}

impl Library {
    /// Opens the library in `root`, creating the folder if needed.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root).map_err(at(&root))?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn folder(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    pub fn files(&self, id: &str) -> Files {
        Files {
            assets: self.folder(id).join(ASSETS),
            cache: self.folder(id).join(CACHE),
        }
    }

    pub fn thumbnail(&self, id: &str) -> PathBuf {
        self.folder(id).join(CACHE).join("thumbnail.png")
    }

    /// Every project, the last changed first. Folders without a document are left out.
    pub fn list(&self) -> Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for folder in fs::read_dir(&self.root).map_err(at(&self.root))? {
            let folder = folder.map_err(at(&self.root))?;
            let Ok(id) = folder.file_name().into_string() else {
                continue;
            };
            let document = folder.path().join(DOCUMENT);
            let Ok(modified) = fs::metadata(&document).and_then(|m| m.modified()) else {
                continue;
            };
            let head = fs::read(&document)
                .ok()
                .and_then(|json| serde_json::from_slice::<Head>(&json).ok());
            entries.push(Entry {
                id,
                title: head.map(|h| h.title),
                modified,
            });
        }
        entries.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.id.cmp(&b.id)));
        Ok(entries)
    }

    /// Saves `project` as a new one and returns its id.
    pub fn create(&self, project: &Project) -> Result<String> {
        let id = self.make_folder()?;
        self.save(&id, project)?;
        Ok(id)
    }

    /// Makes the folder of a new project. It is no project until it has a document.
    fn make_folder(&self) -> Result<String> {
        let mut number = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let id = loop {
            let id = format!("project-{number}");
            match fs::create_dir(self.folder(&id)) {
                Ok(()) => break id,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => number += 1,
                Err(e) => return Err(at(&self.folder(&id))(e)),
            }
        };
        for part in [ASSETS, CACHE] {
            let path = self.folder(&id).join(part);
            fs::create_dir_all(&path).map_err(at(&path))?;
        }
        // Missing link support should never prevent creating or importing a video.
        if let Err(e) = self.prepare_skills(&id, false) {
            eprintln!("Could not link project skills for {id}: {e}");
        }
        Ok(id)
    }

    pub fn load(&self, id: &str) -> Result<Project> {
        read(&self.folder(id).join(DOCUMENT))
    }

    /// Replaces the document. A crash leaves the old one or the new one, never half of it.
    pub fn save(&self, id: &str, project: &Project) -> Result<()> {
        let folder = self.folder(id);
        let path = folder.join(DOCUMENT);
        let json = serde_json::to_vec_pretty(project).map_err(|source| Error::Json {
            path: path.clone(),
            source,
        })?;
        // First, as the document tells which scenes there are to show.
        source::write_scenes(&folder, &project.scenes)?;
        replace(&path, &json)
    }

    /// Copies a project with its media and returns the copy's id.
    pub fn duplicate(&self, id: &str, title: impl Into<String>) -> Result<String> {
        let mut project = self.load(id)?;
        project.title = title.into();
        let copy = self.create(&project)?;
        self.copy_parts(&self.folder(id), &copy)?;
        Ok(copy)
    }

    /// The projects in `folder` and in the folders inside it, except those of this library. Hidden
    /// folders are left out, and so is what cannot be read.
    pub fn find(&self, folder: &Path) -> Vec<Found> {
        let own = self.root.canonicalize().unwrap_or(self.root.clone());
        let mut found = Vec::new();
        let mut folders = vec![(folder.to_owned(), 0)];
        while let Some((path, depth)) = folders.pop() {
            if found.len() == FOUND || path.canonicalize().is_ok_and(|path| path == own) {
                continue;
            }
            let document = path.join(DOCUMENT);
            if let (Ok(project), Ok(facts)) = (read(&document), fs::metadata(&document)) {
                found.push(Found {
                    title: project.title,
                    modified: facts.modified().unwrap_or(UNIX_EPOCH),
                    path,
                });
                continue;
            }
            if depth == DEPTH {
                continue;
            }
            // Links are not followed, as they can go in circles.
            let inside = fs::read_dir(&path).into_iter().flatten().flatten();
            let inside = inside.filter(|item| {
                let hidden = item.file_name().as_encoded_bytes().starts_with(b".");
                !hidden && item.file_type().is_ok_and(|kind| kind.is_dir())
            });
            folders.extend(inside.map(|item| (item.path(), depth + 1)));
        }
        found.sort_by(|a, b| {
            b.modified
                .cmp(&a.modified)
                .then_with(|| a.path.cmp(&b.path))
        });
        found
    }

    /// Copies a project from outside the library into it and returns its id.
    pub fn adopt(&self, folder: &Path) -> Result<String> {
        let project = read(&folder.join(DOCUMENT))?;
        let copy = self.make_folder()?;
        let copied = self.copy_parts(folder, &copy);
        // The document comes last, so a copy that is cut short is not taken for a project.
        let copied = copied.and_then(|()| self.save(&copy, &project));
        if let Err(error) = copied {
            // Half a project is worth nothing, and the whole one is still where it was.
            let _ = fs::remove_dir_all(self.folder(&copy));
            return Err(error);
        }
        Ok(copy)
    }

    /// Copies everything but the document. Code that is not a scene is the person's own.
    fn copy_parts(&self, from: &Path, copy: &str) -> Result<()> {
        let to = self.folder(copy);
        for part in [ASSETS, CACHE, source::SOURCE] {
            let from = from.join(part);
            // Code is compiled and drawn, so a link must not bring in other files.
            let links = part != source::SOURCE;
            copy_folder(&from, &to.join(part), links).map_err(at(&from))?;
        }
        // Programs are compiled again from the code, never taken from a folder of somebody else.
        let programs = to.join(CACHE).join(PROGRAMS);
        if programs.is_dir() {
            fs::remove_dir_all(&programs).map_err(at(&programs))?;
        }
        let from = from.join(source::MANIFEST);
        if from.symlink_metadata().is_ok_and(|facts| facts.is_file()) {
            fs::copy(&from, to.join(source::MANIFEST)).map_err(at(&from))?;
        }
        Ok(())
    }

    /// Copies a file into a project's assets, unless the same content is already there. It is named
    /// after the content: the name without its extension is the id for the document.
    pub fn import(&self, id: &str, source: &Path) -> Result<Imported> {
        let content = fingerprint(source).map_err(at(source))?;
        let extension = source.extension().and_then(|e| e.to_str());
        let file = match extension {
            Some(extension) => format!("{content}.{}", extension.to_lowercase()),
            None => content.clone(),
        };
        self.keep(id, &file, source)?;
        Ok(Imported { id: content, file })
    }

    /// Puts an imported file that is gone back, from a copy somewhere else. Returns false, and
    /// does nothing, if `source` has other content.
    pub fn restore(&self, id: &str, imported: &Imported, source: &Path) -> Result<bool> {
        let same = fingerprint(source).map_err(at(source))? == imported.id;
        if same {
            self.keep(id, &imported.file, source)?;
        }
        Ok(same)
    }

    fn keep(&self, id: &str, file: &str, source: &Path) -> Result<()> {
        let folder = self.folder(id).join(ASSETS);
        fs::create_dir_all(&folder).map_err(at(&folder))?;
        let path = folder.join(file);
        if folder.is_symlink() || path.is_symlink() {
            return Err(at(&path)(io::ErrorKind::InvalidInput.into()));
        }
        if !path.exists() {
            // A background download and a normal import can finish together.
            // Keep their writes independent, even in a project with stale part files.
            let mut part = tempfile::NamedTempFile::new_in(&folder).map_err(at(&folder))?;
            let mut input = fs::File::open(source).map_err(at(source))?;
            io::copy(&mut input, &mut part).map_err(at(&path))?;
            part.as_file().sync_all().map_err(at(&path))?;
            if let Err(error) = part.persist_noclobber(&path)
                && (error.error.kind() != io::ErrorKind::AlreadyExists || path.is_symlink())
            {
                return Err(at(&path)(error.error));
            }
        }
        Ok(())
    }

    /// Moves a project to the system's Trash, where the user can get it back.
    #[cfg(target_os = "macos")]
    pub fn trash(&self, id: &str) -> Result<()> {
        use objc2_foundation::{NSFileManager, NSURL};

        let path = self.folder(id);
        let no_path = || at(&path)(io::ErrorKind::InvalidFilename.into());
        let url = NSURL::from_directory_path(&path).ok_or_else(no_path)?;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|e| at(&path)(io::Error::other(e.localizedDescription().to_string())))
    }

    #[cfg(not(target_os = "macos"))]
    pub fn trash(&self, _: &str) -> Result<()> {
        Err(Error::NoTrash)
    }
}

fn at(path: &Path) -> impl Fn(io::Error) -> Error {
    move |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

/// Replaces a file. A crash leaves the old one or the new one, never half of it.
fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".new");
    let new = path.with_file_name(name);
    let write = || {
        let mut file = File::create(&new)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&new, path)
    };
    write().map_err(at(path))
}

/// Tells files apart by what is in them.
pub fn fingerprint(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut part = vec![0; 1 << 20];
    loop {
        match file.read(&mut part)? {
            0 => break,
            read => hash.update(&part[..read]),
        }
    }
    let bytes = hash.finalize();
    Ok(bytes[..8].iter().map(|b| format!("{b:02x}")).collect())
}

/// Reads and checks a document.
fn read(path: &Path) -> Result<Project> {
    let json = fs::read(path).map_err(at(path))?;
    let parse = |source| Error::Json {
        path: path.into(),
        source,
    };
    // First, because the rest of a newer document may not parse.
    let head: Head = serde_json::from_slice(&json).map_err(parse)?;
    if head.version > VERSION {
        return Err(DocumentError::Newer(head.version).into());
    }
    let mut project: Project = serde_json::from_slice(&json).map_err(parse)?;
    project.check()?;
    // So far every older version reads as it is.
    project.version = VERSION;
    if let Some(folder) = path.parent() {
        project.scenes = source::read_scenes(folder)?;
    }
    Ok(project)
}

/// Copies files and folders. A missing `from` is an empty one. With `links`, a link to a file is
/// copied as that file, else it is left out.
fn copy_folder(from: &Path, to: &Path, links: bool) -> io::Result<()> {
    fs::create_dir_all(to)?;
    let items = match fs::read_dir(from) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        items => items?,
    };
    for item in items {
        let item = item?;
        let (from, to) = (item.path(), to.join(item.file_name()));
        if item.file_type()?.is_dir() {
            copy_folder(&from, &to, links)?;
        } else if links || item.file_type()?.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("projects")).unwrap();
        (dir, library)
    }

    #[test]
    fn a_project_comes_back_as_it_was_saved() {
        let (_dir, library) = library();
        let mut project = Project::demo();
        let id = library.create(&project).unwrap();
        assert_eq!(library.load(&id).unwrap(), project);

        project.title = "Đổi tên".into();
        library.save(&id, &project).unwrap();
        assert_eq!(library.load(&id).unwrap(), project);
        let mut files: Vec<_> = fs::read_dir(library.folder(&id))
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        assert_eq!(
            files,
            [
                ".agents",
                ".cache",
                ".gitignore",
                "AGENTS.md",
                "Cargo.toml",
                "assets",
                "project.json",
                "src"
            ]
        );
    }

    #[test]
    fn projects_made_at_once_get_their_own_folders() {
        let (_dir, library) = library();
        let ids: std::collections::HashSet<_> = (0..20)
            .map(|_| library.create(&Project::new("x")).unwrap())
            .collect();
        assert_eq!(ids.len(), 20);
    }

    #[test]
    fn the_list_is_newest_first_and_keeps_broken_projects() {
        let (_dir, library) = library();
        let ids =
            ["old", "new", "broken"].map(|title| library.create(&Project::new(title)).unwrap());
        fs::write(library.folder(&ids[2]).join(DOCUMENT), "{ half").unwrap();
        for (id, age) in ids.iter().zip([30, 20, 10]) {
            let file = File::options()
                .write(true)
                .open(library.folder(id).join(DOCUMENT))
                .unwrap();
            let time = SystemTime::now() - std::time::Duration::from_secs(age);
            file.set_modified(time).unwrap();
        }
        fs::create_dir(library.folder("not a project")).unwrap();

        let list = library.list().unwrap();
        let titles: Vec<_> = list.iter().map(|e| e.title.as_deref()).collect();
        assert_eq!(titles, [None, Some("new"), Some("old")]);
        assert!(matches!(library.load(&ids[2]), Err(Error::Json { .. })));
    }

    #[test]
    fn a_document_from_a_newer_app_is_refused_as_such() {
        let (_dir, library) = library();
        let id = library.create(&Project::new("x")).unwrap();
        let json = r#"{"version": 99, "title": "later", "scenes": []}"#;
        fs::write(library.folder(&id).join(DOCUMENT), json).unwrap();
        assert!(matches!(
            library.load(&id),
            Err(Error::Document(DocumentError::Newer(99)))
        ));
    }

    #[test]
    fn an_invalid_document_is_refused() {
        let (_dir, library) = library();
        let mut project = Project::demo();
        project.clips[0].track = "nope".into();
        let id = library.create(&project).unwrap();
        assert!(matches!(library.load(&id), Err(Error::Document(_))));
    }

    #[test]
    fn a_copy_has_the_media_and_its_own_title() {
        let (_dir, library) = library();
        let id = library.create(&Project::demo()).unwrap();
        let nested = library.folder(&id).join("assets/b-roll");
        fs::create_dir(&nested).unwrap();
        fs::write(nested.join("clip.mp4"), "video").unwrap();

        let copy = library.duplicate(&id, "Demo 2").unwrap();
        let media = library.folder(&copy).join("assets/b-roll/clip.mp4");
        assert_eq!(fs::read_to_string(media).unwrap(), "video");
        assert_eq!(library.load(&copy).unwrap().title, "Demo 2");
        assert_eq!(library.load(&id).unwrap().title, "Demo");
    }

    #[test]
    #[cfg(unix)]
    fn imports_ignore_stale_part_links_and_refuse_redirected_destinations() {
        let (dir, library) = library();
        let id = library.create(&Project::new("Media")).unwrap();
        let source = dir.path().join("frame.png");
        fs::write(&source, "content").unwrap();
        let file = format!("{}.png", fingerprint(&source).unwrap());
        let assets = library.files(&id).assets;
        fs::create_dir_all(&assets).unwrap();
        let other = dir.path().join("unrelated");
        fs::write(&other, "unchanged").unwrap();
        std::os::unix::fs::symlink(&other, assets.join(format!(".{file}.part"))).unwrap();
        library.import(&id, &source).unwrap();
        fs::remove_file(assets.join(&file)).unwrap();
        std::os::unix::fs::symlink(&other, assets.join(&file)).unwrap();
        assert!(library.import(&id, &source).is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "unchanged");
    }

    #[test]
    fn the_same_file_is_imported_once_whatever_its_name() {
        let (dir, library) = library();
        let id = library.create(&Project::new("x")).unwrap();
        let write = |name: &str, content: &str| {
            let path = dir.path().join(name);
            fs::write(&path, content).unwrap();
            path
        };
        let first = library.import(&id, &write("Ảnh 1.PNG", "one")).unwrap();
        let again = library.import(&id, &write("copy.png", "one")).unwrap();
        let other = library.import(&id, &write("Ảnh 2.png", "two")).unwrap();
        assert_eq!(first, again);
        assert_ne!(first.id, other.id);
        assert_eq!(first.file, format!("{}.png", first.id));
        let assets = library.files(&id).assets;
        assert_eq!(fs::read_dir(&assets).unwrap().count(), 2);
        assert_eq!(fs::read_to_string(assets.join(&first.file)).unwrap(), "one");
        assert!(library.import(&id, &dir.path().join("gone.png")).is_err());

        // Only the same content can take the place of a file that is gone.
        fs::remove_file(assets.join(&first.file)).unwrap();
        let wrong = library.restore(&id, &first, &write("a.png", "three"));
        assert!(!wrong.unwrap());
        assert_eq!(fs::read_dir(&assets).unwrap().count(), 1);
        assert!(
            library
                .restore(&id, &first, &write("b.png", "one"))
                .unwrap()
        );
        assert_eq!(fs::read_to_string(assets.join(first.file)).unwrap(), "one");
    }

    #[test]
    fn v1_and_v2_documents_open_with_empty_folders() {
        let (_dir, library) = library();
        let id = library.create(&Project::demo()).unwrap();
        let path = library.folder(&id).join(DOCUMENT);
        let mut json: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        json.as_object_mut().unwrap().remove("folders");
        for version in [2, 1] {
            json["version"] = version.into();
            if version == 1 {
                json.as_object_mut().unwrap().remove("assets");
            }
            fs::write(&path, json.to_string()).unwrap();
            assert_eq!(library.load(&id).unwrap(), Project::demo());
        }
    }

    #[test]
    fn older_documents_open_without_a_cover_and_copies_keep_theirs() {
        use emotion_project::{Cover, Post};

        let (_dir, library) = library();
        let mut project = Project::demo();
        let id = library.create(&project).unwrap();
        let path = library.folder(&id).join(DOCUMENT);
        let json = fs::read(&path).unwrap();
        let mut json: serde_json::Value = serde_json::from_slice(&json).unwrap();
        for part in ["cover", "post"] {
            json.as_object_mut().unwrap().remove(part).unwrap();
        }
        json["version"] = 4.into();
        fs::write(&path, json.to_string()).unwrap();
        assert_eq!(library.load(&id).unwrap(), project);

        project.cover = Some(Cover {
            frame: 45,
            ..Cover::default()
        });
        project.post = Post {
            title: "Dựng video bằng Rust".into(),
            description: "Dòng một\nDòng hai".into(),
        };
        library.save(&id, &project).unwrap();
        // An app that would drop them must not open the file.
        let head: Head = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(head.version, VERSION);
        let copy = library.duplicate(&id, "Copy").unwrap();
        let adopted = library.adopt(&library.folder(&id)).unwrap();
        for id in [id, copy, adopted] {
            let read = library.load(&id).unwrap();
            assert_eq!(
                (read.cover, read.post),
                (project.cover.clone(), project.post.clone())
            );
        }
    }

    #[test]
    fn projects_elsewhere_are_found_and_copied() {
        let (dir, library) = library();
        library.create(&Project::new("Mine")).unwrap();
        let other = Library::open(dir.path().join("old/films")).unwrap();
        let id = other.create(&Project::demo()).unwrap();
        fs::write(other.folder(&id).join(ASSETS).join("a.png"), "picture").unwrap();
        fs::create_dir_all(dir.path().join("old/broken")).unwrap();
        fs::write(dir.path().join("old/broken").join(DOCUMENT), "{}").unwrap();

        let found = library.find(dir.path());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, other.folder(&id));

        let copy = library.adopt(&found[0].path).unwrap();
        assert_eq!(library.load(&copy).unwrap(), other.load(&id).unwrap());
        assert!(library.folder(&copy).join(ASSETS).join("a.png").exists());
        assert!(library.adopt(&dir.path().join("old/broken")).is_err());
        assert_eq!(library.list().unwrap().len(), 2);
    }
}
