//! The Rust side of a project's folder. It is a crate that Cargo builds on its own:
//!
//! ```text
//! Cargo.toml          depends on fframes and on the engine of this app
//! src/main.rs         starts the engine
//! src/scenes/mod.rs   lists the scenes
//! src/scenes/bars.rs  a scene, written by the person or an agent
//! ```

use std::fs;
use std::io;
use std::path::Path;

use emotion_project::{OURS, Scenes, crate_files, is_scene_name};
use sha2::{Digest, Sha256};

use crate::{CACHE, Result, at, replace};

pub(crate) const SOURCE: &str = "src";
pub(crate) const MANIFEST: &str = "Cargo.toml";
const SCENES: &str = "scenes";
/// The longest scene that is read. Code is never this long.
const LONGEST: u64 = 1 << 20;
/// How many replaced scenes stay in the cache.
const OLD: usize = 100;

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
        if !facts.is_file() || facts.len() > LONGEST {
            continue;
        }
        let source = fs::read_to_string(&path).map_err(at(&path))?;
        scenes.insert(name.into(), source.into());
    }
    Ok(scenes)
}

/// Makes the folder a crate with these scenes. Code that goes away stays in the cache for a while,
/// as somebody may have written it in another program.
pub fn write_scenes(folder: &Path, scenes: &Scenes) -> Result<()> {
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
    let known = read_scenes(folder)?;
    for (name, old) in &known {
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
