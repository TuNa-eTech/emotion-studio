//! Brings files into a project, on worker threads: one copies and reads them and draws up their
//! waveforms, the other makes light copies, which can take a while.

use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::thread::JoinHandle;

use emotion_library::{Imported, Library};
use emotion_project::{Asset, Files, Media, MediaFolders};
use emotion_render::{Probe, Progress};
use rune::Waker;

/// What the file dialog offers and what can be dropped.
pub const VIDEOS: [&str; 5] = ["mp4", "mov", "m4v", "webm", "mkv"];
pub const IMAGES: [&str; 7] = ["png", "jpg", "jpeg", "webp", "gif", "heic", "heif"];
pub const SOUNDS: [&str; 6] = ["mp3", "wav", "m4a", "aac", "flac", "ogg"];

pub fn can_import(path: &Path) -> bool {
    if path.is_dir() {
        return true;
    }
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let mut known = VIDEOS.iter().chain(&IMAGES).chain(&SOUNDS);
    known.any(|e| extension.eq_ignore_ascii_case(e))
}

/// What to do with files once they are in the project.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Then {
    #[default]
    Nothing,
    Generated(Vec<crate::ai::Placement>),
    GeneratedMedia(Vec<crate::ai::Placement>),
    /// Put them on the timeline one after another: on a track, or where there is room.
    Add {
        track: Option<String>,
        at: u32,
    },
    /// Show the first in the place of what a clip shows.
    Replace {
        clip: String,
    },
    /// Put the pictures on the cover.
    Cover,
    /// Name them in the message being typed.
    Mention,
}

enum Job {
    Import {
        project: String,
        fps: u32,
        paths: Vec<PathBuf>,
        base: String,
        expected: std::collections::HashMap<PathBuf, Asset>,
        then: Then,
    },
    /// Looks whether a file is the one an asset lost, and puts it back.
    Restore {
        project: String,
        asset: Asset,
        path: PathBuf,
    },
    Peaks {
        asset: Asset,
        files: Files,
    },
    Light {
        asset: Asset,
        files: Files,
        fps: u32,
    },
    /// Answers once everything before it is done.
    Flush(mpsc::Sender<()>),
}

pub enum Done {
    Imported {
        project: String,
        assets: Vec<Asset>,
        folders: MediaFolders,
        /// What could not be read, with the reason.
        failed: Vec<(String, String)>,
        then: Then,
    },
    Restored {
        project: String,
        asset: Asset,
        /// Whether it was the same file.
        same: Result<bool, String>,
    },
    Peaks {
        asset: String,
        peaks: Arc<Vec<u8>>,
    },
    Light {
        asset: String,
        made: bool,
    },
}

/// The light copy being made.
struct Copying {
    asset: String,
    frames: u32,
    progress: Arc<Progress>,
}

#[derive(Default)]
struct Shared {
    waker: OnceLock<Waker>,
    copying: Mutex<Option<Copying>>,
    /// Counts cancellations. Preparations from before the last one are skipped.
    round: AtomicU64,
}

impl Shared {
    fn copying(&self) -> MutexGuard<'_, Option<Copying>> {
        self.copying.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Importer {
    /// `None` once the app is closing: one for what is quick, one for light copies.
    jobs: Option<[mpsc::Sender<(u64, Job)>; 2]>,
    done: mpsc::Receiver<Done>,
    workers: Vec<JoinHandle<()>>,
    shared: Arc<Shared>,
    /// Batches of files not reported yet.
    pub waiting: usize,
}

impl Importer {
    pub fn spawn(library: &Library) -> Self {
        let (report, done) = mpsc::channel();
        let shared = Arc::new(Shared::default());
        let mut workers = Vec::new();
        let jobs = ["import", "light"].map(|name| {
            let (jobs, todo) = mpsc::channel::<(u64, Job)>();
            let (library, shared, report) = (library.clone(), shared.clone(), report.clone());
            let run = move || {
                for (round, job) in todo {
                    run(&library, &shared, round, job, &report);
                    if let Some(waker) = shared.waker.get() {
                        waker();
                    }
                }
            };
            let builder = std::thread::Builder::new().name(name.into());
            workers.push(builder.spawn(run).expect("spawn an import thread"));
            jobs
        });
        Self {
            jobs: Some(jobs),
            done,
            workers,
            shared,
            waiting: 0,
        }
    }

