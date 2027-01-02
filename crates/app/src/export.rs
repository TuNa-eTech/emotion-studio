//! The export dialog has its own draft. An export in flight owns its snapshot.
mod actions;
mod cover;
mod destination;
mod queue;
pub use actions::Quitting;
use destination::Policy;

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use emotion_project::{Files, Project};
use emotion_render::{Export, Progress, Quality};
use rune::{NativeSurface, TextEdit, Waker};
use serde::{Deserialize, Serialize};

pub const SIZES: [(&str, u32); 6] = [
    ("480p", 480),
    ("720p", 720),
    ("1080p", 1080),
    ("2K", 1152),
    ("1440p", 1440),
    ("4K", 2160),
];
pub const QUALITIES: [(&str, Quality); 3] = [
    ("Draft", Quality::Small),
    ("Balanced", Quality::Good),
    ("High", Quality::Best),
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "Saved")]
pub struct Choice {
    pub resolution: u32,
    pub quality: Level,
}

#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub enum Level {
    Draft,
    #[default]
    Balanced,
    High,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SavedLevel {
    Name(Level),
    Index(usize),
}
#[derive(Deserialize)]
struct Saved {
    size: Option<usize>,
    resolution: Option<u32>,
    quality: Option<SavedLevel>,
}
impl From<Saved> for Choice {
    fn from(saved: Saved) -> Self {
        let resolution = saved
            .resolution
            .or_else(|| saved.size.map(|i| [720, 1080, 2160][i.min(2)]))
            .filter(|h| SIZES.iter().any(|&(_, v)| v == *h))
            .unwrap_or(1080);
        let quality = match saved.quality {
            Some(SavedLevel::Name(level)) => level,
            Some(SavedLevel::Index(i)) => Level::ALL[i.min(2)],
            None => Level::Balanced,
        };
        Self {
            resolution,
            quality,
        }
    }
}
impl Level {
    pub const ALL: [Self; 3] = [Self::Draft, Self::Balanced, Self::High];
}
impl Default for Choice {
    fn default() -> Self {
        Self {
            resolution: 1080,
            quality: Level::Balanced,
        }
    }
}
impl Choice {
    pub fn how(self) -> Export {
        Export {
            scale: self.resolution as f64 / 1080.,
            quality: QUALITIES[self.quality as usize].1,
        }
    }
}

#[derive(Default)]
pub struct Draft {
    pub name: TextEdit,
    pub folder: Option<PathBuf>,
    pub range: Option<Range<u32>>,
}
impl Draft {
    pub fn has_extension(&self) -> bool {
        stem(&self.name.text) != self.name.text.trim()
    }
    pub fn path(&self) -> Result<PathBuf, &'static str> {
        let name = stem(&self.name.text);
        if name.len() > 245 {
            return Err("Shorten the file name.");
        }
        if name.is_empty()
            || name.starts_with('.')
            || name.contains(['/', '\\', ':'])
            || name.chars().any(char::is_control)
        {
            return Err("Enter a valid file name without slashes or a leading dot.");
        }
        let dir = self
            .folder
            .as_ref()
            .ok_or("Choose a folder to save your video.")?;
        Ok(dir.join(format!("{name}.mp4")))
    }
}
fn stem(name: &str) -> &str {
    let mut name = name.trim();
    while let Some(head) = name.get(..name.len().saturating_sub(4))
        && name[head.len()..].eq_ignore_ascii_case(".mp4")
    {
        name = head.trim_end();
    }
    name
}
#[derive(Clone)]
struct Request {
    doc: Arc<Project>,
    files: Arc<Files>,
    frames: Range<u32>,
    how: Export,
    file: PathBuf,
    /// The scenes may never have been compiled, as the project was not opened yet.
    compile: bool,
}
impl Request {
    fn audio(&self) -> bool {
        audio_in(&self.doc, &self.frames)
    }
}
pub fn audio_in(doc: &Project, frames: &Range<u32>) -> bool {
    doc.heard()
        .any(|(c, _, _)| c.start < frames.end && c.end() > frames.start)
}

