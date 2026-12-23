use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::BTreeSet;

const MAX_PACKAGE: u64 = 64 * 1024 * 1024;

// No persisted paths, parent pointers, project IDs, exceptions, chat or draft history.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    format: u32,
    name: String,
    tags: String,
    items: Vec<Item>,
    assets: BTreeMap<String, String>,
}

impl Kit {
    pub(super) fn assets(&self) -> BTreeSet<(&'static str, &str)> {
        self.items
            .iter()
            .flat_map(|i| [("font", i.font.as_str()), ("png", i.logo.as_str())])
            .filter(|(_, hash)| !hash.is_empty())
            .collect()
    }
}

impl Store {
    pub(super) fn verified_bytes(&self, id: &str, kind: &str, hash: &str) -> Result<Vec<u8>> {
        let bytes = read_asset(&self.dir(id, false)?.join(format!("{hash}.{kind}")))?;
        if format!("{:x}", Sha256::digest(&bytes)) != hash {
            return Err("This kit asset changed.".into());
        }
        Ok(bytes)
    }

    pub fn export(&self, pin: &Pin, path: &Path) -> Result<()> {
        let mut kit = self.version(pin)?;
        let mut assets = BTreeMap::new();
        let mut size = 0;
        for (kind, hash) in kit.assets() {
            let data = STANDARD.encode(self.verified_bytes(&kit.id, kind, hash)?);
            size += data.len() as u64;
            if size > MAX_PACKAGE {
                return Err("Brand package exceeds 64 MiB.".into());
            }
            assets.insert(format!("{hash}.{kind}"), data);
        }
        for item in &mut kit.items {
            item.source.clear();
        }
        let pkg = Package {
            format: 1,
            name: kit.name,
            tags: kit.tags,
            items: kit.items,
            assets,
        };
        let bytes = serde_json::to_vec(&pkg).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_PACKAGE {
            return Err("Brand package exceeds 64 MiB.".into());
        }
        let dir = path.parent().ok_or("Choose a file.")?;
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        temp.write_all(&bytes)
            .and_then(|()| temp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        temp.persist_noclobber(path).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn import(&self, path: &Path) -> Result<Kit> {
        if !files::regular_or_absent(path)? {
            return Err("Choose a brand package.".into());
        }
        let mut bytes = vec![];
        fs::File::open(path)
            .and_then(|f| f.take(MAX_PACKAGE + 1).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_PACKAGE {
            return Err("Brand package exceeds 64 MiB.".into());
        }
        let pkg: Package = serde_json::from_slice(&bytes).map_err(|_| "Invalid brand package.")?;
        if pkg.format != 1 || pkg.items.is_empty() {
            return Err("Unsupported or empty brand package.".into());
        }
        let mut kit = Kit {
            id: uid(),
            name: pkg.name,
            tags: pkg.tags,
            items: pkg.items,
            ..Default::default()
        };
        kit.validate()?;
        if kit.items.iter().any(|i| !i.source.is_empty()) {
            return Err("Unexpected source metadata.".into());
        }
        let assets = kit.assets();
        if assets.len() != pkg.assets.len() {
            return Err("Unexpected asset list.".into());
        }
        // Validate and stage all assets under a private temporary store so
        // any failure removes the entire partial import, even after disk errors.
        files::directory(&self.root, true)?;
        let staging = tempfile::tempdir_in(&self.root).map_err(|e| e.to_string())?;
        let staged = Store::new(staging.path());
        for (kind, hash) in assets {
            let data = pkg
                .assets
                .get(&format!("{hash}.{kind}"))
                .ok_or("Missing kit asset.")?;
            let data = STANDARD.decode(data).map_err(|_| "Invalid kit asset.")?;
            if format!("{:x}", Sha256::digest(&data)) != hash {
                return Err("Damaged kit asset.".into());
            }
            staged.put_asset(&kit.id, kind, &data)?;
        }
        staged.save(&mut kit)?;
        let _lock = files::lock(&self.root)?;
        let destination = self.root.join(&kit.id);
        if destination.try_exists().map_err(|e| e.to_string())? {
            return Err("A kit with this ID already exists.".into());
        }
        fs::rename(staged.dir(&kit.id, false)?, destination).map_err(|e| e.to_string())?;
        Ok(kit)
    }
}
