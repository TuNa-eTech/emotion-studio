//! Bind approvals to the filesystem object and refuse to follow links when opening private files.
use std::{
    fs::{File, Metadata, OpenOptions},
    io,
    path::Path,
};

#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
#[cfg(windows)]
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
};

pub fn no_follow(options: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(unix)]
    options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    #[cfg(windows)]
    options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    options
}

pub fn open_file(path: &Path) -> io::Result<File> {
    let file = no_follow(File::options().read(true)).open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || linked(&meta) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

pub fn linked(m: &Metadata) -> bool {
    #[cfg(unix)]
    {
        m.is_symlink()
    }
    #[cfg(windows)]
    {
        m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
}

#[cfg(windows)]
fn information(path: &Path) -> io::Result<winapi_util::file::Information> {
    // Directories require BACKUP_SEMANTICS. Request attribute access only.
    let handle = File::options()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let info = winapi_util::file::information(handle)?;
    if info.file_attributes() & u64::from(FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(info)
}

pub fn directory_id(path: &Path) -> io::Result<String> {
    let m = path.symlink_metadata()?;
    if !m.is_dir() || linked(&m) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    #[cfg(unix)]
    {
        Ok(m.ino().to_string())
    }
    #[cfg(windows)]
    {
        let info = information(path)?;
        Ok(format!(
            "{}-{}",
            info.volume_serial_number(),
            info.file_index()
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    device: u64,
    inode: u64,
    #[cfg(unix)]
    changed: (i64, i64),
    #[cfg(windows)]
    changed: u64,
    pub bytes: u64,
}

impl FileStamp {
    /// A hard link cannot be replaced or removed with a single-file approval.
    pub fn inspect(path: &Path) -> io::Result<Self> {
        let m = path.symlink_metadata()?;
        if !m.is_file() || linked(&m) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        #[cfg(unix)]
        {
            if m.nlink() != 1 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(Self {
                device: m.dev(),
                inode: m.ino(),
                changed: (m.ctime(), m.ctime_nsec()),
                bytes: m.len(),
            })
        }
        #[cfg(windows)]
        {
            let info = information(path)?;
            if info.number_of_links() != 1 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(Self {
                device: info.volume_serial_number(),
                inode: info.file_index(),
                changed: info.last_write_time().ok_or(io::ErrorKind::InvalidData)?,
                bytes: info.file_size(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn file_or_directory_replaced_under_the_same_name_loses_approval() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Phim");
        fs::create_dir(&folder).unwrap();
        let id = directory_id(&folder).unwrap();
        let clip = folder.join("Tết.mp4");
        fs::write(&clip, "first").unwrap();
        let stamp = FileStamp::inspect(&clip).unwrap();
        assert!(open_file(&clip).is_ok());
        assert_eq!(directory_id(&folder).unwrap(), id);
        fs::rename(&clip, folder.join("original")).unwrap();
        fs::write(&clip, "first").unwrap();
        assert_ne!(FileStamp::inspect(&clip).unwrap(), stamp);
        fs::hard_link(&clip, folder.join("other")).unwrap();
        assert!(FileStamp::inspect(&clip).is_err());
        fs::rename(&folder, root.path().join("old")).unwrap();
        fs::create_dir(&folder).unwrap();
        assert_ne!(directory_id(&folder).unwrap(), id);
    }

    #[cfg(unix)]
    #[test]
    fn no_follow_rejects_a_link_even_when_the_target_is_a_regular_file() {
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("audio.mp3");
        let link = root.path().join("link.mp3");
        fs::write(&original, b"original").unwrap();
        std::os::unix::fs::symlink(&original, &link).unwrap();
        assert!(open_file(&link).is_err());
        assert!(FileStamp::inspect(&link).is_err());
    }
}
