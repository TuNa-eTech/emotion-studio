//! Writes the video on a worker thread while the window goes on.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use emotion_project::{Files, Project};
use emotion_render::{Error, Export, Progress, Quality};
use rune::Waker;
use serde::{Deserialize, Serialize};

/// The short side of the video, and its size against the composition.
pub const SIZES: [(&str, f64); 3] = [("720p", 2.0 / 3.0), ("1080p", 1.0), ("4K", 2.0)];
pub const QUALITIES: [(&str, Quality); 3] = [
    ("Low", Quality::Small),
    ("Medium", Quality::Good),
    ("High", Quality::Best),
];

/// Indexes into [`SIZES`] and [`QUALITIES`], saved between runs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub size: usize,
    pub quality: usize,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            size: 1,
            quality: 1,
        }
    }
}

impl Choice {
    /// Saved settings may be from another version.
    pub fn checked(self) -> Self {
        Self {
            size: self.size.min(SIZES.len() - 1),
            quality: self.quality.min(QUALITIES.len() - 1),
        }
    }

    pub fn how(self) -> Export {
        Export {
            scale: SIZES[self.size].1,
            quality: QUALITIES[self.quality].1,
        }
    }
}

/// How the last export ended.
pub enum End {
    Done { file: PathBuf, bytes: u64 },
    Cancelled,
    Failed(String),
}

struct Job {
    file: PathBuf,
    frames: u32,
    started: Instant,
    progress: Arc<Progress>,
    result: mpsc::Receiver<Result<(), Error>>,
    worker: JoinHandle<()>,
    shown: usize,
}

/// What the panel says about the export going on.
pub struct Status {
    pub done: u32,
    pub frames: u32,
    pub left: Option<Duration>,
}

impl Status {
    pub fn share(&self) -> f32 {
        self.done as f32 / self.frames.max(1) as f32
    }
}

/// What opening the export panel changes about the others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Before {
    pub media_open: bool,
    pub prefers_chat: bool,
}

pub struct Exporter {
    /// The panels as they were before its own opened. `None` while it is closed.
    pub open: Option<Before>,
    pub choice: Choice,
    pub end: Option<End>,
    /// The project the video is of.
    pub project: String,
    job: Option<Job>,
    waker: Option<Waker>,
}

impl Exporter {
    pub fn new(choice: Choice) -> Self {
        Self {
            open: None,
            choice: choice.checked(),
            end: None,
            project: String::new(),
            job: None,
            waker: None,
        }
    }

    pub fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    /// Starts writing `project` as it is now; later edits do not change the video.
    pub fn start(&mut self, project: Arc<Project>, files: Arc<Files>, file: PathBuf) {
        if self.job.is_some() {
            return;
        }
        self.end = None;
        let progress = Arc::new(Progress::default());
        let (report, result) = mpsc::channel();
        let frames = project.duration;
        let worker = std::thread::Builder::new()
            .name("export".into())
            .spawn({
                let (file, progress) = (file.clone(), progress.clone());
                let (how, waker) = (self.choice.how(), self.waker.clone());
                move || {
                    let done = emotion_render::export(&project, &files, how, &file, &progress);
                    let _ = report.send(done);
                    if let Some(waker) = waker {
                        waker();
                    }
                }
            })
            .expect("spawn the export thread");
        self.job = Some(Job {
            file,
            frames,
            started: Instant::now(),
            progress,
            result,
            worker,
            shown: 0,
        });
    }

    /// The end comes a moment later.
    pub fn cancel(&self) {
        if let Some(job) = &self.job {
            job.progress.cancel();
        }
    }

    /// Cancels and waits until nothing is left of the export.
    pub fn finish(&mut self) {
        self.cancel();
        if let Some(job) = self.job.take() {
            let _ = job.worker.join();
        }
    }

    pub fn status(&self) -> Option<Status> {
        let job = self.job.as_ref()?;
        let done = (job.progress.frames() as u32).min(job.frames);
        Some(Status {
            done,
            frames: job.frames,
            left: time_left(job.started.elapsed(), done, job.frames),
        })
    }

    /// Follows the export. Returns whether there is something new to show.
    pub fn poll(&mut self) -> bool {
        let Some(job) = &mut self.job else {
            return false;
        };
        let result = match job.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                let before = std::mem::replace(&mut job.shown, job.progress.frames());
                return job.shown != before;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(Error::Custom("the export stopped unexpectedly".into()))
            }
        };
        let file = std::mem::take(&mut job.file);
        self.job = None;
        self.end = Some(match result {
            Ok(()) => End::Done {
                bytes: std::fs::metadata(&file).map_or(0, |m| m.len()),
                file,
            },
            Err(Error::Aborted) => End::Cancelled,
            Err(Error::MissingRequiredMedia(name)) => End::Failed(format!("{name} is missing")),
            Err(error) => {
                tracing::warn!(%error, "export failed");
                End::Failed(error.to_string())
            }
        });
        true
    }
}

/// From the speed so far, once there is enough to tell.
fn time_left(passed: Duration, done: u32, frames: u32) -> Option<Duration> {
    (done >= 10 && passed >= Duration::from_secs(1))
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
    let home = std::env::var_os("HOME")?;
    Some(Path::new(&home).join("Movies")).filter(|dir| dir.is_dir())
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
    fn saved_choices_stay_in_range() {
        let saved: Choice = serde_json::from_str(r#"{"size":9}"#).unwrap();
        assert_eq!(saved.checked().how().scale, 2.0);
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
        while exporter.status().unwrap().done < 5 {
            std::thread::sleep(Duration::from_millis(5));
        }
        exporter.finish();
        assert!(exporter.status().is_none());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
