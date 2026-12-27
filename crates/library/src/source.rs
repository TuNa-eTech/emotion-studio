//! The Rust side of a project's folder. It is a crate that Cargo builds on its own:
//!
//! ```text
//! Cargo.toml          depends on fframes and on the engine of this app
//! src/main.rs         starts the engine
//! src/scenes/mod.rs   lists the scenes
//! src/scenes/bars.rs  a scene, written by the person or an agent
//! ```

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use emotion_project::{OURS, Project, Scenes, crate_files, is_scene_name};
use sha2::{Digest, Sha256};

use crate::{CACHE, DOCUMENT, Error, Result, at, replace};

pub(crate) const SOURCE: &str = "src";
pub(crate) const MANIFEST: &str = "Cargo.toml";
const SCENES: &str = "scenes";
/// The longest scene that is read. Code is never this long.
const LONGEST: u64 = 1 << 20;
/// How many replaced scenes stay in the cache.
const OLD: usize = 100;

fn check_size(path: &Path, size: u64) -> Result<()> {
    if size > LONGEST {
        return Err(at(path)(io::Error::new(
            io::ErrorKind::InvalidData,
            "Scene exceeds 1 MiB",
        )));
    }
    Ok(())
}

/// The scenes in a project's folder. Other files there are left alone.
pub fn read_scenes(folder: &Path) -> Result<Scenes> {
    let home = folder.join(SOURCE).join(SCENES);
    let mut scenes = Scenes::new();
    // A link could bring in files from anywhere, so none is followed.
    let real = |path: &Path| path.symlink_metadata().is_ok_and(|facts| facts.is_dir());
    if !real(&folder.join(SOURCE)) || !real(&home) {
        return Ok(scenes);
    }
    let items = fs::read_dir(&home).map_err(at(&home))?;
    for item in items {
        let path = item.map_err(at(&home))?.path();
        let name = path.file_stem().and_then(|name| name.to_str());
        let Some(name) = name.filter(|name| is_scene_name(name)) else {
            continue;
        };
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let facts = path.symlink_metadata().map_err(at(&path))?;
        if !facts.is_file() {
            continue;
        }
        check_size(&path, facts.len())?;
        let source = fs::read_to_string(&path).map_err(at(&path))?;
        check_size(&path, source.len() as u64)?;
        scenes.insert(name.into(), source.into());
    }
    Ok(scenes)
}

// Published before changing sources and removed after the document commit. The
// lock distinguishes a live writer from a process that stopped mid-save.
const JOURNAL: &str = ".studio-save";

#[derive(serde::Serialize, serde::Deserialize)]
struct Pending {
    before: std::collections::BTreeMap<String, String>,
    after: String,
}

fn validate(folder: &Path, scenes: &Scenes) -> Result<()> {
    for (name, code) in scenes {
        if !is_scene_name(name) {
            return Err(emotion_project::DocumentError::SceneName(name.clone()).into());
        }
        check_size(
            &folder.join(format!("src/scenes/{name}.rs")),
            code.len() as u64,
        )?;
    }
    Ok(())
}

fn digest(json: &[u8], scenes: &Scenes) -> String {
    let mut hash = Sha256::new();
    hash.update(Sha256::digest(json));
    for (name, code) in scenes {
        hash.update(Sha256::digest(name));
        hash.update(Sha256::digest(code.as_bytes()));
    }
    format!("{:x}", hash.finalize())
}

impl Pending {
    fn begin(folder: &Path, old: &Scenes, new: &Scenes, json: &[u8]) -> Result<fs::File> {
        let path = folder.join(JOURNAL);
        let pending = Self {
            before: old
                .iter()
                .map(|(k, v)| (k.clone(), v.to_string()))
                .collect(),
            after: digest(json, new),
        };
        let mut tmp = tempfile::NamedTempFile::new_in(folder).map_err(at(folder))?;
        tmp.as_file().lock().map_err(at(&path))?;
        serde_json::to_writer(&mut tmp, &pending)
            .map_err(io::Error::other)
            .map_err(at(&path))?;
        tmp.as_file().sync_all().map_err(at(&path))?;
        tmp.persist_noclobber(&path).map_err(|e| at(&path)(e.error))
    }
}

