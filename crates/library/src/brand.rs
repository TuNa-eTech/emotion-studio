//! Local brand kits. Drafts, approved versions and logos live outside projects.
//! A successful atomic head replacement commits a new draft or publication.
use crate::dna::files;
pub use crate::dna::uid;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

mod exceptions;
mod package;
mod variants;
pub mod video;
pub use variants::{Conflict, Sync};
#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Kit {
    pub id: String,
    pub name: String,
    pub tags: String,
    pub revision: u64,
    pub draft: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<Pin>,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub group: String,
    pub role: String,
    pub color: String,
    /// SHA-256 of a PNG in this kit, never a source path.
    pub logo: String,
    pub font: String,
    pub term: String,
    pub note: String,
    pub when: String,
    pub source: String,
    /// Fraction of the shorter canvas side.
    pub size: Option<f32>,
    /// Center coordinates relative to the canvas.
    pub position: Option<[f32; 2]>,
    /// Fraction of canvas width.
    pub width: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub id: String,
    pub revision: u64,
}

fn normalized(s: &str) -> String {
    s.trim().nfc().flat_map(char::to_lowercase).collect()
}

impl Item {
    fn conditions(&self) -> Result<BTreeMap<String, String>> {
        let mut pairs = BTreeMap::new();
        for line in self.when.lines().filter(|line| !line.trim().is_empty()) {
            let (key, value) = line
                .split_once('=')
                .ok_or("Use one key=value condition per line.")?;
            if key.trim().is_empty()
                || value.trim().is_empty()
                || pairs.insert(normalized(key), normalized(value)).is_some()
            {
                return Err("Conditions need distinct keys and non-empty values.".into());
            }
        }
        Ok(pairs)
    }

    /// A known mismatch wins over an unknown fact. Unknowns require review.
    pub fn matches(&self, context: &BTreeMap<String, String>) -> Result<bool> {
        let mut missing = None;
        for (key, value) in self.conditions()? {
            let mut values = context
                .iter()
                .filter(|(k, v)| normalized(k) == key && !v.trim().is_empty())
                .map(|(_, v)| normalized(v));
            match values.next() {
                Some(actual) if values.any(|other| other != actual) => {
                    return Err(format!("Conflicting values for {key}."));
                }
                Some(actual) if actual != value => return Ok(false),
                None => missing = Some(key),
                _ => {}
            }
        }
        match missing {
            Some(key) => Err(format!("Needs {key}.")),
            None => Ok(true),
        }
    }
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

impl Kit {
    pub fn pin(&self) -> Pin {
        Pin {
            id: self.id.clone(),
            revision: self.revision,
        }
    }

    pub fn validate(&self) -> Result<()> {
        files::validate_id(&self.id)?;
        if self.name.trim().is_empty()
            || self.name.len() > 1024
            || self.tags.len() > 8192
            || self.items.len() > 4096
        {
            return Err("Check kit name, tags and item count.".into());
        }
        if let Some(pin) = &self.base {
            files::validate_id(&pin.id)?;
            if pin.id == self.id || pin.revision == 0 {
                return Err("Invalid variant base.".into());
            }
        }
        let mut ids = HashSet::new();
        for i in &self.items {
            files::validate_id(&i.id)?;
            if !ids.insert(&i.id)
                || i.name.trim().is_empty()
                || [
                    &i.name, &i.group, &i.role, &i.source, &i.when, &i.note, &i.term,
                ]
                .iter()
                .any(|s| s.len() > 16384 || s.contains('\0'))
            {
                return Err("Each item needs a unique ID, a name and valid text.".into());
            }
            if !i.color.is_empty()
                && !(i.color.len() == 7
                    && i.color.starts_with('#')
                    && i.color[1..].bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err("Use #RRGGBB for colors.".into());
            }
            if !i.logo.is_empty() && (!i.font.is_empty() || !i.term.is_empty()) {
                return Err("Keep fonts and protected terms separate from PNG logos.".into());
            }
            if !i.font.is_empty() && !valid_hash(&i.font) {
                return Err("Invalid font reference.".into());
            }
            if !i.logo.is_empty() && !valid_hash(&i.logo) {
                return Err("Invalid logo reference.".into());
            }
            if [i.width, i.size]
                .into_iter()
                .flatten()
                .any(|n| !(n > 0. && n <= 1.))
                || i.position
                    .is_some_and(|p| p.into_iter().any(|n| !(0.0..=1.0).contains(&n)))
            {
                return Err(
                    "Choose a positive size up to 100% and a position inside the frame.".into(),
                );
            }
            i.conditions()?;
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format: u32,
    kit: Kit,
}

impl Record {
    fn read(path: &Path, id: &str) -> Result<Kit> {
        let Self { format, kit } = files::read(path)?;
        if format != 1 || kit.id != id || kit.draft == 0 || kit.revision > kit.draft {
            return Err("Unsupported or invalid brand kit. Original data retained.".into());
        }
        kit.validate()?;
        Ok(kit)
    }
}

#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

const TRASH: &str = "trashed.json";
const HEAD: &str = "head.json";

impl Store {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.join(".brand-kits"),
        }
    }

