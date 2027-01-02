//! Brings files into a project, on worker threads: one copies and reads them and draws up their
//! waveforms, the other makes light copies, which can take a while.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::thread::JoinHandle;

use emotion_library::{Imported, Library};
use emotion_project::{Asset, Files, Media, MediaFolders};
use emotion_render::{Probe, Progress, ProjectFont};
use rune::Waker;

/// What the app shows, plays or writes in. Any other file is kept as a document.
/// The tests of `emotion_render` read each of the less common ones.
pub const VIDEOS: [&str; 15] = [
    "mp4", "mov", "m4v", "webm", "mkv", "avi", "mpg", "mpeg", "mts", "m2ts", "ts", "wmv", "flv",
    "3gp", "mxf",
];
pub const IMAGES: [&str; 12] = [
    "png", "jpg", "jpeg", "webp", "gif", "heic", "heif", "avif", "bmp", "tif", "tiff", "svg",
];
pub const SOUNDS: [&str; 15] = [
    "mp3", "wav", "m4a", "aac", "flac", "ogg", "oga", "opus", "aif", "aiff", "caf", "wma", "m4b",
    "mp2", "ac3",
];
const FONTS: [&str; 6] = ["ttf", "otf", "ttc", "otc", "woff", "woff2"];

fn is_one_of(path: &Path, kinds: &[&str]) -> bool {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    kinds.iter().any(|e| extension.eq_ignore_ascii_case(e))
}

/// Whether a file that is dropped is taken. What the app cannot show itself is for the agent to
/// read, but for hidden files: `.env` and the like hold keys.
pub fn can_import(path: &Path) -> bool {
    comes_along(path) || !is_hidden(path)
}

fn is_hidden(path: &Path) -> bool {
    name(path).starts_with('.')
}