/// On restart, keep a fully published save, otherwise restore the previous
/// sources. project.json itself is always replaced last, in one rename.
pub(super) fn recover(folder: &Path) -> Result<()> {
    let path = folder.join(JOURNAL);
    let mut file = match fs::OpenOptions::new().read(true).write(true).open(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        r => r.map_err(at(&path))?,
    };
    if path.is_symlink() || !file.metadata().map_err(at(&path))?.is_file() {
        return Err(at(&path)(io::ErrorKind::InvalidInput.into()));
    }
    file.lock().map_err(at(&path))?;
    if !path.try_exists().map_err(at(&path))? {
        return Ok(());
    }
    let pending: Pending = serde_json::from_reader(&mut file).map_err(|source| Error::Json {
        path: path.clone(),
        source,
    })?;
    let current = read_scenes(folder)?;
    let document = folder.join(DOCUMENT);
    let json = match fs::read(&document) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        r => r.map_err(at(&document))?,
    };
    if pending.after == digest(&json, &current) {
        // A source-only edit can match before mod.rs was regenerated.
        write_scenes(folder, &current, &current)?;
    } else {
        let previous: Scenes = pending
            .before
            .into_iter()
            .map(|(k, v)| (k, v.into()))
            .collect();
        validate(folder, &previous)?;
        write_scenes(folder, &previous, &current)?;
    }
    fs::remove_file(&path).map_err(at(&path))
}

/// The app and the agent publish the same set of files.
pub fn save_project(folder: &Path, project: &Project) -> Result<()> {
    recover(folder)?;
    let path = folder.join(DOCUMENT);
    let json = serde_json::to_vec_pretty(project).map_err(|source| Error::Json {
        path: path.clone(),
        source,
    })?;
    let scenes = &project.scenes;
    validate(folder, scenes)?;
    let old = read_scenes(folder)?;
    // Stage the document before touching any code. Never open a leftover link.
    let mut tmp = tempfile::NamedTempFile::new_in(folder).map_err(at(folder))?;
    tmp.write_all(&json).map_err(at(&path))?;
    tmp.as_file().sync_all().map_err(at(&path))?;
    publish(folder, &old, scenes, &json, || {
        tmp.persist(&path).map(drop).map_err(|e| at(&path)(e.error))
    })
}

fn publish(
    folder: &Path,
    old: &Scenes,
    scenes: &Scenes,
    json: &[u8],
    commit: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let journal = (old != scenes)
        .then(|| Pending::begin(folder, old, scenes, json))
        .transpose()?;
    let saved = write_scenes(folder, scenes, old).and_then(|()| commit());
    if let Some(_lock) = journal {
        if saved.is_err() {
            // A known failure must roll back even when only the code changed
            // and the existing document already matches the staged bytes.
            write_scenes(folder, old, &read_scenes(folder)?)?;
        }
        // A leftover journal can be reconciled on the next load or save.
        // Do not report a failed save after the document was committed.
        let _ = fs::remove_file(folder.join(JOURNAL));
    }
    saved
}

/// Makes the folder a crate with these scenes. Code that goes away stays in the cache for a while,
/// as somebody may have written it in another program.
fn write_scenes(folder: &Path, scenes: &Scenes, known: &Scenes) -> Result<()> {
    let source = folder.join(SOURCE);
    let home = source.join(SCENES);
    for path in [&source, &home] {
        match fs::create_dir(path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            made => made.map_err(at(path))?,
        }
        if !path.symlink_metadata().map_err(at(path))?.is_dir() {
            return Err(at(path)(io::ErrorKind::InvalidInput.into()));
        }
    }
    for (name, old) in known {
        let new = scenes.get(name);
        if new == Some(old) {
            continue;
        }
        put_aside(folder, name, old)?;
        if new.is_none() {
            let path = home.join(format!("{name}.rs"));
            fs::remove_file(&path).map_err(at(&path))?;
        }
    }
    for (name, new) in scenes
        .iter()
        .filter(|(name, new)| known.get(*name) != Some(*new))
    {
        replace(&home.join(format!("{name}.rs")), new.as_bytes())?;
    }
    for (file, text) in crate_files(scenes) {
        keep(&folder.join(file), &text)?;
    }
    let ignore = folder.join(".gitignore");
    if ignore.symlink_metadata().is_err() {
        replace(&ignore, b"/target\n/.cache\n")?;
    }
    Ok(())
}