pub enum End {
    Done { file: PathBuf, bytes: u64 },
    Conflict(destination::Existing),
    Cancelled,
    Failed(String),
}

struct Job {
    frames: u32,
    started: Instant,
    progress: Arc<Progress>,
    result: mpsc::Receiver<End>,
    worker: JoinHandle<()>,
    shown: usize,
}
pub struct Status {
    pub done: u32,
    pub frames: u32,
    pub left: Option<Duration>,
    pub cancelling: bool,
}
impl Status {
    pub fn share(&self) -> f32 {
        self.done as f32 / self.frames.max(1) as f32
    }
}

pub struct Exporter {
    pub open: bool,
    pub quitting: bool,
    pub choice: Choice,
    pub draft: Draft,
    pub recent: Vec<PathBuf>,
    pub fixed: Option<PathBuf>,
    pub manual_folder: bool,
    pub end: Option<End>,
    pub elapsed: Duration,
    pub project: String,
    pub picture: NativeSurface,
    pub note: Option<String>,
    pub return_to: Option<String>,
    initial_folder: Option<mpsc::Receiver<Option<PathBuf>>>,
    request: Option<Request>,
    job: Option<Job>,
    waker: Option<Waker>,
    /// The cover is saved apart from the video, and may be while a video is exported.
    pub cover: cover::CoverSaver,
    /// Projects made together that are exported one after another.
    pub queue: queue::Queue,
}
impl Exporter {
    pub fn new(choice: Choice) -> Self {
        Self {
            open: false,
            quitting: false,
            choice,
            draft: Draft::default(),
            recent: vec![],
            fixed: None,
            manual_folder: false,
            end: None,
            elapsed: Duration::ZERO,
            project: String::new(),
            picture: NativeSurface::new(),
            note: None,
            return_to: None,
            initial_folder: None,
            request: None,
            job: None,
            waker: None,
            cover: Default::default(),
            queue: Default::default(),
        }
    }
    // A previous export may have been on a disconnected volume. Do not block
    // the editor or overwrite a folder the user has since chosen explicitly.
    pub fn suggest_folder(&mut self) {
        if self.manual_folder || self.job.is_some() {
            return;
        }
        self.draft.folder = None;
        let fixed = self.fixed.clone();
        let recent = self.recent.clone();
        let wake = self.waker.clone();
        let (tx, rx) = mpsc::channel();
        self.initial_folder = Some(rx);
        let check = move || {
            let folders = match fixed {
                Some(dir) => vec![dir],
                None => recent.into_iter().chain(movies()).collect(),
            };
            let folder = folders.into_iter().find(|dir| {
                #[cfg(unix)]
                {
                    dir.is_dir() && rustix::fs::access(dir, rustix::fs::Access::WRITE_OK).is_ok()
                }
                #[cfg(windows)]
                {
                    dir.is_dir() && tempfile::tempfile_in(dir).is_ok()
                }
            });
            let _ = tx.send(folder);
            if let Some(w) = wake {
                w()
            }
        };
        if rune::is_headless() {
            check();
            self.poll_folder();
        } else {
            std::thread::spawn(check);
        }
    }
    fn poll_folder(&mut self) -> bool {
        let Some(rx) = &self.initial_folder else {
            return false;
        };
        let folder = match rx.try_recv() {
            Ok(dir) => dir,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => None,
        };
        self.initial_folder = None;
        if self.manual_folder || self.draft.folder.is_some() {
            return false;
        }
        self.draft.folder = folder;
        true
    }

