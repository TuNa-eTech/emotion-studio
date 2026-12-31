//! Writes projects and their thumbnails on a worker thread, so the disk never holds up a frame.

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::thread::JoinHandle;

use emotion_library::Library;
use emotion_project::Project;
use rune::Waker;

/// Captured when the editor opens the project, not when the worker starts.
#[derive(Clone, Eq, PartialEq, Ord, PartialOrd)]
struct Destination {
    id: String,
    key: Option<String>,
}

impl Destination {
    fn check(&self, library: &Library) -> io::Result<()> {
        if self.key.is_some() && self.key == crate::projects::trust_key(library, &self.id) {
            Ok(())
        } else {
            Err(io::Error::other(
                "The project folder changed. Reopen the project.",
            ))
        }
    }
}

enum Job {
    Save(Destination, Arc<Project>),
    /// Draws the thumbnail of a project that has none.
    Thumbnail(Destination),
    /// Writes another file of a project.
    Write {
        target: Destination,
        name: String,
        bytes: Vec<u8>,
    },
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

    pub fn save(&self, id: &str, key: Option<String>, project: Arc<Project>) {
        self.send(Job::Save(Destination { id: id.into(), key }, project));
    }

    pub fn draw_thumbnail(&self, id: &str, key: Option<String>) {
        self.send(Job::Thumbnail(Destination { id: id.into(), key }));
    }