    pub fn set_waker(&self, waker: Waker) {
        let _ = self.shared.waker.set(waker);
    }

    pub fn import(
        &mut self,
        project: &str,
        fps: u32,
        paths: Vec<PathBuf>,
        then: Then,
        base: String,
        expected: std::collections::HashMap<PathBuf, Asset>,
    ) {
        self.waiting += 1;
        let project = project.to_owned();
        self.send(
            0,
            Job::Import {
                project,
                fps,
                paths,
                base,
                expected,
                then,
            },
        );
    }

    pub fn restore(&mut self, project: &str, asset: &Asset, path: PathBuf) {
        self.waiting += 1;
        let (project, asset) = (project.to_owned(), asset.clone());
        self.send(
            0,
            Job::Restore {
                project,
                asset,
                path,
            },
        );
    }

    /// Reads the waveform of an asset and makes its light copy, unless they are there.
    pub fn prepare(&self, asset: &Asset, files: &Files, fps: u32) {
        let copies = || (asset.clone(), files.clone());
        // Waveforms are quick, so they do not wait behind the light copies.
        if asset.media.has_sound() {
            let (asset, files) = copies();
            self.send(0, Job::Peaks { asset, files });
        }
        if matches!(asset.media, Media::Video { .. }) {
            let (asset, files) = copies();
            self.send(1, Job::Light { asset, files, fps });
        }
    }

    /// How far the light copy of an asset is, while it is being made.
    pub fn share(&self, asset: &str) -> Option<f32> {
        let copying = self.shared.copying();
        let now = copying.as_ref().filter(|c| c.asset == asset)?;
        Some(now.progress.frames() as f32 / now.frames.max(1) as f32)
    }

    /// Whether a light copy is being made.
    pub fn is_copying(&self) -> bool {
        self.shared.copying().is_some()
    }

    /// Drops what is left to prepare and waits until no file is being written.
    pub fn stop(&self) {
        self.shared.round.fetch_add(1, Ordering::Relaxed);
        if let Some(copying) = &*self.shared.copying() {
            copying.progress.cancel();
        }
        self.flush();
    }

    pub fn flush(&self) {
        for thread in [0, 1] {
            let (reply, answer) = mpsc::channel();
            self.send(thread, Job::Flush(reply));
            let _ = answer.recv();
        }
    }

    /// Stops for good, as the app closes.
    pub fn finish(&mut self) {
        self.stop();
        self.jobs = None;
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }

    pub fn done(&self) -> impl Iterator<Item = Done> + '_ {
        self.done.try_iter()
    }

    fn send(&self, thread: usize, job: Job) {
        if let Some(jobs) = &self.jobs {
            let round = self.shared.round.load(Ordering::Relaxed);
            let _ = jobs[thread].send((round, job));
        }
    }
}

/// Verify cached AI files on the import worker, never on the UI thread.
fn verified_output(path: &Path, expected: &str) -> bool {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    if !path.is_file() {
        return false;
    }
    let Ok(file) = crate::file_access::open_file(path) else {
        return false;
    };
    let mut hash = Sha256::new();
    std::io::copy(&mut file.take(64_000_001), &mut hash).is_ok_and(|n| n <= 64_000_000)
        && format!("{:x}", hash.finalize()) == expected
}

