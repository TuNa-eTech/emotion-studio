//! Local, passwordless provider credentials. A copy of the encrypted record alone is
//! insufficient to recover the API key. A process with access to both files can.
use super::NO_KEY;
use crate::studio::APP_ID;
use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

const RECORD: &str = "elevenlabs.enc";
const KEY: &str = "elevenlabs.key";
const HEADER: &[u8] = b"EmotionStudio/ElevenLabs/v1";
const SAVE_ERROR: &str = "Could not save the encrypted key. Check app storage and permissions.";
const MAX_RECORD: u64 = 16 * 1024;

struct Store(PathBuf);

// A potentially unreceived request has a separate, short-lived encrypted
// copy. Use the existing device-local storage rules without expanding the
// credential size limit. Delete both files as soon as the job is confirmed.
pub(crate) struct Submission(Store);
impl Submission {
    const LIMIT: u64 = 128 * 1024;
    pub fn new(dir: PathBuf) -> Self {
        Self(Store(dir))
    }
    pub fn save(&self, body: &str) -> io::Result<()> {
        let _guard = self.0.lock()?;
        self.0.write_with_limit(body, Self::LIMIT)
    }
    pub fn read(&self) -> io::Result<Zeroizing<String>> {
        self.0.read_with_limit(Self::LIMIT)
    }
    pub fn discard(&self) {
        if self.0.record().exists() || self.0.master().exists() {
            let _ = self.0.remove();
        }
    }
}

pub(crate) fn app_dir() -> io::Result<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = std::env::home_dir().map(|p| p.join("Library/Application Support"));
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(any(target_os = "macos", windows)))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|p| p.join(".local/share")));
    let base = base
        .filter(|p| p.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(base.join(APP_ID))
}

fn local() -> io::Result<Store> {
    Ok(Store(app_dir()?.join("credentials")))
}

pub(crate) const PRIMARY: &str = "elevenlabs-primary";
/// The sign-in to Emotion Studio itself, see `account.rs`.
pub(crate) const STUDIO: &str = "studio";
fn scoped(id: &str) -> io::Result<Store> {
    if id == PRIMARY {
        return local();
    }
    if id == STUDIO {
        return Ok(Store(app_dir()?.join("accounts").join(STUDIO)));
    }
    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(Store(app_dir()?.join("accounts").join(id)))
}
pub(crate) fn revision(id: &str) -> Result<String, String> {
    scoped(id)
        .and_then(|s| read_file(&s.record()))
        .map(|data| emotion_ai_core::digest(&data))
        .map_err(|_| "Account no longer available".into())
}
pub(crate) fn read_account(id: &str) -> Result<Zeroizing<String>, String> {
    scoped(id)
        .and_then(|s| s.read())
        .map_err(|_| "Cannot read this account. Reconnect in Voice & Audio.".into())
}
pub(crate) fn save_account(id: &str, key: &str) -> Result<(), String> {
    scoped(id)
        .and_then(|s| s.save(key))
        .map_err(|_| SAVE_ERROR.into())
}
pub(crate) fn delete_account(id: &str) -> Result<(), String> {
    scoped(id)
        .and_then(|s| s.remove())
        .map_err(|_| "Cannot remove this local key.".into())
}

pub(super) fn present() -> bool {
    local().is_ok_and(|s| s.record().is_file())
}

pub(super) fn get() -> Result<Zeroizing<String>, String> {
    local().and_then(|s| s.read()).map_err(|_| NO_KEY.into())
}

pub(super) fn put(key: &str) -> Result<(), String> {
    local()
        .and_then(|s| s.save(key))
        .map_err(|_| SAVE_ERROR.into())
}

pub(super) fn remove() -> Result<(), String> {
    local()
        .and_then(|s| s.remove())
        .map_err(|_| "Could not remove the local key.".into())
}

fn private(path: &Path, dir: bool) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if (dir && !meta.is_dir()) || (!dir && !meta.is_file()) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o077 != 0 || meta.uid() != rustix::process::geteuid().as_raw() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

fn read_file(path: &Path) -> io::Result<Zeroizing<Vec<u8>>> {
    read_limited(path, MAX_RECORD)
}