    /// Writes another file of a project. It is there whole or not at all.
    pub fn write(&self, id: &str, key: &str, name: &str, bytes: Vec<u8>) {
        self.send(Job::Write {
            target: Destination {
                id: id.into(),
                key: Some(key.into()),
            },
            name: name.into(),
            bytes,
        });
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

/// A queued chat belongs to the folder opened by Studio, even if another
/// project has taken its place before the worker catches up.
fn write_beside(
    library: &Library,
    target: &Destination,
    name: &str,
    bytes: &[u8],
) -> io::Result<()> {
    if Path::new(name).file_name() != Some(name.as_ref()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let folder = library.folder(&target.id);
    let verify = || target.check(library);
    verify()?;
    #[cfg(unix)]
    {
        use rustix::fs::{AtFlags, Mode, OFlags, open, openat, renameat, unlinkat};
        use std::{fs::File, os::unix::fs::MetadataExt};
        // Pin the directory for creation, publication and cleanup. A rename
        // during the write must never redirect any of them to another folder.
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let dir = File::from(open(&folder, flags, Mode::empty())?);
        verify()?;
        let pinned = dir.metadata()?;
        let current = folder.symlink_metadata()?;
        if (pinned.dev(), pinned.ino()) != (current.dev(), current.ino()) {
            return Err(io::Error::other("project folder changed before saving"));
        }
        let tmp = format!(".studio-{}.tmp", uuid::Uuid::new_v4());
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut file = File::from(openat(&dir, tmp.as_str(), flags, Mode::RUSR | Mode::WUSR)?);
        let result = (|| {
            file.write_all(bytes)?;
            file.sync_all()?;
            verify()?;
            renameat(&dir, tmp.as_str(), &dir, name)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = unlinkat(&dir, tmp.as_str(), AtFlags::empty());
        }
        result
    }
    #[cfg(windows)]
    {
        let mut tmp = tempfile::NamedTempFile::new_in(&folder)?;
        verify()?;
        tmp.write_all(bytes)?;
        tmp.as_file().sync_all()?;
        verify()?;
        tmp.persist(folder.join(name))?;
        Ok(())
    }
}

/// Saves first; thumbnails wait until nothing else is asked for.
fn run(library: &Library, jobs: &mpsc::Receiver<Job>, closing: &AtomicBool, tell: impl Fn(Done)) {
    let mut undrawn = BTreeSet::new();
    let mut failed_projects = BTreeSet::new();
    let mut failed_files = BTreeSet::new();
    let draw = |target: Destination| {
        if closing.load(Ordering::Relaxed) || target.check(library).is_err() {
            return;
        }
        let id = target.id.clone();
        if crate::file_access::FileStamp::inspect(&library.folder(&id).join("project.json"))
            .is_err()
        {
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
        let Ok(cache_id) = crate::file_access::directory_id(&files.cache) else {
            return;
        };
        // Render beside the destination. Neither an existing link nor a
        // project switch while rendering may redirect the finished picture.
        let Ok(tmp) = tempfile::Builder::new()
            .suffix(".png")
            .tempfile_in(&files.cache)
        else {
            return;
        };
        let files = Arc::new(files);
        if let Err(error) = emotion_render::poster(Arc::new(project), &files, tmp.path()) {
            tracing::warn!(%error, id, "no thumbnail");
            return;
        }
        if target.check(library).is_ok()
            && crate::file_access::directory_id(&files.cache).ok() == Some(cache_id)
            && tmp.persist(library.thumbnail(&id)).is_ok()
        {
            tell(Done::Thumbnail(id));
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
            Some(Job::Save(target, project)) => {
                let id = &target.id;
                let saved = target
                    .check(library)
                    .map_err(|e| e.to_string())
                    .and_then(|()| library.save(id, &project).map_err(|e| e.to_string()));
                if let Err(error) = saved {
                    failed_projects.insert(id.clone());
                    tell(Done::Saved(Err(error)));
                    continue;
                }
                failed_projects.remove(id);
                tell(Done::Saved(Ok(())));
                // The window compiles the scenes and asks for the thumbnail then. Compiling them
                // here would hold up the next save.
                let cache = library.files(id).cache;
                if project.scenes.is_empty()
                    || emotion_scenes::ready(&project.scenes, &cache).is_some()
                {
                    undrawn.insert(target);
                }
            }
            Some(Job::Thumbnail(target)) => {
                undrawn.insert(target);
            }
            Some(Job::Write {
                target,
                name,
                bytes,
            }) => {
                let path = library.folder(&target.id).join(&name);
                if let Err(error) = write_beside(library, &target, &name, &bytes) {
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

    #[cfg(unix)]
    #[test]
    fn chat_save_never_writes_through_an_existing_link() {
        use std::{
            fs,
            os::unix::fs::{PermissionsExt, symlink},
        };

        let root = tempfile::tempdir().unwrap();
        let library = Library::open(root.path()).unwrap();
        let id = library.create(&Project::new("My film")).unwrap();
        let folder = library.folder(&id);
        let chat = folder.join("chat.json");
        let other = root.path().join("another-chat");
        fs::write(&other, b"private").unwrap();
        symlink(&other, folder.join("chat.new")).unwrap();
        symlink(&other, &chat).unwrap();
        let key = crate::projects::trust_key(&library, &id).unwrap();
        let mut saver = Saver::spawn(library);
        saver.write(&id, &key, "chat.json", b"draft".to_vec());
        assert!(saver.flush_checked());
        saver.finish();
        assert_eq!(fs::read(&other).unwrap(), b"private");
        assert_eq!(fs::read(&chat).unwrap(), b"draft");
        assert!(!chat.is_symlink());
        assert_eq!(fs::metadata(chat).unwrap().permissions().mode() & 0o077, 0);
    }

    #[test]
    fn queued_chat_does_not_follow_a_replaced_project() {
        use std::fs;
        let root = tempfile::tempdir().unwrap();
        let library = Library::open(root.path()).unwrap();
        let id = library.create(&Project::new("My film")).unwrap();
        let folder = library.folder(&id);
        // Queue first and start the worker only after swapping the folder.
        let (tx, rx) = mpsc::channel();
        tx.send(Job::Write {
            target: Destination {
                id: id.clone(),
                key: crate::projects::trust_key(&library, &id),
            },
            name: "chat.json".into(),
            bytes: b"old draft".to_vec(),
        })
        .unwrap();
        drop(tx);
        fs::rename(&folder, root.path().join("original")).unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("chat.json"), b"new draft").unwrap();
        run(&library, &rx, &AtomicBool::new(false), |_| {});
        assert_eq!(fs::read(folder.join("chat.json")).unwrap(), b"new draft");
        assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
    }

    #[test]
    fn queued_save_does_not_overwrite_a_replacement_or_draw_its_thumbnail() {
        let root = tempfile::tempdir().unwrap();
        let library = Library::open(root.path()).unwrap();
        let id = library.create(&Project::new("First")).unwrap();
        let other = library.create(&Project::new("Other")).unwrap();
        let folder = library.folder(&id);
        let (tx, rx) = mpsc::channel();
        let (reply, saved) = mpsc::channel();
        let dest = Destination {
            id: id.clone(),
            key: crate::projects::trust_key(&library, &id),
        };
        tx.send(Job::Save(dest.clone(), Arc::new(Project::new("Edited"))))
            .unwrap();
        tx.send(Job::Thumbnail(dest)).unwrap();
        tx.send(Job::Flush(reply)).unwrap();
        drop(tx);
        std::fs::rename(&folder, root.path().join("original")).unwrap();
        std::fs::rename(library.folder(&other), &folder).unwrap();
        run(&library, &rx, &AtomicBool::new(false), |_| {});
        assert_eq!(library.load(&id).unwrap().title, "Other");
        assert!(!saved.recv().unwrap());
        assert!(!library.thumbnail(&id).exists());
    }

    #[test]
    fn restart_waits_for_each_failed_save_to_recover() {
        let root = tempfile::tempdir().unwrap();
        let library = Library::open(root.path()).unwrap();
        let id = library.create(&Project::new("My film")).unwrap();
        let key = crate::projects::trust_key(&library, &id).unwrap();
        let path = library.folder(&id).join("draft");
        let mut saver = Saver::spawn(library);
        std::fs::create_dir(&path).unwrap();
        saver.write(&id, &key, "draft", vec![1]);
        assert!(!saver.flush_checked());
        saver.write(&id, &key, "another", vec![2]);
        assert!(!saver.flush_checked());
        std::fs::remove_dir(path).unwrap();
        saver.write(&id, &key, "draft", vec![3]);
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
        let key = crate::projects::trust_key(&library, &id);
        for title in 1..=20 {
            saver.save(&id, key.clone(), Arc::new(Project::new(title.to_string())));
        }
        saver.finish();
        assert_eq!(library.load(&id).unwrap().title, "20");
        let failed = saver.done().any(|d| matches!(d, Done::Saved(Err(_))));
        assert!(!failed);
        std::fs::remove_dir_all(root).unwrap();
    }
}