/// Writes a file unless somebody took it over.
fn keep(path: &Path, text: &str) -> Result<()> {
    match fs::read_to_string(path) {
        Ok(old) if old == text || !old.lines().next().is_some_and(|l| l.ends_with(OURS)) => Ok(()),
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(at(path)(e)),
        _ => replace(path, text.as_bytes()),
    }
}

fn put_aside(folder: &Path, name: &str, source: &str) -> Result<()> {
    let home = folder.join(CACHE).join("old-scenes");
    fs::create_dir_all(&home).map_err(at(&home))?;
    let hash: String = Sha256::digest(source)[..4]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    replace(&home.join(format!("{name}-{hash}.rs")), source.as_bytes())?;

    let items = fs::read_dir(&home).map_err(at(&home))?.flatten();
    let mut old: Vec<_> = items
        .filter_map(|item| Some((item.metadata().ok()?.modified().ok()?, item.path())))
        .collect();
    old.sort();
    let much = old.len().saturating_sub(OLD);
    for (_, path) in &old[..much] {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Library;
    use emotion_project::{Edit, Project};

    fn set(project: &mut Project, name: &str, source: Option<&str>) {
        let edit = Edit::SetScene {
            name: name.into(),
            source: source.map(Into::into),
        };
        project.apply(edit).unwrap();
    }

    #[test]
    fn failed_save_keeps_code_and_document_together() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let mut old = Project::new("Old");
        set(&mut old, "bars", Some("// old"));
        let id = library.create(&old).unwrap();
        let folder = library.folder(&id);
        let mut new = Project::new("New");
        set(&mut new, "other", Some("// new"));
        let json = serde_json::to_vec_pretty(&new).unwrap();
        assert!(
            publish(&folder, &old.scenes, &new.scenes, &json, || {
                assert_eq!(read_scenes(&folder).unwrap(), new.scenes);
                Err(at(&folder)(io::ErrorKind::StorageFull.into()))
            })
            .is_err()
        );
        assert_eq!(library.load(&id).unwrap(), old);

        // The JSON may be byte-identical when the edit only changes code.
        let unchanged = serde_json::to_vec_pretty(&old).unwrap();
        assert!(
            publish(&folder, &old.scenes, &new.scenes, &unchanged, || {
                Err(at(&folder)(io::ErrorKind::StorageFull.into()))
            })
            .is_err()
        );
        assert_eq!(library.load(&id).unwrap(), old);

        // Simulate a process exiting after replacing sources but before the final rename.
        let lock = Pending::begin(&folder, &old.scenes, &new.scenes, &json).unwrap();
        write_scenes(&folder, &new.scenes, &old.scenes).unwrap();
        drop(lock);
        assert_eq!(library.load(&id).unwrap(), old);
        assert!(
            fs::read_to_string(folder.join("src/scenes/mod.rs"))
                .unwrap()
                .contains("pub mod bars;")
        );
        // If the rename already succeeded, reopening must keep both new halves.
        let lock = Pending::begin(&folder, &old.scenes, &new.scenes, &json).unwrap();
        write_scenes(&folder, &new.scenes, &old.scenes).unwrap();
        replace(&folder.join(DOCUMENT), &json).unwrap();
        drop(lock);
        assert_eq!(library.load(&id).unwrap(), new);
    }

    #[test]
    fn oversized_scene_is_not_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let mut project = Project::new("Film");
        let mut text = "x".repeat(LONGEST as usize);
        set(&mut project, "bars", Some(&text));
        let id = library.create(&project).unwrap();
        assert_eq!(library.load(&id).unwrap(), project);
        text.push('x');
        let path = library.folder(&id).join("src/scenes/bars.rs");
        fs::write(&path, &text).unwrap();
        assert!(library.load(&id).is_err());
        assert!(library.save(&id, &project).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        set(&mut project, "bars", Some(&text));
        assert!(library.create(&project).is_err());
    }

    #[test]
    fn a_new_project_is_a_crate() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let id = library.create(&Project::new("Film")).unwrap();
        let read = |file: &str| fs::read_to_string(library.folder(&id).join(file)).unwrap();
        assert!(read("Cargo.toml").contains("fframes = "));
        assert!(read("src/main.rs").contains("emotion_engine::run"));
        assert!(read("src/scenes/mod.rs").contains("emotion_engine::scenes!"));
        assert!(read(".gitignore").contains("/target"));
    }

    #[test]
    fn scenes_are_saved_read_and_removed_with_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let mut project = Project::new("Film");
        set(&mut project, "bars", Some("// 1"));
        set(&mut project, "waves", Some("// w"));
        let id = library.create(&project).unwrap();
        assert_eq!(library.load(&id).unwrap(), project);
        let home = library.folder(&id).join("src/scenes");
        let list = || fs::read_to_string(home.join("mod.rs")).unwrap();
        assert!(list().contains("pub mod bars;\npub mod waves;\n"));

        // The copy has them too, and changing it leaves the first alone.
        let copy = library.duplicate(&id, "Copy").unwrap();
        assert_eq!(library.load(&copy).unwrap().scenes, project.scenes);

        set(&mut project, "bars", None);
        library.save(&id, &project).unwrap();
        assert_eq!(library.load(&id).unwrap(), project);
        assert!(!home.join("bars.rs").exists());
        assert!(!list().contains("bars;"));
        assert_eq!(library.load(&copy).unwrap().scenes.len(), 2);
    }

    #[test]
    fn code_written_elsewhere_is_never_lost() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let mut project = Project::new("Film");
        set(&mut project, "bars", Some("// ours"));
        let id = library.create(&project).unwrap();
        let folder = library.folder(&id);
        fs::write(folder.join("src/scenes/bars.rs"), "// theirs").unwrap();
        fs::write(folder.join("src/scenes/Notes.txt"), "keep").unwrap();
        fs::write(folder.join("src/main.rs"), "// their main").unwrap();
        library.save(&id, &project).unwrap();

        let old = fs::read_dir(folder.join(".cache/old-scenes")).unwrap();
        let old: Vec<_> = old.map(|f| fs::read(f.unwrap().path()).unwrap()).collect();
        assert_eq!(old, [b"// theirs"]);
        assert!(folder.join("src/scenes/Notes.txt").exists());
        let main = fs::read_to_string(folder.join("src/main.rs")).unwrap();
        assert_eq!(main, "// their main");
        assert_eq!(library.load(&id).unwrap(), project);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_neither_read_nor_written_through() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let mut project = Project::new("Film");
        let id = library.create(&project).unwrap();
        let secret = dir.path().join("secret.rs");
        fs::write(&secret, "secret").unwrap();
        symlink(&secret, library.folder(&id).join("src/scenes/bars.rs")).unwrap();
        assert!(library.load(&id).unwrap().scenes.is_empty());
        let copy = library.duplicate(&id, "Copy").unwrap();
        let copied = library.folder(&copy).join("src/scenes/bars.rs");
        assert!(copied.symlink_metadata().is_err());

        set(&mut project, "bars", Some("// new"));
        library.save(&id, &project).unwrap();
        assert_eq!(library.load(&id).unwrap(), project);
        assert_eq!(fs::read_to_string(&secret).unwrap(), "secret");
    }

    #[test]
    fn a_copy_compiles_its_own_scenes() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let id = library.create(&Project::new("Film")).unwrap();
        let program = Path::new(".cache/scenes/abc/film");
        let theirs = library.folder(&id).join(program);
        fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        fs::write(&theirs, "a program from somebody else").unwrap();
        fs::write(library.folder(&id).join(".cache/peaks"), "kept").unwrap();
        for copy in [
            library.duplicate(&id, "Copy").unwrap(),
            library.adopt(&library.folder(&id)).unwrap(),
        ] {
            assert!(!library.folder(&copy).join(program).exists());
            assert!(library.folder(&copy).join(".cache/peaks").exists());
        }
    }
}