fn run(library: &Library, shared: &Shared, round: u64, job: Job, report: &mpsc::Sender<Done>) {
    let tell = |what| drop(report.send(what));
    let dropped = || shared.round.load(Ordering::Relaxed) != round;
    match job {
        Job::Import {
            project,
            fps,
            paths,
            base,
            expected,
            then,
        } => {
            let (mut assets, mut failed, mut folders) =
                (Vec::new(), Vec::new(), MediaFolders::default());
            let mut checksums = match &then {
                Then::Generated(items) | Then::GeneratedMedia(items) => Some(
                    items
                        .iter()
                        .filter(|i| !i.checksum.is_empty())
                        .map(|i| &i.checksum),
                ),
                _ => None,
            };
            let mut todo: Vec<_> = paths.into_iter().rev().map(|p| (p, base.clone())).collect();
            while let Some((path, folder)) = todo.pop() {
                if dropped() {
                    break;
                }
                if let Some(expected) = &mut checksums {
                    let valid = expected
                        .next()
                        .is_some_and(|hash| verified_output(&path, hash));
                    if !valid {
                        failed.push((name(&path), "generated output changed before import".into()));
                        continue;
                    }
                }
                if path.is_symlink() {
                    failed.push((name(&path), "symbolic link skipped".into()));
                    continue;
                }
                if path.is_dir() {
                    let label = name(&path);
                    if label.trim().is_empty()
                        || label.contains('\\')
                        || label.chars().any(char::is_control)
                    {
                        failed.push((label, "invalid folder name".into()));
                        continue;
                    }
                    let directory = MediaFolders::path(&folder, &label);
                    match std::fs::read_dir(&path) {
                        Ok(entries) => {
                            folders.paths.insert(directory.clone());
                            let mut children: Vec<_> = entries
                                .flatten()
                                .map(|e| e.path())
                                .filter(|p| {
                                    !name(p).starts_with('.') && !p.is_symlink() && can_import(p)
                                })
                                .collect();
                            children.sort();
                            todo.extend(children.into_iter().rev().map(|p| (p, directory.clone())));
                        }
                        Err(err) => failed.push((label, err.to_string())),
                    }
                    continue;
                }
                let reference = expected.get(&path);
                match import(library, &project, fps, &path, reference) {
                    Ok(asset) => {
                        if !folder.is_empty() {
                            folders.members.entry(asset.id.clone()).or_insert(folder);
                        }
                        assets.push(asset);
                    }
                    Err(why) => failed.push((name(&path), why)),
                }
            }
            tell(Done::Imported {
                project,
                assets,
                folders,
                failed,
                then,
            });
        }
        Job::Restore {
            project,
            asset,
            path,
        } => {
            let file = Imported {
                id: asset.id.clone(),
                file: asset.file.clone(),
            };
            let same = readable(&path, |source| {
                let same = library.restore(&project, &file, source);
                same.map_err(|e| e.to_string())
            });
            tell(Done::Restored {
                project,
                asset,
                same,
            });
        }
        Job::Peaks { asset, files } => {
            if !dropped() && files.asset(&asset).is_file() {
                let peaks = Arc::new(peaks(&asset, &files));
                let asset = asset.id;
                tell(Done::Peaks { asset, peaks });
            }
        }
        Job::Light { asset, files, fps } => {
            let needed = files.asset(&asset).is_file() && !files.light(&asset).is_file();
            if dropped() || !needed {
                return;
            }
            let progress = Arc::new(Progress::default());
            *shared.copying() = Some(Copying {
                asset: asset.id.clone(),
                frames: asset.media.frames().unwrap_or(1),
                progress: progress.clone(),
            });
            // `stop` may have come before it could see this copy.
            if dropped() {
                progress.cancel();
            }
            let made = emotion_render::make_light(&asset, &files, fps, &progress);
            *shared.copying() = None;
            if let Err(error) = &made
                && !dropped()
            {
                tracing::warn!(%error, asset = asset.name, "no light copy");
            }
            tell(Done::Light {
                asset: asset.id,
                made: made.is_ok(),
            });
        }
        Job::Flush(reply) => drop(reply.send(())),
    }
}

/// The waveform from the cache, or from the file.
fn peaks(asset: &Asset, files: &Files) -> Vec<u8> {
    let cached = files.peaks(asset);
    if let Ok(peaks) = std::fs::read(&cached) {
        return peaks;
    }
    let peaks = match emotion_render::peaks(&files.asset(asset)) {
        Ok(peaks) => peaks,
        Err(error) => {
            tracing::warn!(%error, asset = asset.name, "no waveform");
            return Vec::new();
        }
    };
    if let Err(error) = files
        .ensure_cache()
        .and_then(|()| std::fs::write(&cached, &peaks))
    {
        tracing::warn!(%error, "waveform not kept");
    }
    peaks
}

pub(crate) fn import(
    library: &Library,
    project: &str,
    fps: u32,
    path: &Path,
    expected: Option<&Asset>,
) -> Result<Asset, String> {
    readable(path, |source| {
        read(library, project, fps, path, source, expected)
    })
}

