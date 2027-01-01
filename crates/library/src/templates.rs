//! Video templates of this library.
//!
//! ```text
//! .video-templates/<id>/
//!   head.json     what lists show, and which version is the last
//!   v1.json       a version, never changed again
//!   assets/       files and fonts of the kept parts, named after their content
//!   samples/      a picture of each slot in the old video, by version
//! ```
//!
//! A version counts only once the head names it, so a save that is cut short leaves the last one
//! as it was. Projects made from a template have their own copies and do not need it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use emotion_project::template::{Code, FORMAT, Length, Problem, Seen, Template};
use emotion_project::{Files, Project};
use serde::{Deserialize, Serialize};

use crate::dna::files;
use crate::{Library, brand, fingerprint};

const ROOT: &str = ".video-templates";
const HEAD: &str = "head.json";
const ASSETS: &str = "assets";
const SAMPLES: &str = "samples";

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub id: String,
    pub name: String,
    pub about: String,
    pub revision: u64,
    pub size: emotion_project::Size,
    pub seconds: f32,
    /// The length depends on the footage.
    pub follows: bool,
    /// Names of the slots, for lists and for finding.
    pub slots: Vec<String>,
    #[serde(default)]
    pub trashed: bool,
}

#[derive(Serialize, Deserialize)]
struct Head {
    format: u32,
    summary: Summary,
}

/// The part of a head every format has.
#[derive(Deserialize)]
struct Format {
    format: u32,
}

/// A saved version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub revision: u64,
    pub template: Template,
    /// Names of the Brand Kit and the Creative DNA the video was made with. They are asked for
    /// again, never attached by themselves.
    #[serde(default)]
    pub made_with: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Catalog {
    pub templates: Vec<Summary>,
    /// How many need a newer app. Nothing touches them.
    pub newer: usize,
}

/// What a new version is made of.
pub struct New<'a> {
    pub template: &'a Template,
    pub made_with: Vec<String>,
    /// Where the files of the old video are.
    pub files: &'a Files,
    /// A PNG for each slot by its id.
    pub samples: BTreeMap<String, PathBuf>,
}

#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Head {
    fn read(dir: &Path, id: &str) -> Result<Self> {
        let path = dir.join(HEAD);
        let Format { format } = files::read(&path)?;
        if !(1..=FORMAT).contains(&format) {
            return Err("This video template needs a newer Emotion Studio.".into());
        }
        let head: Self = files::read(&path)?;
        if head.summary.id != id || head.summary.revision == 0 {
            return Err("Cannot read this video template. Original data retained.".into());
        }
        Ok(head)
    }

    fn write(&self, dir: &Path) -> Result<()> {
        files::write(&dir.join(HEAD), self)
    }
}

impl Store {
    pub fn new(library: &Path) -> Self {
        Self {
            root: library.join(ROOT),
        }
    }

    fn dir(&self, id: &str) -> Result<PathBuf> {
        files::validate_id(id)?;
        files::directory(&self.root, false)?;
        let dir = self.root.join(id);
        files::directory(&dir, false).map_err(|_| "There is no such video template.")?;
        Ok(dir)
    }

    /// Every template by name, those in the trash too. One that cannot be read hides no other.
    pub fn list(&self) -> Result<Catalog> {
        let mut catalog = Catalog::default();
        if !self.root.try_exists().map_err(text)? {
            return Ok(catalog);
        }
        files::directory(&self.root, false)?;
        for entry in fs::read_dir(&self.root).map_err(text)? {
            let entry = entry.map_err(text)?;
            let Ok(id) = entry.file_name().into_string() else {
                continue;
            };
            let folder = entry.file_type().is_ok_and(|t| t.is_dir());
            if !folder || files::validate_id(&id).is_err() {
                continue;
            }
            match Head::read(&entry.path(), &id) {
                Ok(head) => catalog.templates.push(head.summary),
                Err(_) => {
                    let head = files::read::<Format>(&entry.path().join(HEAD));
                    catalog.newer += usize::from(head.is_ok_and(|h| h.format > FORMAT));
                }
            }
        }
        catalog
            .templates
            .sort_by_cached_key(|s| (s.name.to_lowercase(), s.id.clone()));
        Ok(catalog)
    }

