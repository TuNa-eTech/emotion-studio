use crate::{Host, Stop, tools::time};
use emotion_project::Project;
use std::{fs, path::Path};

#[cfg(test)]
thread_local! {
    pub static SAVES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

const CHANGED: &str = "The project changed elsewhere. I stopped to keep those changes.";

// A replacement may contain an identical project.json. Bind the worker to
// the directory, since every normal save replaces the document itself.
#[cfg(unix)]
type FolderId = (u64, u64);
#[cfg(windows)]
type FolderId = std::time::SystemTime;

fn folder_id(folder: &Path) -> Result<FolderId, &'static str> {
    let meta = folder.symlink_metadata().map_err(|_| CHANGED)?;
    if !meta.is_dir() {
        return Err(CHANGED);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok((meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(CHANGED);
        }
        meta.created().map_err(|_| CHANGED)
    }
}

pub struct Work {
    folder: Option<FolderId>,
    pub(crate) base: Project,
    pub good: Project,
    pub draft: Project,
    pub errors: String,
    /// What to review against after a video template was filled, instead of `base`.
    allowed: Option<Project>,
    // The exact result of the last read, separate from the editor's in-memory numbers.
    disk: Project,
}

fn read(folder: &Path) -> Result<Project, &'static str> {
    let path = folder.join("project.json");
    if !path.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
        return Err(CHANGED);
    }
    let bytes = fs::read(path).map_err(|_| CHANGED)?;
    let mut project: Project = serde_json::from_slice(&bytes).map_err(|_| CHANGED)?;
    project.check().map_err(|_| CHANGED)?;
    project.upgrade();
    project.scenes = emotion_library::scenes(folder).map_err(|_| CHANGED)?;
    Ok(project)
}

// Studio may append generated media at any point, including while scenes compile.
fn take_imports(previous: &mut Project, current: &Project) -> Result<(), &'static str> {
    if !current.assets.starts_with(&previous.assets) {
        return Err(CHANGED);
    }
    previous
        .assets
        .extend_from_slice(&current.assets[previous.assets.len()..]);
    Ok(())
}

// Numeric scene properties can round differently when parsed from decimal JSON.
// At the start and after publishing, compare like with like. Keep the original
// draft for review and use the actual read for all later change detection.
fn saved(folder: &Path, expected: &mut Project) -> Result<Project, &'static str> {
    let disk = read(folder)?;
    take_imports(expected, &disk)?;
    if disk != *expected {
        let bytes = serde_json::to_vec(expected).map_err(|_| CHANGED)?;
        let mut printed: Project = serde_json::from_slice(&bytes).map_err(|_| CHANGED)?;
        printed.scenes.clone_from(&expected.scenes);
        if disk != printed {
            return Err(CHANGED);
        }
    }
    Ok(disk)
}

