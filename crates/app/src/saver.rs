//! Writes projects and their thumbnails on a worker thread, so the disk never holds up a frame.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::thread::JoinHandle;

use emotion_library::Library;
use emotion_project::Project;
use rune::Waker;

enum Job {
    Save(String, Arc<Project>),
    /// Draws the thumbnail of a project that has none.
    Thumbnail(String),
    /// Writes another file of a project.
    Write(PathBuf, Vec<u8>),
    /// Answers once every save before it is done.
    Flush(mpsc::Sender<bool>),
}

/// What the worker reports.
pub enum Done {
    Saved(Result<(), String>),
    /// A project has a new thumbnail.
    Thumbnail(String),
}

pub struct Saver {
    /// `None` once the app is closing.
    jobs: Option<mpsc::Sender<Job>>,
    done: mpsc::Receiver<Done>,
    worker: Option<JoinHandle<()>>,
    waker: Arc<OnceLock<Waker>>,
    closing: Arc<AtomicBool>,
}

impl Saver {
    pub fn spawn(library: Library) -> Self {
        let (jobs, todo) = mpsc::channel();
        let (report, done) = mpsc::channel();
        let waker = Arc::new(OnceLock::<Waker>::new());
        let closing = Arc::new(AtomicBool::new(false));
        let worker = std::thread::Builder::new()
            .name("saver".into())
            .spawn({
                let (waker, closing) = (waker.clone(), closing.clone());
                move || {
                    run(&library, &todo, &closing, |what| {
                        let _ = report.send(what);
                        if let Some(waker) = waker.get() {
                            waker();
                        }
                    });
                }
            })
            .expect("spawn the saver thread");
        Self {
            jobs: Some(jobs),
            done,
            worker: Some(worker),
            waker,
            closing,
        }
    }

    pub fn set_waker(&self, waker: Waker) {
        let _ = self.waker.set(waker);
    }

    pub fn save(&self, id: &str, project: Arc<Project>) {
        self.send(Job::Save(id.into(), project));
    }

    pub fn draw_thumbnail(&self, id: &str) {
        self.send(Job::Thumbnail(id.into()));
    }

    /// Writes another file of a project. It is there whole or not at all.
    pub fn write(&self, path: PathBuf, bytes: Vec<u8>) {
        self.send(Job::Write(path, bytes));
    }

    /// Waits until every project given so far is on disk.
    pub fn flush(&self) {
        self.flush_checked();
    }

    /// A failed save must block an update until a write to that same file succeeds.
    pub fn flush_checked(&self) -> bool {
        let (reply, answer) = mpsc::channel();
        self.send(Job::Flush(reply));
        answer.recv().unwrap_or(false)
    }

    /// Finishes the saves, skips the remaining thumbnails and stops.
    pub fn finish(&mut self) {
        self.closing.store(true, Ordering::Relaxed);
        self.jobs = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    pub fn done(&self) -> impl Iterator<Item = Done> + '_ {
        self.done.try_iter()
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }
}

/// Saves first; thumbnails wait until nothing else is asked for.
fn run(library: &Library, jobs: &mpsc::Receiver<Job>, closing: &AtomicBool, tell: impl Fn(Done)) {
    let mut undrawn = BTreeSet::new();
    let mut failed_projects = BTreeSet::new();
    let mut failed_files = BTreeSet::new();
    let draw = |id: String| {
        if closing.load(Ordering::Relaxed) {
            return;
        }
        // A project that went away or cannot be read needs no thumbnail.
        let Ok(project) = library.load(&id) else {
            return;
        };
        let files = library.files(&id);
        if let Err(error) = files.ensure_cache() {
            tracing::warn!(%error, id, "no thumbnail cache");
            return;
        }
        match emotion_render::poster(Arc::new(project), &Arc::new(files), &library.thumbnail(&id)) {
            Ok(()) => tell(Done::Thumbnail(id)),
            Err(error) => tracing::warn!(%error, id, "no thumbnail"),
        }
    };
    loop {
        let job = match undrawn.is_empty() {
            true => jobs.recv().ok(),
            false => match jobs.try_recv() {
                Ok(job) => Some(job),
                Err(mpsc::TryRecvError::Disconnected) => None,
                Err(mpsc::TryRecvError::Empty) => {
                    undrawn.pop_first().into_iter().for_each(&draw);
                    continue;
                }
            },
        };
        match job {
            Some(Job::Save(id, project)) => {
                let saved = library.save(&id, &project);
                if saved.is_ok() {
                    failed_projects.remove(&id);
                } else {
                    failed_projects.insert(id.clone());
                }
                tell(Done::Saved(saved.map_err(|e| e.to_string())));
                // The window compiles the scenes and asks for the thumbnail then. Compiling them
                // here would hold up the next save.
                let cache = library.files(&id).cache;
                if project.scenes.is_empty()
                    || emotion_scenes::ready(&project.scenes, &cache).is_some()
                {
                    undrawn.insert(id);
                }
            }
            Some(Job::Thumbnail(id)) => {
                undrawn.insert(id);
            }
            Some(Job::Write(path, bytes)) => {
                let new = path.with_extension("new");
                let written =
                    std::fs::write(&new, bytes).and_then(|()| std::fs::rename(&new, &path));
                if let Err(error) = written {
                    tracing::warn!(%error, path = %path.display(), "file not written");
                    failed_files.insert(path);
                } else {
                    failed_files.remove(&path);
                }
            }
            Some(Job::Flush(reply)) => {
                // A snapshot waits for its pictures too.
                if rune::is_headless() {
                    std::mem::take(&mut undrawn).into_iter().for_each(&draw);
                }
                let _ = reply.send(failed_projects.is_empty() && failed_files.is_empty());
            }
            None => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_waits_for_each_failed_save_to_recover() {
        let root = tempfile::tempdir().unwrap();
        let library = Library::open(root.path()).unwrap();
        let mut saver = Saver::spawn(library);
        let path = root.path().join("missing").join("draft");
        saver.write(path.clone(), vec![1]);
        assert!(!saver.flush_checked());
        saver.write(root.path().join("another"), vec![2]);
        assert!(!saver.flush_checked());
        std::fs::create_dir(path.parent().unwrap()).unwrap();
        saver.write(path, vec![3]);
        assert!(saver.flush_checked());
        saver.finish();
        assert!(!saver.flush_checked());
    }

    #[test]
    fn finishing_writes_every_save_in_order() {
        let root = std::env::temp_dir().join(format!("emotion-saver-{}", std::process::id()));
        let library = Library::open(&root).unwrap();
        let id = library.create(&Project::new("0")).unwrap();
        let mut saver = Saver::spawn(library.clone());
        for title in 1..=20 {
            saver.save(&id, Arc::new(Project::new(title.to_string())));
        }
        saver.finish();
        assert_eq!(library.load(&id).unwrap().title, "20");
        let failed = saver.done().any(|d| matches!(d, Done::Saved(Err(_))));
        assert!(!failed);
        std::fs::remove_dir_all(root).unwrap();
    }
}
