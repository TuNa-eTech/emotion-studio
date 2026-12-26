//! The one project write allowed on behalf of an active generation. The caller
//! verifies the account, folder and turn, flushes Saver and replaces the watcher.
use emotion_ai_core::Answer;
use emotion_library::Library;
use emotion_project::{Asset, Author, Edit, History, Project};
use std::sync::Arc;

pub(crate) fn register(
    library: &Library,
    open: &str,
    owner: &str,
    history: &mut History,
    before: Option<&mut Arc<Project>>,
    assets: &[Asset],
) -> Answer<()> {
    if owner != open || open.is_empty() {
        return Err("Open the original project to collect this result.".into());
    }
    let folder = library.folder(open);
    let changed = "The document changed. Finish editing and check this result again.";
    let failed = "Couldn’t save the result. Check disk space and permissions.";
    let live = history.project().clone();
    let baseline = before.as_deref().unwrap_or(&live);
    let mut base = (**baseline).clone();
    let mut next = (*live).clone();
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
        base.apply(edit.clone()).map_err(|_| changed)?;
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
    if path.is_symlink() || library.load(open).map_err(|_| changed)? != *live {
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
            let _ = emotion_library::keep_before(&folder, baseline);
        }
        return Err(failed.into());
    }
    // Rebase any earlier edits in this same turn over the import. History::take
    // coalesces on Arc identity, so keep the exact new Arc for subsequent edits.
    if let Some(before) = before {
        history.take("Agent", Author::Agent, before, (**before).clone());
        history
            .edit("Generated media", Author::You, edits)
            .map_err(|_| changed)?;
        *before = history.project().clone();
        history.take("Agent", Author::Agent, before, next);
    } else {
        history
            .edit("Generated media", Author::You, edits)
            .map_err(|_| changed)?;
    }
    Ok(())
}