/// Hands over the file itself, or a copy in a format the app reads.
fn readable<T>(path: &Path, run: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    let converted = match is_heic(path) {
        true => Some(to_jpeg(path)?),
        false => None,
    };
    let source = converted.as_deref().unwrap_or(path);
    let result = run(source);
    if let Some(file) = converted {
        let _ = std::fs::remove_file(file);
    }
    result
}

fn read(
    library: &Library,
    project: &str,
    fps: u32,
    path: &Path,
    source: &Path,
    expected: Option<&Asset>,
) -> Result<Asset, String> {
    // Before copying, so that nothing is left of what cannot be used.
    let media = media(source, fps)?;
    // A library item may have changed since indexing. Verify the content before writing
    // it, preserving the project filename even if another copy used a different extension.
    let file = if let Some(a) = expected {
        let file = Imported {
            id: a.id.clone(),
            file: a.file.clone(),
        };
        if !library
            .restore(project, &file, source)
            .map_err(|e| e.to_string())?
        {
            return Err("source changed, refresh the library".into());
        }
        file
    } else {
        library.import(project, source).map_err(|e| e.to_string())?
    };
    Ok(Asset {
        id: file.id,
        name: expected.map_or_else(|| name(path), |a| a.name.clone()),
        file: file.file,
        media,
    })
}

/// What a file is, read where it lies. The id stands for its path, as nothing was copied.
pub(crate) fn inspect(path: &Path, fps: u32) -> Result<Asset, String> {
    if path.is_symlink() || !path.is_file() {
        return Err("choose a video, picture or sound file".into());
    }
    let media = readable(path, |source| media(source, fps))?;
    Ok(Asset {
        id: emotion_ai_core::digest(path.as_os_str().as_encoded_bytes()),
        name: name(path),
        // It has none in a project yet. Documents want a name all the same.
        file: "not-imported".into(),
        media,
    })
}

fn media(source: &Path, fps: u32) -> Result<Media, String> {
    let found = emotion_render::probe(source).map_err(|e| reason(&e))?;
    let frames = |seconds: f64| ((seconds * f64::from(fps)).round() as u32).max(1);
    Ok(match found {
        Probe::Image {
            size: [width, height],
        } => Media::Image { width, height },
        Probe::Video {
            size: [width, height],
            turn,
            seconds,
            sound,
        } => Media::Video {
            width,
            height,
            turn,
            frames: frames(seconds),
            sound,
        },
        Probe::Audio { seconds } => Media::Audio {
            frames: frames(seconds),
        },
    })
}