    pub fn summary(&self, id: &str) -> Result<Summary> {
        Ok(Head::read(&self.dir(id)?, id)?.summary)
    }

    /// The last version, under the name the template has now.
    pub fn load(&self, id: &str) -> Result<Version> {
        let summary = self.summary(id)?;
        self.version(id, summary.revision)
    }

    pub fn version(&self, id: &str, revision: u64) -> Result<Version> {
        let dir = self.dir(id)?;
        let summary = Head::read(&dir, id)?.summary;
        if revision == 0 || revision > summary.revision {
            return Err("Choose a saved version of this video template.".into());
        }
        let mut version: Version = files::read(&dir.join(format!("v{revision}.json")))?;
        version.template.check()?;
        version.template.upgrade();
        if version.revision != revision {
            return Err("Cannot read this video template. Original data retained.".into());
        }
        version.template.name = summary.name;
        version.template.about = summary.about;
        Ok(version)
    }

    /// Saves a new template, or a new version of `old`: its id and the version that was seen.
    pub fn save(&self, old: Option<(&str, u64)>, new: &New) -> Result<Summary> {
        new.template.check()?;
        let _lock = files::lock(&self.root)?;
        let (id, revision, trashed) = match old {
            Some((id, seen)) => {
                let live = self.summary(id)?;
                if live.revision != seen {
                    return Err("This video template changed. Reopen it before saving.".into());
                }
                (id.to_owned(), seen + 1, live.trashed)
            }
            None => (crate::dna::uid(), 1, false),
        };
        let dir = self.root.join(&id);
        if old.is_none() {
            files::directory(&dir, true)?;
        }
        let saved = write(&dir, &id, revision, trashed, new);
        if saved.is_err() && old.is_none() {
            // Nothing names it yet, and the video it came from is still there.
            let _ = fs::remove_dir_all(&dir);
        }
        saved
    }

    /// Changes the name and the note. Versions stay as they are.
    pub fn rename(&self, id: &str, name: &str, about: &str) -> Result<Summary> {
        if name.trim().is_empty() {
            return Err("A video template needs a name.".into());
        }
        self.change(id, |summary| {
            summary.name = name.trim().into();
            summary.about = about.trim().into();
        })
    }

    /// Puts it into the trash or takes it out. Nothing is deleted.
    pub fn trash(&self, id: &str, trashed: bool) -> Result<Summary> {
        self.change(id, |summary| summary.trashed = trashed)
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut Summary)) -> Result<Summary> {
        let dir = self.dir(id)?;
        let _lock = files::lock(&self.root)?;
        let mut head = Head::read(&dir, id)?;
        change(&mut head.summary);
        head.write(&dir)?;
        Ok(head.summary)
    }

    /// Makes an older version the last one again, as a new version.
    pub fn restore(&self, id: &str, revision: u64) -> Result<Summary> {
        let dir = self.dir(id)?;
        let mut old = self.version(id, revision)?;
        let _lock = files::lock(&self.root)?;
        let live = Head::read(&dir, id)?.summary;
        if live.revision == revision {
            return Ok(live);
        }
        let next = live.revision + 1;
        for slot in &old.template.slots {
            let sample = sample(&dir, revision, &slot.id);
            if files::regular_or_absent(&sample)? {
                let to = self::sample(&dir, next, &slot.id);
                fs::copy(sample, to).map_err(text)?;
            }
        }
        old.revision = next;
        commit(&dir, id, &old, live.trashed)
    }

    /// The picture of a slot in the old video, if there is one.
    pub fn sample(&self, id: &str, revision: u64, slot: &str) -> Option<PathBuf> {
        files::validate_id(slot).ok()?;
        let path = sample(&self.dir(id).ok()?, revision, slot);
        path.is_file().then_some(path)
    }

    /// Where the files and fonts of the kept parts are.
    pub fn files(&self, id: &str) -> Result<Files> {
        Ok(here(&self.dir(id)?))
    }

    /// What the template needs and does not have any more.
    pub fn missing(&self, id: &str, template: &Template) -> Vec<Problem> {
        let Ok(dir) = self.dir(id) else {
            return vec![Problem::new(
                Code::FileMissing,
                "",
                "the template's folder is gone",
            )];
        };
        lost(&here(&dir), template)
    }

    /// Copies what the kept parts need into a project. Files it already has are left alone.
    pub fn bring(
        &self,
        library: &Library,
        id: &str,
        template: &Template,
        project: &str,
    ) -> Result<()> {
        copy(&here(&self.dir(id)?), &library.files(project), template)
    }
}