    fn dir(&self, id: &str, create: bool) -> Result<PathBuf> {
        let dir = self.location(id, create)?;
        if files::regular_or_absent(&dir.join(TRASH))? {
            return Err("Restore this brand kit first.".into());
        }
        Ok(dir)
    }
    fn location(&self, id: &str, create: bool) -> Result<PathBuf> {
        files::validate_id(id)?;
        files::directory(&self.root, false)?;
        let dir = self.root.join(id);
        files::directory(&dir, create)?;
        Ok(dir)
    }

    pub fn draft(&self, id: &str) -> Result<Kit> {
        Record::read(&self.dir(id, false)?.join(HEAD), id)
    }

    pub fn list(&self) -> Result<Vec<Kit>> {
        self.collect(HEAD)
    }
    pub fn trashed(&self) -> Result<Vec<Kit>> {
        self.collect(TRASH)
    }
    fn collect(&self, file: &str) -> Result<Vec<Kit>> {
        if !self.root.try_exists().map_err(|e| e.to_string())? {
            return Ok(vec![]);
        }
        files::directory(&self.root, false)?;
        let mut kits = vec![];
        for entry in fs::read_dir(&self.root).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.file_type().is_ok_and(|t| t.is_dir())
                && let Ok(id) = entry.file_name().into_string()
                && let Ok(dir) = self.location(&id, false)
                && let Ok(kit) = Record::read(&dir.join(file), &id)
            {
                kits.push(kit);
            }
        }
        kits.sort_by_cached_key(|k| (normalized(&k.name), k.id.clone()));
        Ok(kits)
    }

    pub fn version(&self, pin: &Pin) -> Result<Kit> {
        let live = self.draft(&pin.id)?;
        if pin.revision == 0 || pin.revision > live.revision {
            return Err("Choose a saved brand kit version.".into());
        }
        let path = self
            .dir(&pin.id, false)?
            .join(format!("v{}.json", pin.revision));
        let kit = Record::read(&path, &pin.id)?;
        if kit.revision != pin.revision || kit.draft > live.draft {
            return Err("Invalid brand kit version.".into());
        }
        Ok(kit)
    }

    pub fn save(&self, k: &mut Kit) -> Result<()> {
        self.commit(k, false)
    }
    pub fn publish(&self, k: &mut Kit) -> Result<()> {
        self.commit(k, true)
    }