/// fframes puts a heading and the name of its error type before the words.
fn reason(error: &emotion_render::Error) -> String {
    let words = error.to_string();
    let last = words.trim().lines().last().unwrap_or_default();
    last.trim().to_owned()
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn is_heic(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    ["heic", "heif"]
        .iter()
        .any(|e| extension.eq_ignore_ascii_case(e))
}

#[cfg(not(target_os = "macos"))]
fn to_jpeg(_: &Path) -> Result<PathBuf, String> {
    Err("Convert HEIC or HEIF to JPEG or PNG before importing on this device.".into())
}

/// iPhone pictures, which only the system can read. `sips` is part of macOS.
#[cfg(target_os = "macos")]
fn to_jpeg(path: &Path) -> Result<PathBuf, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let file = format!(
        "emotion-heic-{}-{}.jpg",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let to = std::env::temp_dir().join(file);
    let run = Command::new("/usr/bin/sips")
        .args(["-s", "format", "jpeg", "-s", "formatOptions", "95"])
        .arg(path)
        .arg("--out")
        .arg(&to)
        .output()
        .map_err(|e| e.to_string())?;
    match run.status.success() && to.is_file() {
        true => Ok(to),
        false => Err("macOS can't read this image".into()),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use emotion_project::Project;
    use emotion_render::{Export, Quality};

    use super::*;

    /// A project in a folder of its own, and a video of `seconds` beside it.
    fn library(name: &str, seconds: u32) -> (PathBuf, Library, String, PathBuf) {
        let _encoder = crate::test_encoder();
        let folder = std::env::temp_dir().join(format!("emotion-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let library = Library::open(folder.join("library")).unwrap();
        let id = library.create(&Project::new("x")).unwrap();
        let video = folder.join("video.mp4");
        let project = Project {
            duration: seconds * 30,
            ..Project::demo()
        };
        let how = Export {
            scale: 0.25,
            quality: Quality::Small,
        };
        let progress = Arc::new(Progress::default());
        emotion_render::export(&Arc::new(project), &Arc::default(), how, &video, &progress)
            .unwrap();
        (folder, library, id, video)
    }

    fn imported(importer: &mut Importer, project: &str, files: Vec<PathBuf>) -> Vec<Done> {
        importer.import(
            project,
            30,
            files,
            Then::Nothing,
            String::new(),
            Default::default(),
        );
        importer.flush();
        importer.done().collect()
    }

    #[test]
    fn library_reuse_checks_the_file_before_copying_and_uses_destination_fps() {
        let (folder, library, id, video) = library("reuse", 1);
        let original = import(&library, &id, 30, &video, None).unwrap();
        let dest = library.create(&Project::new("other")).unwrap();
        let path = library.files(&id).asset(&original);
        let mut wrong = original.clone();
        wrong.id = "stale".into();
        assert!(import(&library, &dest, 25, &path, Some(&wrong)).is_err());
        assert!(!library.files(&dest).asset(&original).exists());
        let copy = import(&library, &dest, 25, &path, Some(&original)).unwrap();
        assert_eq!(copy.name, "video.mp4");
        assert_eq!(copy.media.frames(), Some(25));
        assert!(library.files(&dest).asset(&copy).is_file());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn directory_import_preserves_nested_and_empty_folders_and_skips_links() {
        let (folder, library, id, video) = library("nested", 1);
        let tree = folder.join("Rushes");
        let shot = tree.join("Day 1");
        std::fs::create_dir_all(shot.join("Empty")).unwrap();
        std::fs::rename(video, shot.join("Take 1.mp4")).unwrap();
        std::fs::write(shot.join("notes.txt"), "ignored").unwrap();
        std::fs::write(shot.join(".hidden.mov"), "ignored").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&tree, shot.join("Loop")).unwrap();
        let mut importer = Importer::spawn(&library);
        let done = imported(&mut importer, &id, vec![tree]);
        let [
            Done::Imported {
                assets,
                failed,
                folders,
                ..
            },
        ] = &done[..]
        else {
            panic!("one report");
        };
        assert!(failed.is_empty());
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].name, "Take 1.mp4");
        assert_eq!(folders.paths.len(), 3);
        assert!(folders.contains("Rushes/Day 1/Empty"));
        assert_eq!(folders.location(&assets[0].id), "Rushes/Day 1");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_video_is_copied_read_and_prepared() {
        let (folder, library, id, video) = library("import", 1);
        let notes = folder.join("notes.mp4");
        std::fs::write(&notes, "no video").unwrap();
        let mut importer = Importer::spawn(&library);
        let done = imported(&mut importer, &id, vec![video, notes]);
        let [Done::Imported { assets, failed, .. }] = &done[..] else {
            panic!("one report for one batch");
        };
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].0, "notes.mp4");
        let asset = &assets[0];
        assert_eq!(asset.name, "video.mp4");
        assert_eq!(asset.media.frames(), Some(30));
        let files = library.files(&id);
        // Nothing is kept of what could not be read.
        assert_eq!(std::fs::read_dir(&files.assets).unwrap().count(), 1);

        // A migrated project can be missing its entire cache.
        std::fs::remove_dir(&files.cache).unwrap();
        importer.prepare(asset, &files, 30);
        importer.flush();
        assert!(files.light(asset).is_file());
        assert!(!importer.is_copying());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn closing_the_app_does_not_wait_for_a_light_copy() {
        let (folder, library, id, video) = library("light", 60);
        let mut importer = Importer::spawn(&library);
        let done = imported(&mut importer, &id, vec![video]);
        let [Done::Imported { assets, .. }] = &done[..] else {
            panic!("one report");
        };
        let files = library.files(&id);
        importer.prepare(&assets[0], &files, 30);
        while !importer.share(&assets[0].id).is_some_and(|s| s > 0.0) {
            std::thread::sleep(Duration::from_millis(1));
        }
        let start = Instant::now();
        importer.finish();
        assert!(start.elapsed() < Duration::from_secs(2));
        let left = std::fs::read_dir(&files.cache).map_or(0, Iterator::count);
        assert_eq!(left, 0);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