fn read_limited(path: &Path, limit: u64) -> io::Result<Zeroizing<Vec<u8>>> {
    private(path, false)?;
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    let mut buf = Zeroizing::new(Vec::new());
    options.open(path)?.take(limit + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(buf)
}

impl Store {
    // Serialize initial key creation, replacement, migration and removal across app instances.
    fn lock(&self) -> io::Result<File> {
        let mut dir = fs::DirBuilder::new();
        dir.recursive(true);
        let mut options = File::options();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
            dir.mode(0o700);
            options
                .mode(0o600)
                .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
        }
        dir.create(&self.0)?;
        private(&self.0, true)?;
        let lock = options.open(self.0.join(".lock"))?;
        lock.lock()?;
        Ok(lock)
    }

    fn record(&self) -> PathBuf {
        self.0.join(if self.0.ends_with("credentials") {
            RECORD
        } else {
            "secret.enc"
        })
    }
    fn master(&self) -> PathBuf {
        self.0.join(if self.0.ends_with("credentials") {
            KEY
        } else {
            "secret.key"
        })
    }
    fn aad(&self) -> Vec<u8> {
        let mut data = HEADER.to_vec();
        if let Some(id) = self
            .0
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|v| *v != "credentials")
        {
            data.extend_from_slice(id.as_bytes());
        }
        data
    }
    fn cipher(&self) -> io::Result<RandomizedNonceKey> {
        let key = read_file(&self.master())?;
        RandomizedNonceKey::new(&AES_256_GCM, &key).map_err(|_| io::ErrorKind::InvalidData.into())
    }

    fn read(&self) -> io::Result<Zeroizing<String>> {
        self.read_with_limit(MAX_RECORD)
    }

    fn read_with_limit(&self, limit: u64) -> io::Result<Zeroizing<String>> {
        private(&self.0, true)?;
        let mut data = read_limited(&self.record(), limit)?;
        let invalid = io::ErrorKind::InvalidData;
        if !data.starts_with(HEADER) || data.len() < HEADER.len() + NONCE_LEN {
            return Err(invalid.into());
        }
        let (nonce, ciphertext) = data[HEADER.len()..].split_at_mut(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| invalid)?;
        let bytes = self
            .cipher()?
            .open_in_place(nonce, Aad::from(self.aad()), ciphertext)
            .map_err(|_| invalid)?;
        let key = std::str::from_utf8(bytes).map_err(|_| invalid)?;
        Ok(Zeroizing::new(key.to_owned()))
    }

    fn save(&self, key: &str) -> io::Result<()> {
        let _guard = self.lock()?;
        self.write(key)
    }

    fn write(&self, key: &str) -> io::Result<()> {
        self.write_with_limit(key, MAX_RECORD)
    }

    fn write_with_limit(&self, key: &str, limit: u64) -> io::Result<()> {
        let record = self.record();
        let master = self.master();
        if key.is_empty()
            || key.len() + HEADER.len() + NONCE_LEN + AES_256_GCM.tag_len() > limit as usize
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if record.try_exists()? {
            private(&record, false)?;
        } else if !master.try_exists()? {
            let mut bytes = Zeroizing::new([0u8; 32]);
            aws_lc_rs::rand::fill(&mut *bytes).map_err(|_| io::ErrorKind::Other)?;
            let mut tmp = NamedTempFile::new_in(&self.0)?;
            tmp.write_all(&*bytes)?;
            tmp.as_file().sync_all()?;
            tmp.persist_noclobber(master)?;
        }
        let mut ciphertext = Zeroizing::new(key.as_bytes().to_vec());
        let nonce = self
            .cipher()?
            .seal_in_place_append_tag(Aad::from(self.aad()), &mut *ciphertext)
            .map_err(|_| io::ErrorKind::Other)?;
        let mut tmp = NamedTempFile::new_in(&self.0)?;
        tmp.write_all(HEADER)?;
        tmp.write_all(nonce.as_ref())?;
        tmp.write_all(&ciphertext)?;
        tmp.as_file().sync_all()?;
        tmp.persist(record)?;
        Ok(())
    }

    fn remove(&self) -> io::Result<()> {
        let _guard = self.lock()?;
        for name in [self.record(), self.master()] {
            if let Err(e) = fs::remove_file(name)
                && e.kind() != io::ErrorKind::NotFound
            {
                return Err(e);
            }
        }
        Ok(())
    }

    #[cfg(any(target_os = "macos", test))]
    fn migrate(&self, key: &str, delete_old: impl FnOnce() -> bool) -> io::Result<bool> {
        let _guard = self.lock()?;
        if !self.record().try_exists()? {
            self.write(key)?;
        }
        // Allow retry after interrupted cleanup, but never overwrite a different local key.
        if self.read()?.as_str() != key {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        #[cfg(unix)]
        File::open(&self.0)?.sync_all()?;
        Ok(delete_old())
    }
}

