//! One writer at a time. Everything written by Studio is replaced in its own
//! directory, and IDs (including IDs from saved messages) are never paths.
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::Path;

use serde::{Serialize, de::DeserializeOwned};

pub(crate) fn validate_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err("Invalid library identifier.".into());
    }
    Ok(())
}

pub(crate) fn directory(path: &Path, create: bool) -> Result<(), String> {
    if create {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        if let Err(e) = builder.create(path)
            && e.kind() != ErrorKind::AlreadyExists
        {
            return Err(e.to_string());
        }
    }
    if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("Library folder unavailable.".into());
    }
    Ok(())
}

pub(crate) struct Writer(File);

impl Drop for Writer {
    fn drop(&mut self) {
        // A child between fork and exec can keep a duplicate handle alive
        // during the next draft save. End ownership at the end of this write.
        let _ = self.0.unlock();
    }
}

pub(crate) fn lock(root: &Path) -> Result<Writer, String> {
    directory(root, true)?;
    let path = root.join(".lock");
    regular_or_absent(&path)?;
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|e| e.to_string())?;
    file.try_lock()
        .map_err(|_| "Library is being edited in another window.")?;
    Ok(Writer(file))
}

pub(crate) fn regular_or_absent(path: &Path) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        _ => Err("Library storage unavailable. Check permissions.".into()),
    }
}

pub(crate) fn read<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    if !regular_or_absent(path)? {
        return Err("Library file not found.".into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("Library file is too large.".into());
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| "Cannot read library data. Original data retained.".into())
}

const MAX_FILE: u64 = 16 * 1024 * 1024;

pub(crate) fn write<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    regular_or_absent(path)?;
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("Library file is too large.".into());
    }
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(|e| e.to_string())?;
    tmp.write_all(&bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

#[test]
fn restart_save_can_reacquire_while_a_child_still_has_the_handle() {
    let dir = tempfile::tempdir().unwrap();
    let writer = lock(dir.path()).unwrap();
    let _child = writer.0.try_clone().unwrap();
    assert!(lock(dir.path()).is_err());
    drop(writer);
    assert!(lock(dir.path()).is_ok());
}