/// The folder of a template, read like that of a project.
fn here(dir: &Path) -> Files {
    Files {
        assets: dir.join(ASSETS),
        cache: dir.join(ASSETS),
    }
}

fn sample(dir: &Path, revision: u64, slot: &str) -> PathBuf {
    dir.join(SAMPLES).join(format!("v{revision}-{slot}.png"))
}

fn write(dir: &Path, id: &str, revision: u64, trashed: bool, new: &New) -> Result<Summary> {
    files::directory(&dir.join(ASSETS), true)?;
    files::directory(&dir.join(SAMPLES), true)?;
    copy(new.files, &here(dir), new.template)?;
    for slot in &new.template.slots {
        if let Some(picture) = new.samples.get(&slot.id) {
            fs::copy(picture, sample(dir, revision, &slot.id)).map_err(text)?;
        }
    }
    let version = Version {
        revision,
        template: new.template.clone(),
        made_with: new.made_with.clone(),
    };
    commit(dir, id, &version, trashed)
}

/// The version first, then the head that makes it count.
fn commit(dir: &Path, id: &str, version: &Version, trashed: bool) -> Result<Summary> {
    let template = &version.template;
    let head = Head {
        format: FORMAT,
        summary: Summary {
            id: id.into(),
            name: template.name.clone(),
            about: template.about.clone(),
            revision: version.revision,
            size: template.size,
            seconds: template.duration as f32 / template.fps as f32,
            follows: template.length != Length::Fixed,
            slots: template.slots.iter().map(|s| s.name.clone()).collect(),
            trashed,
        },
    };
    let path = dir.join(format!("v{}.json", version.revision));
    files::write(&path, version)?;
    head.write(dir)?;
    Ok(head.summary)
}

/// Files and fonts of `template` that are not in `files`.
fn lost(files: &Files, template: &Template) -> Vec<Problem> {
    let assets = template.assets.iter().filter(|a| !files.asset(a).is_file());
    let mut problems: Vec<_> = assets
        .map(|a| Problem::new(Code::FileMissing, &a.name, "its file is gone"))
        .collect();
    let gone = |hash: &&str| !files.font(hash).is_ok_and(|path| path.is_file());
    if template.fonts().iter().any(gone) {
        problems.push(Problem::new(
            Code::FontMissing,
            "",
            "a font of the kept words is gone",
        ));
    }
    problems
}

/// Copies the files and fonts of `template`, each checked by its content.
fn copy(from: &Files, to: &Files, template: &Template) -> Result<()> {
    if let Some(problem) = lost(from, template).first() {
        return Err(match problem.at.as_str() {
            "" => problem.words.clone(),
            name => format!("{name}: {}", problem.words),
        });
    }
    files::directory(&to.assets, true)?;
    for asset in &template.assets {
        put(&from.asset(asset), &to.asset(asset), Some(&asset.id))?;
    }
    for hash in template.fonts() {
        let font = |files: &Files| files.font(hash).map_err(text);
        put(&font(from)?, &font(to)?, Some(&hash[..16]))?;
    }
    Ok(())
}

fn put(from: &Path, to: &Path, id: Option<&str>) -> Result<()> {
    if files::regular_or_absent(to)? {
        return Ok(());
    }
    // A link could lead to any file of this Mac.
    if !files::regular_or_absent(from)? {
        return Err("A file of this video template is gone.".into());
    }
    if id.is_some_and(|id| !fingerprint(from).is_ok_and(|found| found == id)) {
        return Err("A file of this video template was changed.".into());
    }
    let folder = to.parent().ok_or("Library folder unavailable.")?;
    // The system's own copy takes no time and no room on the same disk.
    let part = tempfile::NamedTempFile::new_in(folder).map_err(text)?;
    fs::copy(from, part.path()).map_err(text)?;
    match part.persist_noclobber(to) {
        Err(e) if e.error.kind() != std::io::ErrorKind::AlreadyExists => Err(text(e.error)),
        _ => Ok(()),
    }
}