    pub fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker)
    }
    pub fn doc<'a>(&'a self, current: &'a Project) -> &'a Project {
        self.request.as_ref().map_or(current, |r| r.doc.as_ref())
    }
    pub fn output(&self) -> Option<&Path> {
        self.request.as_ref().map(|r| r.file.as_path())
    }
    pub fn range(&self, doc: &Project) -> Range<u32> {
        self.request
            .as_ref()
            .map(|r| r.frames.clone())
            .or_else(|| self.draft.range.clone())
            .unwrap_or(0..doc.duration)
    }
    pub fn start(&mut self, doc: Arc<Project>, files: Arc<Files>, file: PathBuf) {
        if self.job.is_some() {
            return;
        }
        self.request = Some(Request {
            frames: self.draft.range.clone().unwrap_or(0..doc.duration),
            doc,
            files,
            file,
            how: self.choice.how(),
            compile: false,
        });
        self.launch(Policy::Ask)
    }
    fn launch(&mut self, policy: Policy) {
        if self.job.is_some() {
            return;
        }
        let Some(request) = self.request.clone() else {
            return;
        };
        self.end = None;
        self.note = None;
        let frames = request.frames.len() as u32;
        let progress = Arc::new(Progress::default());
        let (report, result) = mpsc::channel();
        let wake = self.waker.clone();
        let counter = progress.clone();
        let worker = std::thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                let done = destination::run(&request, policy, &counter).unwrap_or_else(End::Failed);
                let _ = report.send(done);
                if let Some(w) = wake {
                    w()
                }
            });
        match worker {
            Ok(worker) => {
                self.job = Some(Job {
                    frames,
                    started: Instant::now(),
                    progress,
                    result,
                    worker,
                    shown: 0,
                })
            }
            Err(e) => self.end = Some(End::Failed(e.to_string())),
        }
    }
    pub fn cancel(&self) {
        if let Some(j) = &self.job {
            j.progress.cancel();
        }
    }
    pub fn finish(&mut self) {
        self.cover.finish();
        self.cancel();
        if let Some(j) = self.job.take() {
            let _ = j.worker.join();
        }
    }
    pub fn status(&self) -> Option<Status> {
        let job = self.job.as_ref()?;
        let done = (job.progress.frames() as u32).min(job.frames);
        Some(Status {
            done,
            frames: job.frames,
            left: time_left(job.started.elapsed(), done, job.frames),
            cancelling: job.progress.cancelled(),
        })
    }
    pub fn poll(&mut self) -> bool {
        let Some(job) = &mut self.job else {
            return false;
        };
        let end = match job.result.try_recv() {
            Ok(end) => end,
            Err(mpsc::TryRecvError::Empty) => {
                let done = job.progress.frames();
                return std::mem::replace(&mut job.shown, done) != done;
            }
            Err(_) => End::Failed("The render worker stopped unexpectedly.".into()),
        };
        self.elapsed = job.started.elapsed();
        self.job = None;
        if let End::Done { file, .. } = &end
            && let Some(dir) = file.parent()
        {
            self.recent.retain(|p| p != dir);
            self.recent.insert(0, dir.into());
            self.recent.truncate(5);
        }
        self.end = Some(end);
        true
    }
}
/// From the speed so far, once there is enough to tell.
fn time_left(passed: Duration, done: u32, frames: u32) -> Option<Duration> {
    (done >= 10 && done < frames && passed >= Duration::from_secs(1))
        .then(|| passed.mul_f64(f64::from(frames - done) / f64::from(done)))
}

/// A name for the video that every file system takes.
pub fn file_name(title: &str) -> String {
    let safe = title.trim().replace(['/', ':', '\\', '\0'], "-");
    let safe = safe.trim_start_matches('.');
    match safe {
        "" => "Video.mp4".into(),
        name => format!("{name}.mp4"),
    }
}

/// `5,4 MB`.
pub fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6)
}

