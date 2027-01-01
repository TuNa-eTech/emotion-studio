//! The one project write allowed on behalf of an active generation. The caller
//! verifies the account, folder and turn, flushes Saver and replaces the watcher.
use crate::studio::Studio;
use crate::watch::Watcher;
use emotion_ai_core::Answer;
use emotion_library::Library;
use emotion_project::{Asset, Author, Edit, History, Project};
use std::sync::Arc;

impl Studio {
    /// Puts files that are in the folder already into the document, in the middle of a turn.
    pub(crate) fn deliver_in_turn(&mut self, label: &str, assets: &[Asset]) -> Answer<()> {
        self.register_in_turn(label, assets)?;
        let working = self.chat.working.as_ref().ok_or("No active turn")?;
        self.review_against(self.known(&working.before));
        self.show_document();
        Ok(())
    }

    /// Reviews what the agent writes against this document from here on.
    pub(crate) fn review_against(&mut self, known: Arc<Project>) {
        let folder = self.projects.library().folder(&self.projects.open);
        let waker = self.chat.waker();
        if let Some(working) = &mut self.chat.working
            && !working.watcher.finished()
        {
            let folder = folder.canonicalize().unwrap_or(folder);
            working.watcher = Watcher::spawn(folder, known, waker);
        }
    }

    /// The same without reading the document of the agent anew, for who changes it further.
    pub(crate) fn register_in_turn(&mut self, label: &str, assets: &[Asset]) -> Answer<()> {
        self.finish_writing();
        self.save();
        self.projects.saver.flush();
        let working = self.chat.working.as_ref().ok_or("No active turn")?;
        let old = working.before.clone();
        let mut allowed = self.known(&old);
        let library = self.projects.library().clone();
        let open = self.projects.open.clone();
        let working = self.chat.working.as_mut().ok_or("No active turn")?;
        register_as(
            label,
            &library,
            &open,
            &mut self.history,
            &mut working.before,
            &mut allowed,
            assets,
        )?;
        self.rebase_template(&old, allowed);
        let fps = self.history.project().fps;
        let files = self.projects.files();
        for asset in assets {
            self.media.importer.prepare(asset, &files, fps);
        }
        Ok(())
    }
}

pub(crate) fn register(
    library: &Library,
    open: &str,
    owner: &str,
    history: &mut History,
    before: Option<&mut Arc<Project>>,
    assets: &[Asset],
) -> Answer<()> {
    let media = "Generated media";
    add(library, open, owner, history, before, None, media, assets)
}

/// Adds media in the middle of a turn. `allowed` is what the agent's document is reviewed against
/// and gets the media too.
pub(crate) fn register_as(
    label: &str,
    library: &Library,
    open: &str,
    history: &mut History,
    before: &mut Arc<Project>,
    allowed: &mut Arc<Project>,
    assets: &[Asset],
) -> Answer<()> {
    let allowed = Some(allowed);
    add(
        library,
        open,
        open,
        history,
        Some(before),
        allowed,
        label,
        assets,
    )
}