    fn commit(&self, k: &mut Kit, publish: bool) -> Result<()> {
        k.validate()?;
        let _lock = files::lock(&self.root)?;
        let dir = self.dir(&k.id, true)?;
        let head = dir.join(HEAD);
        let expected = if files::regular_or_absent(&head)? {
            let live = Record::read(&head, &k.id)?;
            // Only a new kit can acquire a parent. This keeps the ancestry
            // acyclic and allows detached snapshots to work while a parent is trashed.
            if live.base.as_ref().map(|pin| &pin.id) != k.base.as_ref().map(|pin| &pin.id) {
                return Err("Create a new variant to change its parent.".into());
            }
            if live.base != k.base
                && let Some(pin) = &k.base
            {
                self.version(pin)?;
            }
            (live.draft, live.revision)
        } else {
            if let Some(pin) = &k.base {
                self.version(pin)?;
            }
            (0, 0)
        };
        if (k.draft, k.revision) != expected {
            return Err("This brand kit changed. Reopen it before saving.".into());
        }
        let mut next = k.clone();
        next.draft = k.draft.checked_add(1).ok_or("Draft limit reached.")?;
        if publish {
            if k.items.is_empty() {
                return Err("Add an item before saving a version.".into());
            }
            for (kind, hash) in k.assets() {
                self.asset(&k.id, kind, hash)?;
            }
            next.revision = k.revision.checked_add(1).ok_or("Version limit reached.")?;
        }
        let record = Record {
            format: 1,
            kit: next,
        };
        if publish {
            // A previous failed publish can leave a staged, unreachable version.
            // Under the writer lock only the slot beyond the current head is replaceable.
            files::write(&dir.join(format!("v{}.json", record.kit.revision)), &record)?;
        }
        files::write(&head, &record)?;
        *k = record.kit;
        Ok(())
    }

    fn pins(&self) -> Result<BTreeMap<String, Pin>> {
        let path = self.root.join("pins.json");
        if !self.root.try_exists().map_err(|e| e.to_string())? {
            return Ok(BTreeMap::new());
        }
        files::directory(&self.root, false)?;
        if !files::regular_or_absent(&path)? {
            return Ok(BTreeMap::new());
        }
        files::read(&path)
    }
    pub fn pin(&self, project: &str) -> Result<Option<Pin>> {
        Ok(self.pins()?.remove(project))
    }
    pub fn set_pin(&self, project: &str, pin: Option<&Pin>) -> Result<()> {
        let _lock = files::lock(&self.root)?;
        if project.is_empty() {
            return Err("Choose a project first.".into());
        }
        let mut pins = self.pins()?;
        if let Some(pin) = pin {
            self.version(pin)?;
            pins.insert(project.into(), pin.clone());
        } else {
            pins.remove(project);
        }
        files::write(&self.root.join("pins.json"), &pins)
    }

    pub fn read_chat<T: DeserializeOwned + Default>(&self, id: &str) -> Result<T> {
        files::validate_id(id)?;
        if !self.root.try_exists().map_err(|e| e.to_string())? {
            return Ok(T::default());
        }
        files::directory(&self.root, false)?;
        if !self.root.join(id).try_exists().map_err(|e| e.to_string())? {
            return Ok(T::default());
        }
        let path = self.dir(id, false)?.join("chat.json");
        if !files::regular_or_absent(&path)? {
            return Ok(T::default());
        }
        files::read(&path)
    }
    pub fn write_chat<T: Serialize>(&self, id: &str, data: &T) -> Result<()> {
        let _lock = files::lock(&self.root)?;
        files::write(&self.dir(id, true)?.join("chat.json"), data)
    }

    pub fn import_logo(&self, id: &str, path: &Path) -> Result<String> {
        files::validate_id(id)?;
        self.put_asset(id, "png", &read_asset(path)?)
    }
    fn check_logo(bytes: &[u8]) -> Result<()> {
        let mut reader = png::Decoder::new(Cursor::new(bytes))
            .read_info()
            .map_err(|_| "Choose a valid PNG logo.")?;
        let info = reader.info();
        if info.animation_control.is_some()
            || u64::from(info.width) * u64::from(info.height) > 16_777_216
        {
            return Err("Use a still PNG logo up to 16 megapixels.".into());
        }
        let size = reader
            .output_buffer_size()
            .filter(|n| *n <= 64 * 1024 * 1024)
            .ok_or("Logo too large.")?;
        reader
            .next_frame(&mut vec![0; size])
            .map_err(|_| "Cannot decode this logo.")?;
        reader.finish().map_err(|_| "Incomplete PNG logo.")?;
        Ok(())
    }

    pub fn import_font(&self, id: &str, path: &Path) -> Result<String> {
        files::validate_id(id)?;
        self.put_asset(id, "font", &read_asset(path)?)
    }

