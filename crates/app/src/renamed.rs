//! Keeps settings, keys, models and generated audio when the bundle id changes.
use crate::services::vault;
use crate::studio::OLD_APP_ID;
use std::{fs, io, os::unix::fs::symlink, path::Path};

/// Moves the folder of the old id to the new one, once. A failure leaves the old folder as it is.
pub fn move_old_folder() {
    let moved = vault::app_dir().and_then(|new| adopt(&new.with_file_name(OLD_APP_ID), &new));
    if let Err(error) = moved {
        tracing::warn!(%error, "Could not move the app folder to the new bundle id");
    }
}

/// Leaves a link behind, because the settings and the Python tools hold absolute paths into the
/// old folder. Never merges: two real folders are an error and both stay untouched.
fn adopt(old: &Path, new: &Path) -> io::Result<bool> {
    match old.symlink_metadata() {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    }
    if new.symlink_metadata().is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(old, new)?;
    symlink(new.file_name().ok_or(io::ErrorKind::InvalidInput)?, old)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::APP_ID;

    #[test]
    fn moves_once_and_old_paths_still_work() {
        let temp = tempfile::tempdir().unwrap();
        let (old, new) = (temp.path().join(OLD_APP_ID), temp.path().join(APP_ID));
        assert!(!adopt(&old, &new).unwrap());
        assert!(!new.exists());

        fs::create_dir_all(old.join("models")).unwrap();
        fs::write(old.join("models/a.bin"), "model").unwrap();
        assert!(adopt(&old, &new).unwrap());
        assert!(new.symlink_metadata().unwrap().is_dir());
        assert_eq!(fs::read(new.join("models/a.bin")).unwrap(), b"model");
        assert_eq!(fs::read(old.join("models/a.bin")).unwrap(), b"model");
        assert!(!adopt(&old, &new).unwrap());
    }

    #[test]
    fn never_touches_an_existing_new_folder() {
        let temp = tempfile::tempdir().unwrap();
        let (old, new) = (temp.path().join(OLD_APP_ID), temp.path().join(APP_ID));
        for (dir, text) in [(&old, "old"), (&new, "new")] {
            fs::create_dir(dir).unwrap();
            fs::write(dir.join("prefs.json"), text).unwrap();
        }
        assert!(adopt(&old, &new).is_err());
        assert_eq!(fs::read(old.join("prefs.json")).unwrap(), b"old");
        assert_eq!(fs::read(new.join("prefs.json")).unwrap(), b"new");
    }

    #[test]
    fn bundle_id_matches_the_manifest() {
        let manifest = include_str!("../Cargo.toml");
        assert!(manifest.contains(&format!("\nid = \"{APP_ID}\"\n")));
    }
}
