//! Follows a project's folder while an agent works in it, on its own thread: reads the document
//! each time it is saved, and draws the stills the agent may not draw itself.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use emotion_library::Problem;
use emotion_project::{Project, Scenes};
use rune::Waker;

use crate::{file_access::FileStamp, tools};

const EVERY: Duration = Duration::from_millis(50);

pub type Read = Result<Project, Vec<Problem>>;

pub struct Watcher {
    /// Documents that can be shown. One that cannot may be half written, so only the last one
    /// tells about that.
    seen: mpsc::Receiver<Project>,
    leaving: Arc<AtomicBool>,
    worker: Option<JoinHandle<Read>>,
}

impl Watcher {
    /// `before` is the document as the agent finds it.
    pub fn spawn(folder: PathBuf, before: Arc<Project>, waker: Option<Waker>) -> Self {
        let (send, seen) = mpsc::channel();
        let leaving = Arc::new(AtomicBool::new(false));
        let identity = crate::file_access::directory_id(&folder).ok();
        let worker = std::thread::Builder::new()
            .name("watcher".into())
            .spawn({
                let leaving = leaving.clone();
                move || {
                    let same_folder = || {
                        identity.is_some()
                            && crate::file_access::directory_id(&folder).ok() == identity
                    };
                    if !same_folder() {
                        return Err(Vec::new());
                    }
                    let mut last = read(&folder);
                    while !leaving.load(Ordering::Relaxed) {
                        if !same_folder() {
                            return Err(Vec::new());
                        }
                        tools::draw_wanted(&folder);
                        let now = read(&folder);
                        if now != last {
                            last = now;
                            if let Ok(project) = review(&folder, Some(&before)) {
                                let _ = send.send(project);
                                if let Some(waker) = &waker {
                                    waker();
                                }
                            }
                        }
                        std::thread::sleep(EVERY);
                    }
                    if !same_folder() {
                        return Err(Vec::new());
                    }
                    review(&folder, Some(&before))
                }
            })
            .expect("spawn the watcher thread");
        Self {
            seen,
            leaving,
            worker: Some(worker),
        }
    }

    /// The newest document since the last call.
    pub fn seen(&self) -> Option<Project> {
        self.seen.try_iter().last()
    }

    pub fn finished(&self) -> bool {
        self.worker.is_none()
    }

    /// A turn waiting for a compile has already taken its final document.
    pub fn finish(&mut self) -> Option<Read> {
        self.leaving.store(true, Ordering::Relaxed);
        let worker = self.worker.take()?;
        Some(worker.join().expect("the watcher does not panic"))
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.leaving.store(true, Ordering::Relaxed);
    }
}

/// The library reads by path. Reject links and discard a review if the
/// document was replaced or edited while the library was reading it.
pub(crate) fn review(folder: &Path, before: Option<&Project>) -> Read {
    let path = folder.join("project.json");
    let problem = |source| {
        vec![Problem::Unreadable(emotion_library::Error::Io {
            path: path.clone(),
            source,
        })]
    };
    let stamp = FileStamp::inspect(&path).map_err(problem)?;
    let result = emotion_library::review(folder, before);
    if FileStamp::inspect(&path).map_err(problem)? != stamp {
        return Err(problem(std::io::Error::other(
            "The project changed during review.",
        )));
    }
    result
}

/// Detect document changes without opening a link or blocking on a pipe.
fn read(folder: &Path) -> (Option<FileStamp>, Option<Scenes>) {
    let document = FileStamp::inspect(&folder.join("project.json")).ok();
    (document, emotion_library::scenes(folder).ok())
}

#[cfg(all(test, unix))]
#[test]
fn watcher_and_preview_refuse_a_linked_project_document() {
    use std::fs;
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let library = emotion_library::Library::open(temp.path()).unwrap();
    let before = Arc::new(Project::new("Active"));
    let id = library.create(&before).unwrap();
    let other = library.create(&Project::new("Neighbor")).unwrap();
    let folder = library.folder(&id);
    let document = folder.join("project.json");
    let cache = folder.join(".cache");
    let mut watcher = Watcher::spawn(folder.clone(), before, None);
    fs::remove_file(&document).unwrap();
    symlink(library.folder(&other).join("project.json"), &document).unwrap();
    let result = watcher.finish().unwrap();
    fs::write(cache.join("still-0.want"), "").unwrap();
    tools::draw_wanted(&folder);
    assert!(result.is_err());
    assert!(watcher.seen().is_none());
    assert!(read(&folder).0.is_none());
    assert!(tools::load(&folder).is_err());
    assert!(!cache.join("still-0.png").exists());
    assert!(!cache.join("still-0.want").exists());
}