impl Library {
    pub fn templates(&self) -> Store {
        Store::new(&self.root)
    }

    /// In how many other projects the files and the words of `current` are.
    pub fn seen(&self, open: &str, current: &Project) -> Seen {
        let mut seen = Seen::default();
        let files: BTreeSet<&str> = current.assets.iter().map(|a| a.id.as_str()).collect();
        let words: BTreeSet<&str> = words(current).collect();
        for entry in self.list().unwrap_or_default() {
            if entry.id == open || self.folder(&entry.id).is_symlink() {
                continue;
            }
            let Ok(project) = self.load(&entry.id) else {
                continue;
            };
            let used: BTreeSet<&str> = project.used_assets().collect();
            for id in used.intersection(&files) {
                *seen.assets.entry((*id).into()).or_default() += 1;
            }
            let there: BTreeSet<&str> = self::words(&project).collect();
            for text in there.intersection(&words) {
                *seen.words.entry((*text).into()).or_default() += 1;
            }
        }
        for kit in brand::Store::new(&self.root).list().unwrap_or_default() {
            let logos = kit.items.iter().filter_map(|i| i.logo.get(..16));
            seen.brand.extend(logos.map(String::from));
        }
        seen
    }
}

fn words(project: &Project) -> impl Iterator<Item = &str> {
    let texts = project.clips.iter().filter_map(|c| c.content.text());
    texts.map(str::trim).filter(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use emotion_project::template::{Plan, Value, extract, fill, items};
    use emotion_project::{Asset, Clip, Content, Media, Track};

    struct Desk {
        _dir: tempfile::TempDir,
        library: Library,
        project: Project,
        id: String,
    }

    /// A project with footage, a kept logo, words in a font of their own and a kept scene.
    fn desk() -> Desk {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let mut project = Project::new("Coat");
        let id = library.create(&project).unwrap();
        let mut add = |name: &str, media: Media| {
            let path = dir.path().join(name);
            fs::write(&path, format!("content of {name}")).unwrap();
            let made = library.import(&id, &path).unwrap();
            project.assets.push(Asset {
                id: made.id.clone(),
                name: name.into(),
                file: made.file,
                media,
            });
            made.id
        };
        let shot = add(
            "IMG_1.mov",
            Media::Video {
                width: 1920,
                height: 1080,
                turn: 0,
                frames: 900,
                sound: true,
            },
        );
        let logo = add(
            "logo.png",
            Media::Image {
                width: 100,
                height: 100,
            },
        );
        let font = dir.path().join("font");
        fs::write(&font, "a font").unwrap();
        let hash = {
            use sha2::{Digest, Sha256};
            let hash = Sha256::digest(b"a font");
            hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        fs::copy(&font, library.files(&id).font(&hash).unwrap()).unwrap();
        project.tracks = ["a", "b", "c", "d"]
            .map(|id| Track {
                id: id.into(),
                name: id.into(),
                ..Track::default()
            })
            .into();
        let picture = |asset: String, width: f32, height: f32| Content::Image {
            asset,
            x: 0.0,
            y: 0.0,
            width,
            height,
        };
        let shown = |id: &str| project.asset(id).unwrap().content([1920, 1080]).unwrap();
        let words = Content::Text {
            style: Default::default(),
            x: 960.0,
            y: 200.0,
            size: 90.0,
            fill: "#ffffff".into(),
            text: "Order now".into(),
            font: Some(hash),
        };
        let scene = Content::Scene {
            scene: "bars".into(),
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
            from: 0,
            source_duration: None,
            props: Default::default(),
        };
        let clips = [
            ("a", 0, 300, shown(&shot)),
            ("b", 0, 300, picture(logo, 100.0, 100.0)),
            ("c", 200, 100, words),
            ("d", 0, 60, scene),
        ];
        project.clips = clips
            .map(|(track, start, duration, content)| Clip {
                id: format!("clip-{track}"),
                track: track.into(),
                label: track.into(),
                start,
                duration,
                content,
                motion: [[0.0; 2]; 2],
                fade: [0, 0],
            })
            .into();
        project
            .scenes
            .insert("bars".into(), "pub fn draw() {}".into());
        library.save(&id, &project).unwrap();
        let cache = library.files(&id).cache.join("scenes");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("program"), "compiled").unwrap();
        fs::write(library.folder(&id).join("chat.json"), "a private chat").unwrap();
        fs::write(library.folder(&id).join("NOTES.md"), "a private note").unwrap();
        Desk {
            _dir: dir,
            library,
            project,
            id,
        }
    }

    impl Desk {
        fn template(&self) -> Template {
            let seen = self.library.seen(&self.id, &self.project);
            let mut plan = Plan::suggested(&self.project, &items(&self.project, &seen));
            plan.name = "Ad".into();
            let (template, report) = extract(&self.project, &plan);
            template.unwrap_or_else(|| panic!("{}", report.text("Refused.")))
        }

        fn save(&self, old: Option<(&str, u64)>, template: &Template) -> Result<Summary> {
            self.library.templates().save(
                old,
                &New {
                    template,
                    made_with: vec!["Acme".into()],
                    files: &self.library.files(&self.id),
                    samples: BTreeMap::new(),
                },
            )
        }

        /// A new project made from the template, with footage of its own.
        fn next(&self, id: &str) -> (String, Project) {
            let store = self.library.templates();
            let template = store.load(id).unwrap().template;
            let mut base = Project::new("Next");
            base.assets.push(self.project.assets[0].clone());
            let next = self.library.create(&base).unwrap();
            let shot = self.library.files(&self.id).asset(&base.assets[0]);
            self.library.import(&next, &shot).unwrap();
            let value = Value {
                asset: Some(base.assets[0].id.clone()),
                ..Value::default()
            };
            let (doc, report) = fill(&base, &template, &[("main".into(), value)].into());
            let doc = doc.unwrap_or_else(|| panic!("{}", report.text("")));
            store.bring(&self.library, id, &template, &next).unwrap();
            self.library.save(&next, &doc).unwrap();
            (next, doc)
        }
    }

    fn everything(dir: &Path, found: &mut Vec<(PathBuf, Vec<u8>)>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            match entry.path() {
                path if path.is_dir() => everything(&path, found),
                path => found.push((path.clone(), fs::read(&path).unwrap())),
            }
        }
    }

    #[test]
    fn a_template_leaves_private_things_behind() {
        let desk = desk();
        let saved = desk.save(None, &desk.template()).unwrap();
        let mut found = Vec::new();
        everything(&desk.library.root().join(ROOT), &mut found);
        assert!(found.len() >= 4, "{found:?}");
        let root = desk.library.root().to_string_lossy().into_owned();
        for private in [
            "content of IMG_1.mov",
            "IMG_1",
            "a private",
            "compiled",
            &root,
        ] {
            for (path, bytes) in &found {
                let there = bytes
                    .windows(private.len())
                    .any(|part| part == private.as_bytes());
                assert!(!there, "{private} is in {path:?}");
            }
        }
        assert_eq!(saved.slots, ["Main video"]);
        assert_eq!(desk.library.templates().list().unwrap().templates, [saved]);
        // It is no project.
        assert_eq!(desk.library.list().unwrap().len(), 1);
    }

    #[test]
    fn projects_do_not_need_their_template() {
        let desk = desk();
        let saved = desk.save(None, &desk.template()).unwrap();
        let (next, doc) = desk.next(&saved.id);
        fs::remove_dir_all(desk.library.root().join(ROOT)).unwrap();
        desk.library.trash_for_tests(&desk.id);
        assert_eq!(desk.library.load(&next).unwrap(), doc);
        let files = desk.library.files(&next);
        assert!(doc.assets.iter().all(|a| files.asset(a).is_file()));
        let fonts = doc.clips.iter().filter_map(|c| match &c.content {
            Content::Text { font, .. } => font.clone(),
            _ => None,
        });
        assert!(fonts.into_iter().all(|f| files.font(&f).unwrap().is_file()));
    }

    #[test]
    fn a_template_brings_code_not_programs() {
        let desk = desk();
        let saved = desk.save(None, &desk.template()).unwrap();
        let (next, _) = desk.next(&saved.id);
        let folder = desk.library.folder(&next);
        assert!(folder.join("src/scenes/bars.rs").is_file());
        assert!(!folder.join(".cache/scenes/program").exists());
    }

    #[test]
    fn an_unfinished_template_is_never_listed() {
        let desk = desk();
        let template = desk.template();
        let store = desk.library.templates();
        // A new one whose file is gone leaves nothing.
        let logo = desk.library.files(&desk.id).asset(&desk.project.assets[1]);
        let kept = fs::read(&logo).unwrap();
        fs::remove_file(&logo).unwrap();
        assert!(desk.save(None, &template).unwrap_err().contains("logo.png"));
        assert_eq!(store.list().unwrap(), Catalog::default());
        fs::write(&logo, "something else").unwrap();
        assert!(desk.save(None, &template).is_err());
        fs::write(&logo, kept).unwrap();

        // A version without a head that names it does not count.
        let saved = desk.save(None, &template).unwrap();
        let dir = store.dir(&saved.id).unwrap();
        fs::write(dir.join("v2.json"), "half a ver").unwrap();
        assert_eq!(store.load(&saved.id).unwrap().revision, 1);
        // The next save takes its place.
        let next = desk.save(Some((&saved.id, 1)), &template).unwrap();
        assert_eq!(next.revision, 2);
        assert_eq!(store.load(&saved.id).unwrap().template, template);
        assert!(desk.save(Some((&saved.id, 1)), &template).is_err());
        // A folder that was only begun.
        fs::create_dir(store.root.join("begun")).unwrap();
        assert_eq!(store.list().unwrap().templates, [next]);
        assert_eq!(store.list().unwrap().newer, 0);
    }

    #[test]
    fn a_newer_template_is_left_alone() {
        let desk = desk();
        let saved = desk.save(None, &desk.template()).unwrap();
        let store = desk.library.templates();
        let head = store.dir(&saved.id).unwrap().join(HEAD);
        let newer = r#"{"format":99,"shape":"unknown"}"#;
        fs::write(&head, newer).unwrap();
        let catalog = store.list().unwrap();
        assert_eq!((catalog.templates.len(), catalog.newer), (0, 1));
        assert!(store.load(&saved.id).unwrap_err().contains("newer"));
        assert!(store.rename(&saved.id, "x", "").is_err());
        assert!(store.trash(&saved.id, true).is_err());
        assert_eq!(fs::read_to_string(&head).unwrap(), newer);
    }

    #[test]
    fn a_template_can_be_renamed_put_away_and_go_back_a_version() {
        let desk = desk();
        let mut template = desk.template();
        let saved = desk.save(None, &template).unwrap();
        let store = desk.library.templates();
        template.background = "#123456".into();
        desk.save(Some((&saved.id, 1)), &template).unwrap();
        store.rename(&saved.id, "Weekly", "For shoes").unwrap();
        assert!(store.rename(&saved.id, " ", "").is_err());
        assert!(store.trash(&saved.id, true).unwrap().trashed);
        assert!(!store.trash(&saved.id, false).unwrap().trashed);
        let back = store.restore(&saved.id, 1).unwrap();
        assert_eq!((back.revision, back.name.as_str()), (3, "Weekly"));
        let last = store.load(&saved.id).unwrap().template;
        assert_eq!(last.background, desk.project.background);
        assert_eq!(last.about, "For shoes");
        assert!(store.version(&saved.id, 4).is_err());
        for id in ["../project-1", "", "nope"] {
            assert!(store.load(id).is_err());
        }
    }

    #[test]
    fn what_is_in_other_projects_is_counted_once_for_each() {
        let desk = desk();
        desk.library.duplicate(&desk.id, "Copy").unwrap();
        desk.library.duplicate(&desk.id, "Copy 2").unwrap();
        let seen = desk.library.seen(&desk.id, &desk.project);
        assert_eq!(seen.assets[&desk.project.assets[1].id], 2);
        assert_eq!(seen.words["Order now"], 2);
    }

    impl Library {
        fn trash_for_tests(&self, id: &str) {
            fs::remove_dir_all(self.folder(id)).unwrap();
        }
    }
}
