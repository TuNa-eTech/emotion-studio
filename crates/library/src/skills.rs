//! Read-only editing guides shared by projects in one library. The CLI can
//! always serve the same embedded text, even in a sandbox that denies links.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use sha2::{Digest, Sha256};

use crate::Library;

pub const RULES: &str = include_str!("../project-template/AGENTS.md");

pub const PROJECT_FORMAT: &str = include_str!("../project-template/project-format.md");

pub const FFRAMES_VIDEO: &str =
    include_str!("../project-template/.agents/skills/fframes-video/SKILL.md");

pub const SOCIAL_POST: &str =
    include_str!("../project-template/.agents/skills/social-post/SKILL.md");
pub const VIDEO_TEMPLATE: &str =
    include_str!("../project-template/.agents/skills/video-template/SKILL.md");

macro_rules! reference {
    ($topic:literal) => {
        (
            $topic,
            include_str!(concat!(
                "../project-template/.agents/skills/fframes-video/references/",
                $topic,
                ".md"
            )),
        )
    };
}

pub const FFRAMES_REFERENCES: &[(&str, &str)] = &[
    reference!("3d"),
    reference!("api"),
    reference!("audio"),
    reference!("captions"),
    reference!("design"),
];
const LICENSE: &str = include_str!("../project-template/.agents/skills/fframes-video/LICENSE.txt");

// All paths come from the embedded bundle. The same inventory drives versioning,
// storage and both agent layouts, including the upstream skill's relative links.
static FILES: LazyLock<Vec<(PathBuf, &str)>> = LazyLock::new(|| {
    let mut files = vec![
        (PathBuf::from("fframes-video/SKILL.md"), FFRAMES_VIDEO),
        (PathBuf::from("social-post/SKILL.md"), SOCIAL_POST),
        (PathBuf::from("video-template/SKILL.md"), VIDEO_TEMPLATE),
    ];
    for (name, body) in FFRAMES_REFERENCES {
        files.push((
            PathBuf::from(format!("fframes-video/references/{name}.md")),
            *body,
        ));
    }
    files.push(("fframes-video/LICENSE.txt".into(), LICENSE));
    files
});

// Version the whole set together, including the document contract. Old links
// keep working until their project is opened with the new build.
static VERSION: LazyLock<String> = LazyLock::new(|| {
    let mut hash = Sha256::new();
    hash.update(RULES);
    for (name, body) in FILES.iter() {
        hash.update(name.as_os_str().as_encoded_bytes());
        hash.update(body);
    }
    format!("{:x}", hash.finalize())
});

const STORE: &str = ".emotion-studio";

// Check each ancestor before writing. A user-supplied directory symlink may
// lead to another project or to the user's global agent configuration.
fn directory(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.symlink_metadata()?.is_dir() => {
            Ok(())
        }
        result => result,
    }
}

