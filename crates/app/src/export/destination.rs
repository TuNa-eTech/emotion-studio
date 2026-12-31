//! All filesystem checks, rendering and publication happen on the export worker.
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use emotion_project::Files;
use emotion_render::{Error, Progress};
#[cfg(unix)]
use rustix::fs::{CWD, RenameFlags, renameat_with, statvfs};

use super::{End, Request, megabytes};

pub use crate::file_access::FileStamp as Existing;

#[derive(Clone, Copy, Default)]
pub enum Policy {
    #[default]
    Ask,
    Both,
    Replace(Existing),
}

pub(super) fn existing(file: &Path) -> Result<Option<Existing>, String> {
    match Existing::inspect(file) {
        Ok(stamp) => Ok(Some(stamp)),
        Err(e) if e.kind() == ErrorKind::InvalidData => {
            Err("Choose a different name. The destination is a link or a directory.".into())
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Cannot check the destination. {e}")),
    }
}

fn alternate(file: &Path) -> Result<PathBuf, String> {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    for i in 2..=10000 {
        let path = file.with_file_name(format!("{stem} {i}.mp4"));
        if !path.try_exists().map_err(|e| e.to_string())? && !path.is_symlink() {
            return Ok(path);
        }
    }
    Err("Choose another file name.".into())
}

pub(super) fn check_space(dir: &Path, target: u64) -> Result<(), String> {
    #[cfg(unix)]
    let stats =
        statvfs(dir).map_err(|e| format!("Cannot check disk space in {}. {e}", dir.display()))?;
    #[cfg(unix)]
    let free = stats.f_bavail.saturating_mul(stats.f_frsize);
    #[cfg(windows)]
    let free = fs2::available_space(dir)
        .map_err(|e| format!("Cannot check disk space in {}. {e}", dir.display()))?;
    // Nominal bitrate is not a hard size limit. Only reject a nearly full volume.
    let reserve = target.clamp(1024 * 1024, 16 * 1024 * 1024);
    if free < reserve {
        return Err(format!(
            "Only {} available in {}. Free up space and try again.",
            megabytes(free),
            dir.display()
        ));
    }
    Ok(())
}

pub(super) fn publish(staged: &Path, file: &Path, replace: Option<Existing>) -> Result<(), String> {
    if let Some(expected) = replace {
        if existing(file)? != Some(expected) {
            return Err(
                "The file changed during export. Review the destination and try again.".into(),
            );
        }
        fs::rename(staged, file).map_err(|e| format!("Could not replace the file. {e}"))
    } else {
        // A concurrent export must never overwrite a new, unconfirmed file.
        #[cfg(unix)]
        let result = renameat_with(CWD, staged, CWD, file, RenameFlags::NOREPLACE);
        #[cfg(windows)]
        let result = tempfile::TempPath::try_from_path(staged).and_then(|mut path| {
            // Uses MoveFileExW without MOVEFILE_REPLACE_EXISTING. Staging owns cleanup.
            path.disable_cleanup(true);
            path.persist_noclobber(file).map_err(|err| err.error)
        });
        result.map_err(|e| format!("Could not save the file. Choose another name or folder. {e}"))
    }
}

/// The real folder of a file to write, unless it is in a project's own storage.
pub(super) fn folder(files: &Files, file: &Path) -> Result<PathBuf, String> {
    let dir = file.parent().ok_or("Choose a folder.")?;
    let dest = dir
        .canonicalize()
        .map_err(|e| format!("Folder unavailable. Choose a folder and retry. {e}"))?;
    if let Some(root) = files.assets.parent().filter(|p| !p.as_os_str().is_empty()) {
        let root = root
            .canonicalize()
            .map_err(|e| format!("Project folder unavailable. {e}"))?;
        if dest.starts_with(root) {
            return Err("Choose a folder outside the project’s internal storage.".into());
        }
    }
    for parent in dest.ancestors() {
        if parent.join("project.json").is_file() && parent.join("assets").is_dir() {
            return Err("Choose a folder outside the project’s internal storage.".into());
        }
    }
    Ok(dest)
}

pub(super) fn run(r: &Request, policy: Policy, progress: &Arc<Progress>) -> Result<End, String> {
    let dest = folder(&r.files, &r.file)?;
    let mut file = dest.join(r.file.file_name().ok_or("Enter a file name.")?);
    let replace = match policy {
        Policy::Both => {
            file = alternate(&file)?;
            None
        }
        Policy::Ask => {
            if let Some(old) = existing(&file)? {
                return Ok(End::Conflict(old));
            }
            None
        }
        Policy::Replace(old) => {
            if existing(&file)? != Some(old) {
                return Err("The destination changed. Please check the file again.".into());
            }
            Some(old)
        }
    };
    if r.compile && !r.doc.scenes.is_empty() {
        emotion_scenes::build(&r.doc.scenes, &r.files.cache)
            .map_err(|e| format!("Its scenes do not compile. {e}"))?;
    }
    let target = r.how.target_bytes(&r.doc, r.frames.len() as u32, r.audio());
    check_space(&dest, target)?;
    check_space(&std::env::temp_dir(), target)?;
    let staging = tempfile::Builder::new()
        .prefix(".emotion-")
        .tempdir_in(&dest)
        .map_err(|e| {
            format!(
                "Cannot write to {}. Choose another folder. {e}",
                dest.display()
            )
        })?;
    let staged = staging.path().join("video.mp4");
    if progress.cancelled() {
        return Ok(End::Cancelled);
    }
    match emotion_render::export_range(&r.doc, &r.files, r.how, r.frames.clone(), &staged, progress)
    {
        Err(Error::Aborted) => return Ok(End::Cancelled),
        Err(Error::MissingRequiredMedia(name)) => {
            return Err(format!(
                "Missing media · {name}. Restore the source in Media."
            ));
        }
        Err(e) => return Err(e.to_string()),
        Ok(()) => {}
    }
    let bytes = fs::metadata(&staged).map_err(|e| e.to_string())?.len();
    if progress.cancelled() {
        return Ok(End::Cancelled);
    }
    publish(&staged, &file, replace)?;
    Ok(End::Done { file, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn internal_storage_disconnected_drives_and_cancelled_replacements_are_safe() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        let assets = root.join("assets");
        fs::create_dir_all(&assets).unwrap();
        #[cfg(windows)]
        let alias = assets.clone();
        #[cfg(unix)]
        let alias = tmp.path().join("alias");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&assets, &alias).unwrap();
        let mut request = Request {
            doc: Arc::new(emotion_project::Project::demo()),
            files: Arc::new(emotion_project::Files {
                assets,
                cache: root.join("cache"),
            }),
            frames: 0..10,
            how: super::super::Choice::default().how(),
            file: alias.join("source.mp4"),
            compile: false,
        };
        let progress = Arc::new(Progress::default());
        assert!(run(&request, Policy::Ask, &progress).is_err());
        request.file = tmp.path().join("missing/movie.mp4");
        assert!(run(&request, Policy::Ask, &progress).is_err());
        request.file = tmp.path().join("out.mp4");
        fs::write(&request.file, b"original").unwrap();
        let End::Conflict(old) = run(&request, Policy::Ask, &progress).unwrap() else {
            panic!()
        };
        progress.cancel();
        assert!(matches!(
            run(&request, Policy::Replace(old), &progress),
            Ok(End::Cancelled)
        ));
        assert_eq!(fs::read(&request.file).unwrap(), b"original");
        assert_eq!(
            fs::read_dir(tmp.path()).unwrap().count(),
            2 + usize::from(cfg!(unix))
        );
    }

    #[test]
    fn publication_does_not_overwrite_an_unexpected_destination() {
        let d = tempfile::tempdir().unwrap();
        let out = d.path().join("Tết.mp4");
        let tmp = d.path().join("new");
        fs::write(&tmp, b"new").unwrap();
        fs::write(&out, b"old").unwrap();
        let old = existing(&out).unwrap();
        assert!(publish(&tmp, &out, None).is_err());
        assert_eq!(alternate(&out).unwrap(), d.path().join("Tết 2.mp4"));
        fs::rename(&out, d.path().join("original")).unwrap();
        fs::write(&out, b"other").unwrap();
        assert!(publish(&tmp, &out, old).is_err());
        assert_eq!(fs::read(&out).unwrap(), b"other");
        publish(&tmp, &out, existing(&out).unwrap()).unwrap();
        assert_eq!(fs::read(&out).unwrap(), b"new");
        let link = d.path().join("alias");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&out, &link).unwrap();
        #[cfg(windows)]
        fs::hard_link(&out, &link).unwrap();
        assert!(existing(&link).is_err());
    }
}
