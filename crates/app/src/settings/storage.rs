//! Count in the background. Rebuild the candidate set before clearing a reviewed selection.
use crate::{export::megabytes, studio::Studio};
use emotion_library::Library;
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

#[derive(PartialEq, Eq, Debug, Clone)]
struct Preview {
    path: PathBuf,
    source: PathBuf,
    device: u64,
    inode: u64,
    bytes: u64,
    changed: (i64, i64),
}
impl Preview {
    fn inspect(path: &Path, source: &Path) -> Option<Self> {
        let cache = path.parent()?;
        let root = cache.parent()?;
        let name = path.file_name()?.to_str()?.strip_suffix(".light.mp4")?;
        if name.len() != 16
            || !name.bytes().all(|c| c.is_ascii_hexdigit())
            || source.file_stem()?.to_str()? != name
            || cache.file_name()? != ".cache"
            || cache.is_symlink()
            || root.is_symlink()
            || source.is_symlink()
            || !source.is_file()
            || source.parent() != Some(root.join("assets").as_path())
            || root.join("assets").is_symlink()
        {
            return None;
        }
        let m = fs::symlink_metadata(path).ok()?;
        if !m.is_file() || m.nlink() != 1 {
            return None;
        }
        Some(Self {
            path: path.to_owned(),
            source: source.to_owned(),
            device: m.dev(),
            inode: m.ino(),
            bytes: m.len(),
            changed: (m.ctime(), m.ctime_nsec()),
        })
    }
    fn remove(&self) -> std::io::Result<bool> {
        if Self::inspect(&self.path, &self.source).as_ref() != Some(self) {
            return Ok(false);
        }
        fs::remove_file(&self.path)?;
        Ok(true)
    }
}
#[derive(Default)]
struct Usage {
    projects: u64,
    cache: u64,
    models: u64,
    skipped: usize,
    eligible: Vec<Preview>,
}
fn total(path: &Path, stop: &AtomicBool, skipped: &mut usize) -> u64 {
    let mut bytes = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(p) = stack.pop() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Ok(m) = fs::symlink_metadata(&p) else {
            *skipped += 1;
            continue;
        };
        if m.is_dir() {
            match fs::read_dir(&p) {
                Ok(dir) => {
                    for f in dir {
                        match f {
                            Ok(f) => stack.push(f.path()),
                            Err(_) => *skipped += 1,
                        }
                    }
                }
                Err(_) => *skipped += 1,
            }
        } else if m.is_file() {
            bytes += m.len()
        }
    }
    bytes
}
struct Scan {
    lib: Library,
    open: String,
    models: Option<PathBuf>,
    excluded: Vec<PathBuf>,
}
impl Scan {
    fn run(&self, stop: &AtomicBool) -> Result<Usage, String> {
        let mut u = Usage::default();
        if let Some(models) = &self.models
            && models.exists()
        {
            u.models = total(models, stop, &mut u.skipped)
        }
        let excluded: Vec<_> = self
            .excluded
            .iter()
            .map(|p| fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
            .collect();
        let root = self.lib.root();
        if root.is_symlink() {
            return Err("Choose a project library that is not a symbolic link.".into());
        }
        for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let entry = entry.map_err(|e| e.to_string())?;
            let dir = entry.path();
            let id = entry.file_name();
            let Some(id) = id.to_str() else { continue };
            let doc = dir.join("project.json");
            if !entry.file_type().is_ok_and(|ty| ty.is_dir()) || doc.is_symlink() || !doc.is_file()
            {
                continue;
            }
            let files = self.lib.files(id);
            let all = total(&dir, stop, &mut u.skipped);
            let cache = if files.cache.exists() {
                total(&files.cache, stop, &mut u.skipped)
            } else {
                0
            };
            u.projects += all.saturating_sub(cache);
            u.cache += cache;
            if id == self.open
                || cache == 0
                || files.cache.is_symlink()
                || !id.starts_with("project-")
            {
                continue;
            }
            let Ok(project) = self.lib.load(id) else {
                u.skipped += 1;
                continue;
            };
            let Ok(cache_dir) = fs::canonicalize(&files.cache) else {
                continue;
            };
            if excluded.contains(&cache_dir) {
                continue;
            }
            for asset in project.assets {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if !matches!(asset.media, emotion_project::Media::Video { .. })
                    || asset.id.contains('/')
                {
                    continue;
                }
                let path = files.light(&asset);
                if path.parent() != Some(&files.cache)
                    || path
                        .file_name()
                        .is_none_or(|name| excluded.contains(&cache_dir.join(name)))
                {
                    continue;
                }
                if let Some(item) = Preview::inspect(&path, &files.asset(&asset)) {
                    u.eligible.push(item)
                }
            }
        }
        Ok(u)
    }
}
type Report = Result<(Usage, Option<String>), String>;
#[derive(Default)]
pub struct Disk {
    usage: Option<Usage>,
    rx: Option<mpsc::Receiver<Report>>,
    stop: Arc<AtomicBool>,
    pub cleaning: bool,
    pub message: Option<String>,
    pub error: Option<String>,
}
impl Disk {
    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed)
    }
    pub fn can_clear(&self) -> bool {
        self.usage.as_ref().is_some_and(|u| !u.eligible.is_empty())
    }
    pub fn summary(&self) -> String {
        if self.cleaning {
            return "Clearing previews…".into();
        }
        if self.busy() {
            return "Measuring…".into();
        }
        let Some(u) = &self.usage else {
            return "Refresh to measure local files.".into();
        };
        let mut text = format!(
            "Projects {}   ·   Managed models and runtimes {}   ·   Cache {}",
            megabytes(u.projects),
            megabytes(u.models),
            megabytes(u.cache)
        );
        if u.skipped > 0 {
            text.push_str(&format!(" · {} unreadable entries", u.skipped))
        }
        text
    }
    pub fn review(&self) -> String {
        let Some(u) = &self.usage else {
            return String::new();
        };
        format!(
            "{} preview files ({}) from closed projects. Originals and exports are kept.",
            u.eligible.len(),
            megabytes(u.eligible.iter().map(|v| v.bytes).sum())
        )
    }
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        let report = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err("Storage worker stopped.".into()),
        };
        self.rx = None;
        self.cleaning = false;
        match report {
            Ok((u, report)) => {
                self.usage = Some(u);
                self.message = report
            }
            Err(e) => {
                self.usage = None;
                self.message = Some(e)
            }
        }
        true
    }
}
impl Studio {
    pub fn scan_storage(&mut self, clear: bool) {
        if self.settings.disk.busy() {
            return;
        }
        if clear
            && (self.chat.is_working()
                || self.media.importer.is_copying()
                || self.media.importer.waiting > 0
                || self
                    .downloads
                    .states
                    .iter()
                    .any(|state| matches!(state, crate::models::State::Busy(_)))
                || self.chat.local.job.is_some()
                || self.exporter.status().is_some()
                || self.engine.is_playing())
        {
            self.settings.disk.message =
                Some("Wait for playback, imports, exports and active jobs to finish.".into());
            return;
        }
        let a = &self.chat.choice.access;
        let scan = Scan {
            lib: self.projects.library().clone(),
            open: self.projects.open.clone(),
            models: self.downloads.directory(),
            excluded: [
                &a.scratch,
                &a.mask,
                &a.llm,
                &a.whisper,
                &self.exporter.fixed,
                &self.exporter.draft.folder,
            ]
            .into_iter()
            .filter_map(Clone::clone)
            .collect(),
        };
        let wake = self.chat.waker();
        let disk = &mut self.settings.disk;
        let approved = if clear {
            disk.usage.take().map(|u| u.eligible).unwrap_or_default()
        } else {
            vec![]
        };
        disk.message = None;
        disk.cleaning = clear;
        let stop = Arc::new(AtomicBool::new(false));
        disk.stop = stop.clone();
        let (tx, rx) = mpsc::channel();
        disk.rx = Some(rx);
        let work = move || {
            let report = scan.run(&stop).and_then(|mut u| {
                if stop.load(Ordering::Relaxed) {
                    return Err("Scan cancelled.".into());
                }
                if !clear {
                    return Ok((u, None));
                }
                let mut freed = 0;
                let mut skipped = approved.len();
                let mut errors=0;
                for file in approved {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if u.eligible.contains(&file) {
                        match file.remove() {
                            Ok(true)=>{freed+=file.bytes;skipped-=1;}
                            Ok(false)=>(),
                            Err(_)=>{errors+=1;skipped-=1;}
                        }
                    }
                }
                u.cache = u.cache.saturating_sub(freed);
                u.eligible.clear();
                Ok((
                    u,
                    Some(format!(
                        "Removed {} bytes. Skipped {skipped} files. Errors {errors}. Refresh to check again.",
                        freed
                    )),
                ))
            });
            let _ = tx.send(report);
            if let Some(w) = wake {
                w()
            }
        };
        if rune::is_headless() {
            work();
            disk.poll();
        } else {
            std::thread::spawn(work);
        }
    }
    pub fn change_destination(&mut self, path: Option<PathBuf>) {
        self.settings.folder_error = None;
        self.remember("export-fixed-folder", &path);
        self.exporter.fixed = path;
        if !self.exporter.manual_folder && self.exporter.status().is_none() {
            self.exporter.suggest_folder()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emotion_project::{Asset, Media, Project};
    use std::os::unix::fs::symlink;

    #[test]
    fn only_reviewed_regenerable_previews_from_closed_projects_can_be_removed() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let mut project = Project::new("Kiểm tra");
        let id = lib.create(&project).unwrap();
        let original = dir.path().join("gốc.mp4");
        fs::write(&original, b"source").unwrap();
        let file = lib.import(&id, &original).unwrap();
        let asset = Asset {
            id: file.id,
            file: file.file,
            name: "gốc.mp4".into(),
            media: Media::Video {
                width: 128,
                height: 128,
                turn: 0,
                frames: 30,
                sound: false,
            },
        };
        let files = lib.files(&id);
        let light = files.light(&asset);
        let source = files.asset(&asset);
        project.assets.push(asset);
        lib.save(&id, &project).unwrap();
        fs::write(&light, b"preview").unwrap();
        let other = files.cache.join("unrelated.light.mp4");
        fs::write(&other, b"user").unwrap();
        let mut scan = Scan {
            lib,
            open: id.clone(),
            models: None,
            excluded: vec![],
        };
        let stop = AtomicBool::default();
        assert!(scan.run(&stop).unwrap().eligible.is_empty());
        scan.open.clear();
        scan.excluded.push(files.cache.clone());
        assert!(scan.run(&stop).unwrap().eligible.is_empty());
        scan.excluded.clear();
        assert!(
            scan.run(&AtomicBool::new(true))
                .unwrap()
                .eligible
                .is_empty()
        );
        let usage = scan.run(&stop).unwrap();
        assert_eq!(usage.cache, 11);
        assert_eq!(usage.eligible.len(), 1);
        let reviewed = &usage.eligible[0];
        fs::write(&light, b"replaced").unwrap();
        assert!(!reviewed.remove().unwrap());
        fs::remove_file(&light).unwrap();
        symlink(&source, &light).unwrap();
        assert!(scan.run(&stop).unwrap().eligible.is_empty());
        fs::remove_file(&light).unwrap();
        fs::hard_link(&source, &light).unwrap();
        assert!(scan.run(&stop).unwrap().eligible.is_empty());
        fs::remove_file(&light).unwrap();
        fs::write(&light, b"preview").unwrap();
        assert!(scan.run(&stop).unwrap().eligible[0].remove().unwrap());
        assert!(!light.exists());
        assert_eq!(fs::read(source).unwrap(), b"source");
        assert_eq!(fs::read(other).unwrap(), b"user");
        assert!(scan.lib.load(&id).is_ok());
    }
}