/// What is taken from a folder. Cameras and editors leave small files beside the videos, so
/// documents only come in when they are chosen themselves.
fn comes_along(path: &Path) -> bool {
    path.is_dir() || can_play(path) || is_one_of(path, &FONTS)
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
        stopped: Arc<AtomicBool>,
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

/// The batches of a project that are not reported yet.
#[derive(Default)]
struct Batches {
    count: usize,
    stopped: Arc<AtomicBool>,
}

pub struct Importer {
    /// `None` once the app is closing: one for what is quick, one for light copies.
    jobs: Option<[mpsc::Sender<(u64, Job)>; 2]>,
    done: mpsc::Receiver<Done>,
    workers: Vec<JoinHandle<()>>,
    shared: Arc<Shared>,
    /// Batches of files not reported yet, by their project.
    waiting: HashMap<String, Batches>,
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
            waiting: HashMap::new(),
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
        let stopped = self.expect(project);
        let project = project.to_owned();
        self.send(
            0,
            Job::Import {
                stopped,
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
        self.expect(project);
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

    /// Notes a batch of a project. Returns what stops it.
    fn expect(&mut self, project: &str) -> Arc<AtomicBool> {
        let batches = self.waiting.entry(project.to_owned()).or_default();
        batches.count += 1;
        batches.stopped.clone()
    }

    /// Files that never arrive.
    #[cfg(test)]
    pub fn hold(&mut self, project: &str) {
        self.expect(project);
    }

    /// Takes note of a batch that was reported.
    pub fn arrived(&mut self, project: &str) {
        if let Some(batches) = self.waiting.get_mut(project) {
            batches.count -= 1;
            if batches.count == 0 {
                self.waiting.remove(project);
            }
        }
    }

    /// Whether files are on their way into a project.
    pub fn is_importing(&self, project: &str) -> bool {
        self.waiting.contains_key(project)
    }

    /// Whether files are on their way into any project.
    pub fn is_busy(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Drops what is left to prepare. Files go on coming into their projects.
    pub fn leave(&self) {
        self.shared.round.fetch_add(1, Ordering::Relaxed);
        if let Some(copying) = &*self.shared.copying() {
            copying.progress.cancel();
        }
    }

    /// Stops what goes on in a project and waits until none of its files is being written.
    pub fn stop(&self, project: &str) {
        self.leave();
        if let Some(batches) = self.waiting.get(project) {
            batches.stopped.store(true, Ordering::Relaxed);
        }
        self.wait(1);
        // The window must not wait for the files of other projects.
        if self.waiting.keys().all(|other| other == project) {
            self.wait(0);
        }
    }

    pub fn flush(&self) {
        for thread in [0, 1] {
            self.wait(thread);
        }
    }

    fn wait(&self, thread: usize) {
        let (reply, answer) = mpsc::channel();
        self.send(thread, Job::Flush(reply));
        let _ = answer.recv();
    }

    /// Stops for good, as the app closes.
    pub fn finish(&mut self) {
        self.leave();
        for batches in self.waiting.values() {
            batches.stopped.store(true, Ordering::Relaxed);
        }
        self.flush();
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
            stopped,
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
                if stopped.load(Ordering::Relaxed) {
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
                                .filter(|p| !is_hidden(p) && !p.is_symlink() && comes_along(p))
                                .collect();
                            children.sort();
                            todo.extend(children.into_iter().rev().map(|p| (p, directory.clone())));
                        }
                        Err(err) => failed.push((label, err.to_string())),
                    }
                    continue;
                }
                let reference = expected.get(&path);
                let imported = match is_font(&path, reference) {
                    // One file can have a whole family in it.
                    true => fonts(library, &project, &path, reference),
                    false => import(library, &project, fps, &path, reference).map(|a| vec![a]),
                };
                match imported {
                    Ok(imported) => {
                        for asset in imported {
                            if !folder.is_empty() {
                                let members = &mut folders.members;
                                members.entry(asset.id.clone()).or_insert(folder.clone());
                            }
                            assets.push(asset);
                        }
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
            let restore = |source: &Path| {
                let same = library.restore(&project, &file, source);
                same.map_err(|e| e.to_string())
            };
            let same = match asset.font() {
                Some(hash) => match ProjectFont::all(&path) {
                    Ok(fonts) => match fonts.iter().find(|font| font.hash() == hash) {
                        Some(font) => unpacked(font).and_then(|copy| restore(&copy.0)),
                        None => Ok(false),
                    },
                    Err(_) => Ok(false),
                },
                None => readable(&path, restore),
            };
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

/// Hands over the file itself, or a copy in a format the app reads. The same file always gives the
/// same copy, so that one which is lost can be put back.
fn readable<T>(path: &Path, run: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let copy = if is_one_of(path, &["heic", "heif"]) {
        let copy = Scratch::new("jpg");
        by_system(path, &copy.0, "jpeg")?;
        copy
    } else if is_one_of(path, &["avif"]) {
        // PNG, as these can be see-through.
        let copy = Scratch::new("png");
        by_system(path, &copy.0, "png")?;
        copy
    } else if is_one_of(path, &["svg"]) {
        let copy = Scratch::new("png");
        draw_svg(path, &copy.0)?;
        copy
    } else if emotion_render::needs_rewrap(extension) {
        let copy = Scratch::new("mkv");
        emotion_render::rewrap(path, &copy.0).map_err(|e| reason(&e))?;
        copy
    } else {
        return run(path);
    };
    run(&copy.0)
}

/// A file that is only there while something is brought in.
struct Scratch(PathBuf);

impl Scratch {
    fn new(extension: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let file = format!(
            "emotion-import-{}-{}.{extension}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        Self(std::env::temp_dir().join(file))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn read(
    library: &Library,
    project: &str,
    fps: u32,
    path: &Path,
    source: &Path,
    expected: Option<&Asset>,
) -> Result<Asset, String> {
    if is_font(path, expected) {
        let fonts = fonts(library, project, path, expected)?;
        return fonts.into_iter().next().ok_or_else(|| NO_FONT.into());
    }
    // Before copying, so that nothing is left of what cannot be used.
    let media = match expected {
        Some(a) if a.media.is_playable() => probe(source, fps)?,
        _ => media(source, fps)?,
    };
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
    let media = readable(path, |source| probe(source, fps))?;
    Ok(Asset {
        id: emotion_ai_core::digest(path.as_os_str().as_encoded_bytes()),
        name: name(path),
        // It has none in a project yet. Documents want a name all the same.
        file: "not-imported".into(),
        media,
    })
}

/// Whether its name says that a clip can show or play it.
pub fn can_play(path: &Path) -> bool {
    [&VIDEOS[..], &IMAGES, &SOUNDS]
        .iter()
        .any(|kinds| is_one_of(path, kinds))
}

fn media(source: &Path, fps: u32) -> Result<Media, String> {
    if can_play(source) {
        return probe(source, fps);
    }
    let facts = source.metadata().map_err(|e| e.to_string())?;
    if !facts.is_file() || is_hidden(source) {
        return Err("hidden files and devices stay out".into());
    }
    Ok(Media::Document)
}

fn probe(source: &Path, fps: u32) -> Result<Media, String> {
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

const NO_FONT: &str = "it isn't a TTF, OTF, TTC, WOFF or WOFF2 font of up to 64 MB";

fn is_font(path: &Path, expected: Option<&Asset>) -> bool {
    // Older projects have collections and web fonts as documents.
    expected.map_or(is_one_of(path, &FONTS), |a| a.media == Media::Font)
}

/// The fonts in a file, or the one of them that is expected.
fn fonts(
    library: &Library,
    project: &str,
    path: &Path,
    expected: Option<&Asset>,
) -> Result<Vec<Asset>, String> {
    let mut fonts = ProjectFont::all(path).map_err(|_| NO_FONT.to_owned())?;
    if let Some(expected) = expected {
        fonts.retain(|font| Some(font.hash()) == expected.font());
        if fonts.is_empty() {
            return Err("source changed, refresh the library".into());
        }
    }
    let alone = fonts.len() == 1 && is_one_of(path, &["ttf", "otf"]);
    let named = |font: &ProjectFont| match expected {
        Some(asset) => asset.name.clone(),
        None if alone => name(path),
        None => font.name(),
    };
    let kept = fonts.iter().map(|font| {
        let name = named(font);
        keep_font(library, project, font, name)
    });
    kept.collect()
}

/// Puts a font into a project, under the name by which text finds it, like those of a brand kit.
pub(crate) fn keep_font(
    library: &Library,
    project: &str,
    font: &ProjectFont,
    name: String,
) -> Result<Asset, String> {
    let file = Imported {
        id: font.hash()[..16].into(),
        file: Files::font_name(font.hash()).map_err(|e| e.to_string())?,
    };
    let copy = unpacked(font)?;
    if !library
        .restore(project, &file, &copy.0)
        .map_err(|e| e.to_string())?
    {
        return Err("this font could not be copied".into());
    }
    Ok(Asset {
        id: file.id,
        name,
        file: file.file,
        media: Media::Font,
    })
}

/// A font as a file of its own, out of a collection or a compressed file.
fn unpacked(font: &ProjectFont) -> Result<Scratch, String> {
    let copy = Scratch::new("font");
    std::fs::write(&copy.0, font.bytes()).map_err(|e| e.to_string())?;
    Ok(copy)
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

/// SVG becomes a picture, large enough to fill a frame.
fn draw_svg(path: &Path, to: &Path) -> Result<(), String> {
    const SIDE: u32 = 2160;
    let broken = |_| "this SVG can't be drawn".to_owned();
    let svg = std::fs::read(path).map_err(|e| e.to_string())?;
    let words = String::from_utf8_lossy(&svg);
    if ["<text", "<foreignObject"]
        .iter()
        .any(|t| words.contains(t))
    {
        // It would be left out without a word.
        return Err("its text must be converted to outlines first".into());
    }
    let (width, height, pixels) = rune::image::svg_rgba(&svg, SIDE).map_err(broken)?;
    let picture = image::RgbaImage::from_raw(width, height, pixels);
    let picture = picture.ok_or("this SVG can't be drawn")?;
    picture.save(to).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "macos"))]
fn by_system(_: &Path, _: &Path, _: &str) -> Result<(), String> {
    Err("Convert HEIC, HEIF or AVIF to JPEG or PNG before importing on this device.".into())
}

/// Pictures which only the system can read, such as those of an iPhone. `sips` is part of macOS.
#[cfg(target_os = "macos")]
fn by_system(path: &Path, to: &Path, format: &str) -> Result<(), String> {
    let mut run = Command::new("/usr/bin/sips");
    run.args(["-s", "format", format]);
    if format == "jpeg" {
        run.args(["-s", "formatOptions", "95"]);
    }
    let run = run.arg(path).arg("--out").arg(to).output();
    match run.map_err(|e| e.to_string())?.status.success() && to.is_file() {
        true => Ok(()),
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

    /// An empty project, and a folder for the files to bring in.
    fn empty() -> (tempfile::TempDir, Library, String) {
        let folder = tempfile::tempdir().unwrap();
        let library = Library::open(folder.path().join("library")).unwrap();
        let id = library.create(&Project::new("x")).unwrap();
        (folder, library, id)
    }

    #[test]
    fn a_font_is_kept_where_text_looks_for_it() {
        let (folder, library, id) = empty();
        let inter = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../render/assets/Inter-Medium.ttf"
        );
        let font = folder.path().join("My Font.TTF");
        std::fs::copy(inter, &font).unwrap();
        let asset = import(&library, &id, 30, &font, None).unwrap();
        assert_eq!(asset.name, "My Font.TTF");
        let files = library.files(&id);
        let kept = files.font(asset.font().unwrap()).unwrap();
        assert_eq!(kept, files.asset(&asset));
        assert_eq!(std::fs::read(kept).unwrap(), std::fs::read(inter).unwrap());
        let mut project = Project::new("x");
        project.assets.push(asset.clone());
        assert_eq!(project.check(), Ok(()));

        // From the library into another project.
        let other = library.create(&Project::new("y")).unwrap();
        let copy = import(&library, &other, 30, &files.asset(&asset), Some(&asset)).unwrap();
        assert_eq!(copy, asset);

        std::fs::write(&font, "no font").unwrap();
        assert!(import(&library, &id, 30, &font, None).is_err());
        assert_eq!(std::fs::read_dir(&files.assets).unwrap().count(), 1);
    }

    #[test]
    fn a_web_font_is_unpacked_and_found_again() {
        let (_folder, library, id) = empty();
        let web = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../render/src/media_tests/inter-bold.woff2");
        let mut importer = Importer::spawn(&library);
        let done = imported(&mut importer, &id, vec![web.clone()]);
        let [Done::Imported { assets, failed, .. }] = &done[..] else {
            panic!("one report");
        };
        assert!(failed.is_empty(), "{failed:?}");
        let asset = assets[0].clone();
        assert_eq!((&*asset.name, asset.media), ("Inter Bold", Media::Font));
        let kept = library.files(&id).asset(&asset);
        assert!(ProjectFont::read(&kept, asset.font().unwrap()).is_ok());

        std::fs::remove_file(&kept).unwrap();
        importer.restore(&id, &asset, web);
        importer.flush();
        let done: Vec<_> = importer.done().collect();
        assert!(matches!(&done[..], [Done::Restored { same: Ok(true), .. }]));
        assert!(kept.is_file());
    }

    #[test]
    fn documents_come_in_by_themselves_but_not_with_a_folder() {
        let (folder, library, id) = empty();
        let shots = folder.path().join("Shots");
        std::fs::create_dir(&shots).unwrap();
        std::fs::write(shots.join("C0001.xml"), "<camera/>").unwrap();
        let script = folder.path().join("script.md");
        std::fs::write(&script, "# Intro").unwrap();
        let mut importer = Importer::spawn(&library);
        let done = imported(&mut importer, &id, vec![shots, script]);
        let [Done::Imported { assets, failed, .. }] = &done[..] else {
            panic!("one report");
        };
        assert!(failed.is_empty(), "{failed:?}");
        let [asset] = &assets[..] else {
            panic!("only the script")
        };
        assert_eq!((&*asset.name, asset.media), ("script.md", Media::Document));
        assert!(library.files(&id).asset(asset).is_file());
    }

    #[test]
    fn any_other_file_is_kept_as_it_is_but_not_a_hidden_one() {
        let (folder, library, id) = empty();
        let names = [
            "Kit.ZIP",
            "logo.psd",
            "logo.ai",
            "Font.pfb",
            "font.eot",
            "LICENSE",
            "Offer 1.5 final",
        ];
        let mut project = Project::new("x");
        for (i, name) in names.into_iter().enumerate() {
            let path = folder.path().join(name);
            let bytes = [0, 0xff, i as u8];
            std::fs::write(&path, bytes).unwrap();
            assert!(can_import(&path), "{name}");
            let asset = import(&library, &id, 30, &path, None).unwrap();
            assert_eq!((&*asset.name, asset.media), (name, Media::Document));
            let kept = library.files(&id).asset(&asset);
            assert_eq!(std::fs::read(kept).unwrap(), bytes);
            project.assets.push(asset);
        }
        assert_eq!(project.check(), Ok(()));
        // The agent sees the kind in the file's name, and only a kind.
        assert!(project.assets[0].file.ends_with(".zip"));
        assert_eq!(project.assets[6].file, project.assets[6].id);

        // From the library into another project.
        let other = library.create(&Project::new("y")).unwrap();
        let kept = library.files(&id).asset(&project.assets[5]);
        let copy = import(&library, &other, 30, &kept, Some(&project.assets[5]));
        assert_eq!(copy.as_ref(), Ok(&project.assets[5]));

        let keys = folder.path().join(".env");
        std::fs::write(&keys, "KEY=1").unwrap();
        assert!(!can_import(&keys));
        assert!(import(&library, &id, 30, &keys, None).is_err());
        assert!(import(&library, &id, 30, &folder.path().join("gone"), None).is_err());
        let count = std::fs::read_dir(library.files(&id).assets)
            .unwrap()
            .count();
        assert_eq!(count, names.len());
    }

    #[test]
    fn a_drawing_becomes_a_picture_unless_its_words_would_be_lost() {
        let (folder, library, id) = empty();
        let svg = folder.path().join("logo.svg");
        let draw = |inside: &str| {
            let svg_text = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20">{inside}</svg>"##
            );
            std::fs::write(&svg, svg_text).unwrap();
        };
        draw(r##"<rect width="20" height="20" fill="#ff0000"/>"##);
        let asset = import(&library, &id, 30, &svg, None).unwrap();
        assert_eq!(asset.name, "logo.svg");
        assert_eq!(asset.media.size(), Some([2160, 1080]));
        let picture = image::open(library.files(&id).asset(&asset)).unwrap();
        let picture = picture.into_rgba8();
        assert_eq!(picture.get_pixel(500, 500).0, [255, 0, 0, 255]);
        assert_eq!(picture.get_pixel(2000, 500).0[3], 0, "the rest is clear");
        draw(r#"<text x="1" y="9">Hi</text>"#);
        let error = import(&library, &id, 30, &svg, None).unwrap_err();
        assert!(error.contains("outlines"), "{error}");
    }

    #[test]
    fn a_camera_file_is_wrapped_again_and_found_again() {
        let (folder, library, id, video) = library("camera", 1);
        let camera = folder.join("00001.MTS");
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&video)
            .args(["-c:v", "mpeg2video", "-f", "mpegts"])
            .arg(&camera)
            .status()
            .expect("install ffmpeg for the format tests");
        assert!(made.success());
        let asset = import(&library, &id, 30, &camera, None).unwrap();
        assert_eq!(asset.name, "00001.MTS");
        assert!(asset.file.ends_with(".mkv"), "{}", asset.file);
        assert!(matches!(asset.media.frames(), Some(29..=31)));

        std::fs::remove_file(library.files(&id).asset(&asset)).unwrap();
        let importer = Importer::spawn(&library);
        importer.send(
            0,
            Job::Restore {
                project: id.clone(),
                asset: asset.clone(),
                path: camera,
            },
        );
        importer.flush();
        let done: Vec<_> = importer.done().collect();
        assert!(matches!(&done[..], [Done::Restored { same: Ok(true), .. }]));
        assert!(library.files(&id).asset(&asset).is_file());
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