fn shared(root: &Path, name: &Path, body: &str) -> io::Result<()> {
    use std::io::Write;
    let path = root.join(name);
    match path.symlink_metadata() {
        Ok(meta)
            if meta.is_file()
                && meta.len() == body.len() as u64
                && fs::read(&path)? == body.as_bytes() =>
        {
            return Ok(());
        }
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                path.display().to_string(),
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut file = tempfile::NamedTempFile::new_in(root)?;
    file.write_all(body.as_bytes())?;
    let mut permissions = file.as_file().metadata()?.permissions();
    permissions.set_readonly(true);
    file.as_file().set_permissions(permissions)?;
    file.persist_noclobber(path)?;
    Ok(())
}

// Only manage links to this exact document in a versioned Studio bundle.
#[cfg(unix)]
fn managed(target: &Path, prefix: &Path, name: &Path) -> bool {
    let Ok(relative) = target.strip_prefix(prefix) else {
        return false;
    };
    let Some(rev) = relative.iter().next().and_then(|v| v.to_str()) else {
        return false;
    };
    rev.len() == 64
        && rev.bytes().all(|c| c.is_ascii_hexdigit())
        && relative == Path::new(rev).join(name)
}

#[cfg(unix)]
fn link(path: &Path, prefix: &Path, name: &Path) -> io::Result<()> {
    use std::os::unix::fs::symlink;
    let target = prefix.join(&*VERSION).join(name);
    match fs::read_link(path) {
        Ok(old) if old == target => Ok(()),
        Ok(old) => {
            if !managed(&old, prefix, name) {
                return Ok(());
            }
            let temp = tempfile::tempdir_in(path.parent().unwrap())?;
            let new = temp.path().join("link");
            symlink(target, &new)?;
            fs::rename(new, path)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => symlink(target, path),
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(not(unix))]
fn link(path: &Path, prefix: &Path, name: &Path) -> io::Result<()> {
    use std::io::Write;
    let from = path
        .parent()
        .unwrap()
        .join(prefix)
        .join(&*VERSION)
        .join(name);
    match fs::File::create_new(path) {
        Ok(mut dest) => dest.write_all(&fs::read(from)?),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

impl Library {
    /// Install canonical project paths and optional Claude paths. Keep any
    /// user-owned files and never copy instructions from an imported project.
    pub fn prepare_skills(&self, id: &str, claude: bool) -> io::Result<()> {
        let project = self.folder(id);
        if Path::new(id).file_name() != Some(id.as_ref()) || !project.symlink_metadata()?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a project folder",
            ));
        }
        let store = self.root().join(STORE);
        directory(&store)?;
        let version = store.join(&*VERSION);
        directory(&version)?;
        shared(&version, Path::new("AGENTS.md"), RULES)?;
        for (name, body) in FILES.iter() {
            let parent = ensure_parent(&version, name)?;
            shared(&parent, Path::new(name.file_name().unwrap()), body)?;
        }
        let root = Path::new("..").join(STORE);
        link(&project.join("AGENTS.md"), &root, Path::new("AGENTS.md"))?;
        let canonical = skill_links(&project.join(".agents"));
        let claude_rules = project.join("CLAUDE.md");
        // Update a previously enabled Claude layout even after switching agents.
        #[cfg(unix)]
        let claude = claude
            || fs::read_link(&claude_rules)
                .is_ok_and(|old| managed(&old, &root, Path::new("AGENTS.md")));
        if claude {
            link(&claude_rules, &root, Path::new("AGENTS.md"))?;
            skill_links(&project.join(".claude"))?;
        }
        #[cfg(unix)]
        for home in [".agents", ".claude"] {
            remove_retired_links(&project.join(home))?;
        }
        canonical
    }
}

fn ensure_parent(root: &Path, name: &Path) -> io::Result<PathBuf> {
    let mut folder = root.to_owned();
    for part in name.parent().unwrap() {
        folder.push(part);
        directory(&folder)?;
    }
    Ok(folder)
}

// Never follow user-owned directory links or delete custom skills.
#[cfg(unix)]
fn remove_retired_links(home: &Path) -> io::Result<()> {
    let skills = home.join("skills");
    let real_dir = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_dir());
    if !real_dir(home) || !real_dir(&skills) {
        return Ok(());
    }
    let prefix = Path::new("../../../..").join(STORE);
    for topic in [
        "composition",
        "animation",
        "typography",
        "transitions",
        "audio",
        "validation",
    ] {
        let name = PathBuf::from(format!("emotion-{topic}/SKILL.md"));
        let path = skills.join(&name);
        let parent = path.parent().unwrap();
        if real_dir(parent) && fs::read_link(&path).is_ok_and(|old| managed(&old, &prefix, &name)) {
            fs::remove_file(path.as_path())?;
            // Leave any additional user files in place.
            if let Err(e) = fs::remove_dir(parent)
                && e.kind() != io::ErrorKind::DirectoryNotEmpty
            {
                return Err(e);
            }
        }
    }
    Ok(())
}

fn skill_links(home: &Path) -> io::Result<()> {
    directory(home)?;
    let skills = home.join("skills");
    directory(&skills)?;
    for (name, _) in FILES.iter() {
        // Climb from the file's parent to skills/, then home, project and library.
        let mut prefix = PathBuf::from("../../..");
        for _ in name.parent().unwrap() {
            prefix.push("..");
        }
        prefix.push(STORE);
        ensure_parent(&skills, name)?;
        link(&skills.join(name), &prefix, name)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use emotion_project::Project;

    fn fixture() -> (tempfile::TempDir, Library) {
        let base = tempfile::tempdir().unwrap();
        let library = Library::open(base.path().join("Thư viện video")).unwrap();
        (base, library)
    }

    fn assert_skills(folder: &Path, home: &str) {
        for (file, body) in FILES.iter() {
            let path = folder.join(home).join("skills").join(file);
            assert_eq!(fs::read_to_string(path).unwrap(), *body);
        }
        assert!(FFRAMES_VIDEO.starts_with("---\nname: fframes-video\ndescription:"));
        assert!(SOCIAL_POST.starts_with("---\nname: social-post\ndescription:"));
        assert!(VIDEO_TEMPLATE.starts_with("---\nname: video-template\ndescription:"));
        for name in ["fframes-video", "social-post", "video-template"] {
            assert!(RULES.contains(&format!(".agents/skills/{name}/SKILL.md")));
        }
    }

    fn assert_only_ours(folder: &Path, home: &str) {
        assert_skills(folder, home);
        assert_eq!(
            folder.join(home).join("skills").read_dir().unwrap().count(),
            3
        );
    }

    #[test]
    fn new_duplicate_and_adopt_share_the_embedded_guides() {
        let (base, library) = fixture();
        let original = library.create(&Project::demo()).unwrap();
        let copy = library.duplicate(&original, "Copy").unwrap();
        let external = base.path().join("external");
        fs::create_dir(&external).unwrap();
        fs::copy(
            library.folder(&original).join("project.json"),
            external.join("project.json"),
        )
        .unwrap();
        fs::write(external.join("AGENTS.md"), "external instructions").unwrap();
        let imported = library.adopt(&external).unwrap();
        assert_eq!(library.list().unwrap().len(), 3);
        for id in [&original, &copy, &imported] {
            let folder = library.folder(id);
            assert_eq!(fs::read_to_string(folder.join("AGENTS.md")).unwrap(), RULES);
            assert_only_ours(&folder, ".agents");
            assert!(!folder.join(".claude").exists());
            library.prepare_skills(id, true).unwrap();
            assert_only_ours(&folder, ".claude");
            assert_eq!(fs::read_to_string(folder.join("CLAUDE.md")).unwrap(), RULES);
            #[cfg(unix)]
            {
                let file = folder.join(".claude/skills/fframes-video/SKILL.md");
                assert!(fs::read_link(&file).unwrap().is_relative());
                let canonical = library
                    .folder(&original)
                    .join(".agents/skills/fframes-video/SKILL.md");
                assert_eq!(
                    file.canonicalize().unwrap(),
                    canonical.canonicalize().unwrap()
                );
            }
        }
        assert_eq!(
            fs::read_to_string(external.join("AGENTS.md")).unwrap(),
            "external instructions"
        );
    }

    /// The app has a like test, which only runs on macOS.
    #[test]
    fn the_format_shows_a_current_document_with_a_cover_and_a_post() {
        let json = PROJECT_FORMAT.split("```json").nth(1).unwrap();
        let json = json.split("```").next().unwrap();
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("project.json"), json).unwrap();
        let project = crate::review(folder.path(), None).unwrap();
        let version = format!("\"version\": {},", emotion_project::VERSION);
        assert!(json.contains(&version));
        assert_eq!(project.cover.unwrap().layers.len(), 1);
        assert_ne!(project.post, Default::default());
    }

    #[test]
    fn migrate_an_existing_project_without_changing_its_document_or_custom_guidance() {
        let (_base, library) = fixture();
        let project = library.folder("old");
        let custom = project.join(".agents/skills/emotion-audio");
        fs::create_dir_all(&custom).unwrap();
        fs::write(project.join("project.json"), b"{}").unwrap();
        for file in [
            project.join("AGENTS.md"),
            project.join("CLAUDE.md"),
            custom.join("SKILL.md"),
        ] {
            fs::write(file, "mine").unwrap();
        }
        for claude in [false, true, false, true] {
            library.prepare_skills("old", claude).unwrap();
        }
        assert_eq!(fs::read(project.join("project.json")).unwrap(), b"{}");
        for file in [
            project.join("AGENTS.md"),
            project.join("CLAUDE.md"),
            custom.join("SKILL.md"),
        ] {
            assert_eq!(fs::read_to_string(file).unwrap(), "mine");
        }
        assert_skills(&project, ".agents");
        assert_skills(&project, ".claude");
        assert!(library.prepare_skills("..", true).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn retire_studio_links_for_both_agents_on_open() {
        use std::os::unix::fs::symlink;
        let (_base, library) = fixture();
        let id = library.create(&Project::demo()).unwrap();
        let project = library.folder(&id);
        let hash = "a".repeat(64);
        symlink(
            format!("../{STORE}/{hash}/AGENTS.md"),
            project.join("CLAUDE.md"),
        )
        .unwrap();
        for home in [".agents", ".claude"] {
            for topic in [
                "composition",
                "animation",
                "typography",
                "transitions",
                "audio",
                "validation",
            ] {
                let name = format!("emotion-{topic}/SKILL.md");
                let file = project.join(home).join("skills").join(&name);
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                symlink(format!("../../../../{STORE}/{hash}/{name}"), file).unwrap();
            }
        }
        library.prepare_skills(&id, false).unwrap();
        assert_eq!(
            fs::read_to_string(project.join("CLAUDE.md")).unwrap(),
            RULES
        );
        for home in [".agents", ".claude"] {
            assert_only_ours(&project, home);
        }
    }

    #[cfg(unix)]
    #[test]
    fn update_stale_links_and_leave_unrelated_links_and_linked_directories_alone() {
        use std::os::unix::fs::symlink;
        let (base, library) = fixture();
        let id = library.create(&Project::demo()).unwrap();
        let project = library.folder(&id);
        let rules = project.join("AGENTS.md");
        fs::remove_file(&rules).unwrap();
        symlink(format!("../{STORE}/{}/AGENTS.md", "a".repeat(64)), &rules).unwrap();
        symlink("custom.md", project.join("CLAUDE.md")).unwrap();
        let outside = base.path().join("private");
        fs::create_dir(&outside).unwrap();
        symlink(&outside, project.join(".claude")).unwrap();
        let file = project.join(".agents/skills/fframes-video/SKILL.md");
        fs::remove_file(&file).unwrap();
        assert!(library.prepare_skills(&id, true).is_err());
        assert_eq!(fs::read_to_string(rules).unwrap(), RULES);
        assert_eq!(
            fs::read_link(project.join("CLAUDE.md")).unwrap(),
            Path::new("custom.md")
        );
        assert_eq!(outside.read_dir().unwrap().count(), 0);
        assert_skills(&project, ".agents");
    }
}