/// Where videos go unless the user says otherwise.
pub fn movies() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    #[cfg(target_os = "macos")]
    {
        Some(home.join("Movies"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let videos = home.join("Videos");
        Some(if videos.is_dir() { videos } else { home })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_become_file_names() {
        assert_eq!(file_name("Tết 2027"), "Tết 2027.mp4");
        assert_eq!(file_name(" a/b:c "), "a-b-c.mp4");
        assert_eq!(file_name("..hidden"), "hidden.mp4");
        assert_eq!(file_name("  "), "Video.mp4");
    }

    #[test]
    fn the_time_left_follows_the_speed() {
        let second = Duration::from_secs(1);
        assert_eq!(time_left(second * 2, 100, 300), Some(second * 4));
        assert_eq!(time_left(second * 2, 5, 300), None);
        assert_eq!(time_left(second / 2, 100, 300), None);
    }

    #[test]
    fn fixed_destination_never_falls_back_or_overrides_a_manual_choice() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path().join("Thư mục");
        std::fs::create_dir(&dir).unwrap();
        let mut ex = Exporter::new(Choice::default());
        ex.recent.push(folder.path().into());
        ex.fixed = Some(dir.clone());
        let check = |ex: &mut Exporter| {
            ex.suggest_folder();
            for _ in 0..200 {
                ex.poll_folder();
                if ex.initial_folder.is_none() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("folder check stalled")
        };
        check(&mut ex);
        assert_eq!(ex.draft.folder, Some(dir.clone()));
        std::fs::remove_dir(&dir).unwrap();
        check(&mut ex);
        assert_eq!(ex.draft.folder, None);
        ex.fixed = None;
        check(&mut ex);
        assert_eq!(ex.draft.folder.as_deref(), Some(folder.path()));
        ex.manual_folder = true;
        ex.fixed = Some(dir);
        check(&mut ex);
        assert_eq!(ex.draft.folder.as_deref(), Some(folder.path()));
    }

    #[test]
    fn saved_choices_stay_in_range() {
        let saved: Choice = serde_json::from_str(r#"{"size":9}"#).unwrap();
        assert_eq!(saved.how().scale, 2.0);
    }

    #[test]
    fn legacy_4k_and_new_preset_ids_round_trip() {
        use emotion_project::Size::*;
        let old: Choice = serde_json::from_str(r#"{"size":2,"quality":1}"#).unwrap();
        assert_eq!((old.resolution, old.quality), (2160, Level::Balanced));
        for ((_, resolution), long) in SIZES.into_iter().zip([854, 1280, 1920, 2048, 2560, 3840]) {
            let short = resolution as usize;
            for (size, expected) in [
                (Landscape, [long, short]),
                (Portrait, [short, long]),
                (Square, [short, short]),
                (Feed, [short, short * 5 / 4]),
            ] {
                let doc = Project {
                    size,
                    ..Project::demo()
                };
                let mut previous = 0;
                for quality in Level::ALL {
                    let choice = Choice {
                        resolution,
                        quality,
                    };
                    let json = serde_json::to_string(&choice).unwrap();
                    assert_eq!(serde_json::from_str::<Choice>(&json).unwrap(), choice);
                    let how = choice.how();
                    assert_eq!(how.dimensions(&doc), expected);
                    assert!(how.bitrate(&doc) > previous);
                    previous = how.bitrate(&doc);
                    assert_eq!(
                        how.target_bytes(&doc, doc.fps, true),
                        (previous as u64 + 256_000) / 8
                    );
                }
            }
        }
    }

    #[test]
    fn output_stays_in_the_chosen_folder_with_one_extension() {
        let mut draft = Draft {
            folder: Some("videos".into()),
            ..Default::default()
        };
        for bad in ["", " ", ".mp4", "../a", "..", "x:y", "a/b", "a\\b", "a\nb"] {
            draft.name = TextEdit::new(bad);
            assert!(draft.path().is_err());
        }
        draft.name = TextEdit::new("  Tết.mp4.MP4 ");
        assert_eq!(draft.path().unwrap(), Path::new("videos/Tết.mp4"));
    }

    #[test]
    fn closing_the_app_leaves_nothing_of_an_export() {
        let dir = std::env::temp_dir().join(format!("emotion-close-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let project = Project {
            duration: 20_000,
            ..Project::demo()
        };
        let mut exporter = Exporter::new(Choice::default());
        exporter.start(Arc::new(project), Arc::default(), dir.join("a.mp4"));
        exporter.start(Arc::new(Project::demo()), Arc::default(), dir.join("b.mp4"));
        assert_eq!(exporter.output(), Some(dir.join("a.mp4").as_path()));
        let until = Instant::now() + Duration::from_secs(25);
        while exporter.status().unwrap().done < 5 {
            assert!(Instant::now() < until && !exporter.job.as_ref().unwrap().worker.is_finished());
            std::thread::sleep(Duration::from_millis(5));
        }
        exporter.finish();
        assert!(exporter.status().is_none());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
