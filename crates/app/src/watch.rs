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

use crate::tools;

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
        let worker = std::thread::Builder::new()
            .name("watcher".into())
            .spawn({
                let leaving = leaving.clone();
                move || {
                    let mut last = read(&folder);
                    while !leaving.load(Ordering::Relaxed) {
                        tools::draw_wanted(&folder);
                        let now = read(&folder);
                        if now != last {
                            last = now;
                            if let Ok(project) = emotion_library::review(&folder, Some(&before)) {
                                let _ = send.send(project);
                                if let Some(waker) = &waker {
                                    waker();
                                }
                            }
                        }
                        std::thread::sleep(EVERY);
                    }
                    emotion_library::review(&folder, Some(&before))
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

/// All that an agent edits: the document and the code of its scenes.
fn read(folder: &Path) -> (Option<Vec<u8>>, Option<Scenes>) {
    let document = std::fs::read(folder.join("project.json")).ok();
    (document, emotion_library::scenes(folder).ok())
}