/// Serialize the last disk comparison and replacement with incoming media.
pub fn publication(folder: &Path) -> std::io::Result<fs::File> {
    let dir = folder.join(".cache");
    if !dir.exists() {
        fs::create_dir_all(&dir)?;
    }
    if !dir.symlink_metadata()?.is_dir() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let path = dir.join("publication.lock");
    if path.is_symlink() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .read(true)
        .open(path)?;
    file.lock()?;
    Ok(file)
}
impl Work {
    /// A text-only conversation needs a cache folder but no project on disk.
    pub fn open(folder: Option<&Path>, mut base: Project) -> Result<Self, &'static str> {
        let identity = folder.map(folder_id).transpose()?;
        let disk = match folder {
            Some(folder) => saved(folder, &mut base)?,
            None => base.clone(),
        };
        Ok(Self {
            folder: identity,
            draft: base.clone(),
            good: base.clone(),
            base,
            disk,
            errors: String::new(),
            allowed: None,
        })
    }

    /// The person reviewed the template in the draft when it was saved. Its fonts and locked
    /// tracks are no invention of the model.
    pub(crate) fn allow(&mut self) {
        let mut allowed = self.draft.clone();
        for track in &mut allowed.tracks {
            track.locked = false;
        }
        self.allowed = Some(allowed);
    }

    /// The person asked for other fonts than those of their brand kit in these texts.
    pub(crate) fn release_fonts(&mut self, ids: &[String]) {
        let mut allowed = self.known().clone();
        allowed.release_fonts(ids);
        self.allowed = Some(allowed);
    }

    fn known(&self) -> &Project {
        self.allowed.as_ref().unwrap_or(&self.base)
    }

    pub(crate) fn verify_folder(&self, folder: &Path) -> Result<(), &'static str> {
        if let Some(id) = self.folder
            && folder_id(folder)? != id
        {
            return Err(CHANGED);
        }
        Ok(())
    }

    pub(crate) fn refresh(&mut self, folder: &Path) -> Result<(), &'static str> {
        self.verify_folder(folder)?;
        let disk = read(folder)?;
        take_imports(&mut self.disk, &disk)?;
        if disk != self.disk {
            return Err(CHANGED);
        }
        take_imports(&mut self.base, &disk)?;
        take_imports(&mut self.good, &disk)?;
        if let Some(allowed) = &mut self.allowed {
            take_imports(allowed, &disk)?;
        }
        take_imports(&mut self.draft, &disk)
    }

    pub fn check(
        &mut self,
        folder: &Path,
        host: &mut dyn Host,
        stop: &Stop<'_>,
    ) -> Result<String, &'static str> {
        self.refresh(folder)?;
        if self.draft == self.good {
            self.errors.clear();
            return Ok(format!(
                "No change to save. Length {}.",
                time(self.good.duration, self.good.fps)
            ));
        }
        let draft = &self.draft;
        self.errors = draft
            .review(self.known())
            .iter()
            .map(|e| {
                let mut text = e.to_string();
                for clip in &draft.clips {
                    if text.contains(&format!("{:?}", clip.id)) {
                        text.push_str(&format!(
                            " ({} at {})",
                            clip.label,
                            time(clip.start, draft.fps)
                        ))
                    }
                }
                for track in &draft.tracks {
                    if text.contains(&format!("{:?}", track.id)) {
                        text.push_str(&format!(" ({})", track.name))
                    }
                }
                text
            })
            .collect::<Vec<_>>()
            .join("\n");
        if self.errors.is_empty()
            && !stop.stopped()
            && let Err(e) = host.build(draft, stop)
        {
            self.errors =
                format!("Fix the scene with edit_scene. Use read_scene for numbered lines.\n{e}");
            for (name, source) in &draft.scenes {
                if let Some((_, location)) = e.split_once(&format!("{name}.rs:"))
                    && let Ok(n) = location
                        .split(|c: char| !c.is_ascii_digit())
                        .next()
                        .unwrap_or_default()
                        .parse::<usize>()
                {
                    let excerpt = crate::scene::lines(
                        source,
                        &serde_json::json!({"from":n.saturating_sub(2),"to":n.saturating_add(2)}),
                    );
                    self.errors.push_str(&format!("\n{name}\n{excerpt}"));
                }
            }
        }
        if !self.errors.is_empty() {
            return Ok(format!(
                "Draft only. Length {}. Fix these before finishing. Move overlaps to separate tracks, preserve locked material and use valid field values.\n{}",
                time(draft.duration, draft.fps),
                self.errors
            ));
        }
        if stop.stopped() {
            return Ok("Stopped before saving.".into());
        }
        // A build may outlive the original folder. Even acquiring the lock
        // would create a cache in its replacement.
        self.verify_folder(folder)?;
        let _guard = publication(folder).map_err(|_| CHANGED)?;
        self.refresh(folder)?;
        if !self.draft.review(self.known()).is_empty() {
            return Err(CHANGED);
        }
        if stop.stopped() {
            return Ok("Stopped before saving.".into());
        }
        self.verify_folder(folder)?;
        emotion_library::save_project(folder, &self.draft)
            .map_err(|_| "I couldn't save the project. Check the folder and free space.")?;
        #[cfg(test)]
        SAVES.with(|n| n.set(n.get() + 1));
        self.disk = saved(folder, &mut self.draft)?;
        take_imports(&mut self.base, &self.disk)?;
        if self.allowed.is_some() {
            // From here its locked tracks are as safe as those of the person.
            self.allowed = Some(self.draft.clone());
        }
        self.good = self.draft.clone();
        Ok(format!(
            "Saved. Length {}.",
            time(self.good.duration, self.good.fps)
        ))
    }
}