#[allow(clippy::too_many_arguments)]
fn add(
    library: &Library,
    open: &str,
    owner: &str,
    history: &mut History,
    before: Option<&mut Arc<Project>>,
    allowed: Option<&mut Arc<Project>>,
    label: &str,
    assets: &[Asset],
) -> Answer<()> {
    if owner != open || open.is_empty() {
        return Err("Open the original project to collect this result.".into());
    }
    let folder = library.folder(open);
    let changed = "The document changed. Finish editing and check this result again.";
    let failed = "Couldn’t save the result. Check disk space and permissions.";
    let _guard = emotion_harness::publication(&folder).map_err(|_| failed)?;
    let live = history.project().clone();
    let disk = library.load(open).map_err(|_| changed)?;
    if disk != *live && before.is_none() {
        return Err(changed.into());
    }
    let baseline = allowed
        .as_deref()
        .or(before.as_deref())
        .unwrap_or(&live)
        .clone();
    let mut base = Project::clone(&baseline);
    let mut next = disk.clone();
    let mut edits = vec![];
    for asset in assets {
        if let Some(old) = next.asset(&asset.id) {
            if old.file != asset.file || old.media != asset.media {
                return Err(changed.into());
            }
            continue;
        }
        let edit = Edit::AddAsset {
            asset: asset.clone(),
        };
        // A template that is filled and not written yet has its media already.
        if base.asset(&asset.id).is_none() {
            base.apply(edit.clone()).map_err(|_| changed)?;
        }
        next.apply(edit.clone()).map_err(|_| changed)?;
        edits.push(edit);
    }
    if edits.is_empty() {
        return Ok(());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(&folder).map_err(|_| failed)?;
    serde_json::to_writer_pretty(&mut tmp, &next).map_err(|_| failed)?;
    tmp.as_file().sync_all().map_err(|_| failed)?;
    let path = folder.join("project.json");
    if path.is_symlink() || library.load(open).map_err(|_| changed)? != disk {
        return Err(changed.into());
    }
    if before.is_some() {
        if !next.review(&base).is_empty() {
            return Err(changed.into());
        }
        emotion_library::keep_before(&folder, &base).map_err(|_| failed)?;
    }
    if tmp.persist(path).is_err() {
        if before.is_some() {
            let _ = emotion_library::keep_before(&folder, &baseline);
        }
        return Err(failed.into());
    }
    if let Some(allowed) = allowed {
        *allowed = Arc::new(base);
    }
    // Rebase any earlier edits in this same turn over the import. History::take
    // coalesces on Arc identity, so keep the exact new Arc for subsequent edits.
    if let Some(before) = before {
        history.take("Agent", Author::Agent, before, (**before).clone());
        history
            .edit(label, Author::You, edits)
            .map_err(|_| changed)?;
        *before = history.project().clone();
        history.take("Agent", Author::Agent, before, next);
    } else {
        history
            .edit(label, Author::You, edits)
            .map_err(|_| changed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delivery_and_publication_share_a_critical_section() {
        let root = tempfile::tempdir().unwrap();
        let library = Library::open(root.path()).unwrap();
        let mut seed = 725u32;
        for i in 0..32 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let mut doc = Project::new("Before");
            let asset = |id: &str| Asset {
                id: id.into(),
                file: format!("{id}.png"),
                name: id.into(),
                media: emotion_project::Media::Image {
                    width: 32,
                    height: 32,
                },
            };
            doc.assets.push(asset("known"));
            let id = library.create(&doc).unwrap();
            let folder = library.folder(&id);
            let mut before = Arc::new(doc.clone());
            let mut history = History::new(before.clone());
            let (_, edits) = crate::media_actions::adding(&doc, "known", None, 0).unwrap();
            for edit in edits {
                doc.apply(edit).unwrap();
            }
            doc.settle();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::scope(|scope| {
                let lib = &library;
                let project = &id;
                scope.spawn(move || {
                    if i == 0 {
                        rx.recv().unwrap()
                    } else {
                        std::thread::sleep(std::time::Duration::from_micros((seed % 500).into()));
                    }
                    register(
                        lib,
                        project,
                        project,
                        &mut history,
                        Some(&mut before),
                        &[asset("late")],
                    )
                    .unwrap();
                });
                if i != 0 {
                    std::thread::sleep(std::time::Duration::from_micros(
                        ((seed >> 16) % 500).into(),
                    ));
                }
                let _lock = emotion_harness::publication(&folder).unwrap();
                doc.assets = library.load(&id).unwrap().assets;
                if i == 0 {
                    tx.send(()).unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                emotion_library::save_project(&folder, &doc).unwrap();
            });
            let saved = library.load(&id).unwrap();
            assert!(saved.asset("late").is_some());
            assert_eq!(saved.uses("known").count(), 1);
        }
    }
}
