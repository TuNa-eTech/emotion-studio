//! Read-only, rebuildable directory of media in this workspace.
use crate::{Library, Result};
use emotion_project::{Asset, Project};
use std::collections::HashMap;
use std::time::SystemTime;

#[derive(Debug, Clone)]
pub struct LibraryItem {
    pub asset: Asset,
    pub fps: u32,
    pub modified: SystemTime,
    pub sources: Vec<(String, String)>,
    pub uses: usize,
}

#[derive(Debug, Default)]
pub struct LibraryIndex {
    pub items: HashMap<String, LibraryItem>,
    pub skipped: usize,
}
impl Library {
    /// The editor's current document may be ahead of the autosave.
    pub fn media_index(&self, open: &str, current: &Project) -> Result<LibraryIndex> {
        let mut index = LibraryIndex::default();
        let mut add = |id: &str, project: &Project| {
            let files = self.files(id);
            let mut counts = HashMap::new();
            for key in project.used_assets() {
                *counts.entry(key).or_insert(0usize) += 1;
            }
            for asset in &project.assets {
                let Ok(meta) = files.asset(asset).symlink_metadata() else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                let item = index
                    .items
                    .entry(asset.id.clone())
                    .or_insert_with(|| LibraryItem {
                        asset: asset.clone(),
                        fps: project.fps,
                        modified,
                        sources: Vec::new(),
                        uses: 0,
                    });
                item.modified = item.modified.max(modified);
                item.sources.push((id.into(), project.title.clone()));
                item.uses += counts.get(asset.id.as_str()).copied().unwrap_or_default();
            }
        };
        add(open, current);
        for entry in self.list()? {
            if entry.id == open {
                continue;
            }
            if self.folder(&entry.id).is_symlink() {
                continue;
            }
            match self.load(&entry.id) {
                Ok(project) => add(&entry.id, &project),
                Err(_) => index.skipped += 1,
            }
        }
        Ok(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emotion_project::{Cover, Layer, Media};

    #[test]
    fn skips_broken_projects_and_prefers_unsaved_local_edits() {
        let root = tempfile::tempdir().unwrap();
        let lib = Library::open(root.path()).unwrap();
        let broken = lib.create(&Project::new("Broken")).unwrap();
        std::fs::write(lib.folder(&broken).join(crate::DOCUMENT), "{").unwrap();
        let mut doc = Project::new("Local");
        let id = lib.create(&doc).unwrap();
        let a = Asset {
            id: "x".into(),
            name: "Local file.png".into(),
            file: "x.png".into(),
            media: Media::Image {
                width: 10,
                height: 10,
            },
        };
        let path = lib.files(&id).asset(&a);
        doc.assets.push(a);
        assert!(lib.media_index(&id, &doc).unwrap().items.is_empty());
        std::fs::write(&path, "test").unwrap();
        let index = lib.media_index(&id, &doc).unwrap();
        assert_eq!(index.skipped, 1);
        assert_eq!(index.items["x"].uses, 0);
        assert_eq!(
            index.items["x"].sources,
            [(id.clone(), "Local".to_string())]
        );

        let content = doc.assets[0].content(doc.size.pixels()).unwrap();
        doc.cover = Some(Cover {
            layers: vec![Layer {
                id: "logo".into(),
                content,
            }],
            ..Cover::default()
        });
        assert_eq!(lib.media_index(&id, &doc).unwrap().items["x"].uses, 1);
    }

    #[test]
    fn merges_by_content_and_destination_is_independent() {
        let root = tempfile::tempdir().unwrap();
        let lib = Library::open(root.path()).unwrap();
        let path = root.path().join("media.png");
        std::fs::write(&path, b"test").unwrap();
        let mut source = Project::new("A");
        let a = lib.create(&source).unwrap();
        let original = lib.import(&a, &path).unwrap();
        source.assets.push(Asset {
            id: original.id.clone(),
            file: original.file,
            name: "media.png".into(),
            media: Media::Image {
                width: 10,
                height: 10,
            },
        });
        lib.save(&a, &source).unwrap();
        let mut dest = Project::new("B");
        let b = lib.create(&dest).unwrap();
        let item = lib
            .media_index(&b, &dest)
            .unwrap()
            .items
            .remove(&original.id)
            .unwrap();
        let copy = lib.import(&b, &lib.files(&a).asset(&item.asset)).unwrap();
        dest.assets.push(Asset {
            file: copy.file,
            ..item.asset
        });
        let all = lib.media_index(&b, &dest).unwrap();
        assert_eq!(all.items.len(), 1);
        assert_eq!(all.items[&original.id].sources.len(), 2);
        std::fs::remove_dir_all(lib.folder(&a)).unwrap();
        assert!(lib.files(&b).asset(&dest.assets[0]).is_file());
        assert_eq!(
            lib.media_index(&b, &dest).unwrap().items[&original.id]
                .sources
                .len(),
            1
        );
    }
}