#[cfg(target_os = "macos")]
pub(super) fn move_from_keychain() -> Result<super::eleven::Catalog, String> {
    use crate::studio::OLD_APP_ID;
    use security_framework::passwords::{delete_generic_password, get_generic_password};
    const ACCOUNT: &str = "ElevenLabs";
    // macOS Keychain is shared even with a separate sandbox HOME.
    if crate::account::polar_sandbox() {
        return Err("Keychain migration is unavailable in Polar Sandbox.".into());
    }
    let bytes = Zeroizing::new(
        get_generic_password(OLD_APP_ID, ACCOUNT)
            .map_err(|_| "No readable ElevenLabs key in Keychain.")?,
    );
    let key = std::str::from_utf8(&bytes).map_err(|_| "Invalid key in Keychain.")?;
    let mut catalog = super::eleven::load(key)?;
    let removed = local()
        .and_then(|s| {
            s.migrate(key, || {
                // A different build may have replaced the Keychain entry during the network call.
                get_generic_password(OLD_APP_ID, ACCOUNT)
                    .map(Zeroizing::new)
                    .is_ok_and(|current| *current == *bytes)
                    && delete_generic_password(OLD_APP_ID, ACCOUNT).is_ok()
            })
        })
        .map_err(|_| "Could not verify the local copy. Keychain was left unchanged.")?;
    if !removed {
        let warning = catalog.warning.get_or_insert_default();
        warning.insert_str(0, "Saved locally. The original is still in Keychain. ");
    }
    Ok(catalog)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "example-credential-for-local-tests";
    fn fixture() -> (tempfile::TempDir, Store) {
        let temp = tempfile::tempdir().unwrap();
        let store = Store(temp.path().join("credentials"));
        (temp, store)
    }

    #[test]
    fn encrypted_round_trip_across_reopens_replace_and_remove() {
        let (_temp, store) = fixture();
        assert!(store.read().is_err());
        assert!(!store.0.exists());
        store.save(SAMPLE).unwrap();
        let record = store.0.join(RECORD);
        let master = store.0.join(KEY);
        let first = fs::read(&record).unwrap();
        assert!(!first.windows(SAMPLE.len()).any(|w| w == SAMPLE.as_bytes()));
        let original_key = fs::read(&master).unwrap();
        assert_eq!(original_key.len(), 32);
        let reopened = Store(store.0.clone());
        assert_eq!(reopened.read().unwrap().as_str(), SAMPLE);
        reopened.save(SAMPLE).unwrap();
        assert_ne!(fs::read(&record).unwrap(), first);
        assert_eq!(fs::read(&master).unwrap(), original_key);
        assert!(store.save(&"x".repeat(MAX_RECORD as usize)).is_err());
        assert_eq!(reopened.read().unwrap().as_str(), SAMPLE);
        store.save("replacement").unwrap();
        assert_eq!(reopened.read().unwrap().as_str(), "replacement");
        store.remove().unwrap();
        assert!(!record.exists() && !master.exists());
        assert!(reopened.read().is_err());
        store.save(SAMPLE).unwrap();
        assert_ne!(fs::read(&master).unwrap(), original_key);
    }

    #[test]
    fn tampering_and_missing_master_fail_closed() {
        let (_temp, store) = fixture();
        store.save(SAMPLE).unwrap();
        let path = store.0.join(RECORD);
        let bytes = fs::read(&path).unwrap();
        for position in [0, HEADER.len(), HEADER.len() + NONCE_LEN, bytes.len() - 1] {
            let mut modified = bytes.clone();
            modified[position] ^= 1;
            fs::write(&path, modified).unwrap();
            assert!(store.read().is_err());
        }
        fs::write(&path, HEADER).unwrap();
        assert!(store.read().is_err());
        fs::write(&path, &bytes).unwrap();
        let master = store.0.join(KEY);
        fs::write(&master, [0; 32]).unwrap();
        assert!(store.read().is_err());
        fs::remove_file(&master).unwrap();
        assert!(store.read().is_err());
        assert!(store.save("replacement").is_err());
        assert!(!master.exists());
        assert_eq!(fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn migration_verifies_before_cleanup_and_never_overwrites() {
        let (_temp, store) = fixture();
        let removed = store
            .migrate(SAMPLE, || {
                assert_eq!(store.read().unwrap().as_str(), SAMPLE);
                false
            })
            .unwrap();
        assert!(!removed);
        assert!(store.migrate("another-key", || panic!()).is_err());
        assert!(store.migrate(SAMPLE, || true).unwrap());
        fs::write(store.0.join(RECORD), b"corrupt").unwrap();
        assert!(store.migrate(SAMPLE, || panic!()).is_err());
        store.remove().unwrap();
        fs::create_dir(store.0.join(KEY)).unwrap();
        assert!(store.migrate(SAMPLE, || panic!()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn permissions_are_private_and_symlinks_are_rejected() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let (temp, store) = fixture();
        store.save(SAMPLE).unwrap();
        for (path, mode) in [
            (&store.0, 0o700),
            (&store.0.join(KEY), 0o600),
            (&store.0.join(RECORD), 0o600),
        ] {
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode() & 0o777,
                mode
            );
        }
        let key = store.0.join(KEY);
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(store.read().is_err());
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
        let other = temp.path().join("outside");
        fs::rename(&key, &other).unwrap();
        symlink(&other, &key).unwrap();
        assert!(store.read().is_err());
        assert!(store.save("replacement").is_err());
        store.remove().unwrap();
        assert!(other.exists());
    }
}

#[cfg(test)]
mod account_tests {
    use super::*;
    #[test]
    fn swapping_account_directories_fails_authentication() {
        let temp = tempfile::tempdir().unwrap();
        let a = Store(temp.path().join("a"));
        let b = Store(temp.path().join("b"));
        a.save("fake-a").unwrap();
        b.save("fake-b").unwrap();
        assert_eq!(b.read().unwrap().as_str(), "fake-b");
        fs::copy(a.record(), b.record()).unwrap();
        fs::copy(a.master(), b.master()).unwrap();
        assert!(b.read().is_err());
        assert!(scoped("../fake").is_err());
        b.remove().unwrap();
        assert!(a.read().is_ok())
    }
}