    fn put_asset(&self, id: &str, kind: &str, bytes: &[u8]) -> Result<String> {
        if bytes.len() > 16 * 1024 * 1024 {
            return Err("Asset exceeds 16 MiB.".into());
        }
        match kind {
            "png" => Self::check_logo(bytes)?,
            "font" => check_font(bytes)?,
            _ => return Err("Unknown asset type.".into()),
        }
        let hash = format!("{:x}", Sha256::digest(bytes));
        let _lock = files::lock(&self.root)?;
        let dir = self.dir(id, true)?;
        let dest = dir.join(format!("{hash}.{kind}"));
        if files::regular_or_absent(&dest)? && self.asset(id, kind, &hash).is_ok() {
            return Ok(hash);
        }
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        temp.write_all(bytes)
            .and_then(|()| temp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        temp.persist(dest).map_err(|e| e.to_string())?;
        Ok(hash)
    }

    pub fn logo(&self, id: &str, hash: &str) -> Result<PathBuf> {
        self.asset(id, "png", hash)
    }
    pub fn font(&self, id: &str, hash: &str) -> Result<PathBuf> {
        self.asset(id, "font", hash)
    }
    fn asset(&self, id: &str, kind: &str, hash: &str) -> Result<PathBuf> {
        if !valid_hash(hash) {
            return Err("Choose a valid kit asset.".into());
        }
        let path = self.dir(id, false)?.join(format!("{hash}.{kind}"));
        let bytes = read_asset(&path)?;
        if format!("{:x}", Sha256::digest(bytes)) != hash {
            return Err("This asset changed. Import it again.".into());
        }
        Ok(path)
    }
}

fn read_asset(path: &Path) -> Result<Vec<u8>> {
    const MAX: u64 = 16 * 1024 * 1024;
    if !files::regular_or_absent(path)? {
        return Err("Asset file missing.".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(MAX + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX {
        return Err("Asset exceeds 16 MiB.".into());
    }
    Ok(bytes)
}

fn check_font(bytes: &[u8]) -> Result<()> {
    let error = "Choose one TrueType or OpenType font with a Unicode family name.";
    if ttf_parser::fonts_in_collection(bytes).is_some() {
        return Err(error.into());
    }
    let face = ttf_parser::Face::parse(bytes, 0).map_err(|_| error)?;
    let tables = face.tables();
    if (tables.glyf.is_none() && tables.cff.is_none())
        || !face.names().into_iter().any(|n| {
            n.name_id == ttf_parser::name_id::FAMILY
                && n.to_string().is_some_and(|s| !s.trim().is_empty())
        })
    {
        return Err(error.into());
    }
    Ok(())
}

impl Store {
    pub fn usages(&self, id: &str) -> Result<Vec<(String, Pin)>> {
        files::validate_id(id)?;
        Ok(self
            .pins()?
            .into_iter()
            .filter(|(_, pin)| pin.id == id)
            .collect())
    }

    // Renaming just the head makes all versions, assets and chats inaccessible
    // without freeing the ID for a stale editor or changing project pins.
    pub fn trash(&self, kit: &Kit) -> Result<()> {
        let _lock = files::lock(&self.root)?;
        let dir = self.dir(&kit.id, false)?;
        if self.draft(&kit.id)? != *kit {
            return Err("Reopen the saved draft before deleting.".into());
        }
        fs::rename(dir.join(HEAD), dir.join(TRASH)).map_err(|e| e.to_string())
    }

    pub fn restore(&self, id: &str) -> Result<Kit> {
        let _lock = files::lock(&self.root)?;
        let dir = self.location(id, false)?;
        if files::regular_or_absent(&dir.join(HEAD))? {
            return Err("This kit is already active.".into());
        }
        let path = dir.join(TRASH);
        let mut kit = Record::read(&path, id)?;
        kit.draft = kit.draft.checked_add(1).ok_or("Draft limit reached.")?;
        files::write(
            &path,
            &Record {
                format: 1,
                kit: kit.clone(),
            },
        )?;
        fs::rename(path, dir.join(HEAD)).map_err(|e| e.to_string())?;
        Ok(kit)
    }

    pub fn restore_version(&self, kit: &Kit, revision: u64) -> Result<Kit> {
        let mut next = self.version(&Pin {
            id: kit.id.clone(),
            revision,
        })?;
        next.revision = kit.revision;
        next.draft = kit.draft;
        self.save(&mut next)?;
        Ok(next)
    }
}
