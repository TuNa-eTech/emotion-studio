//! Keep only opaque change fingerprints. No transcript, media names or folder paths.
use super::{Pin, Result, Store, files, valid_hash};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::PathBuf};

impl Store {
    fn exception_path(&self, project: &str, pin: &Pin) -> Result<PathBuf> {
        if project.is_empty() {
            return Err("Choose a project.".into());
        }
        self.version(pin)?;
        let hash = Sha256::digest(project.as_bytes());
        Ok(self
            .dir(&pin.id, false)?
            .join(format!("exceptions-{}-{hash:x}.json", pin.revision)))
    }
    pub fn exceptions(&self, project: &str, pin: &Pin) -> Result<BTreeSet<String>> {
        let path = self.exception_path(project, pin)?;
        if files::regular_or_absent(&path)? {
            files::read(&path)
        } else {
            Ok(BTreeSet::new())
        }
    }
    pub fn set_exception(&self, project: &str, pin: &Pin, change: &str, keep: bool) -> Result<()> {
        if !valid_hash(change) {
            return Err("Invalid change fingerprint.".into());
        }
        let _lock = files::lock(&self.root)?;
        let path = self.exception_path(project, pin)?;
        let mut saved: BTreeSet<String> = if files::regular_or_absent(&path)? {
            files::read(&path)?
        } else {
            BTreeSet::new()
        };
        if keep {
            saved.insert(change.to_owned());
        } else {
            saved.remove(change);
        }
        files::write(&path, &saved)
    }
}

#[test]
fn exceptions_are_local_to_the_project_and_version() {
    use super::{Item, Kit, uid};
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::new(tmp.path());
    let mut kit = Kit {
        id: uid(),
        name: "Test".into(),
        items: vec![Item {
            id: uid(),
            name: "Blue".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    s.publish(&mut kit).unwrap();
    let pin = kit.pin();
    let hash = "d".repeat(64);
    s.set_exception("A", &pin, &hash, true).unwrap();
    let s = Store::new(tmp.path());
    assert!(s.exceptions("A", &pin).unwrap().contains(&hash));
    assert!(s.exceptions("B", &pin).unwrap().is_empty());
    s.publish(&mut kit).unwrap();
    assert!(s.exceptions("A", &kit.pin()).unwrap().is_empty());
    s.set_exception("A", &pin, &hash, false).unwrap();
    assert!(s.exceptions("A", &pin).unwrap().is_empty());
}
