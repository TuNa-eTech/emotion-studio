//! The small pictures on clips, drawn by a worker thread.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Duration;

use emotion_project::{Clip, Project, Size};
use rune::Waker;
use rune::image::Pixels;

/// Clips to draw on a background, each with its look.
struct Job {
    size: Size,
    background: String,
    clips: Vec<(String, Clip)>,
}

pub struct Pictures {
    /// What to draw on each clip. It stays until the picture of a new look is ready.
    shown: HashMap<String, Pixels>,
    /// Pictures by look.
    ready: HashMap<String, Pixels>,
    /// The look of each clip.
    looks: HashMap<String, String>,
    asked: HashSet<String>,
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Vec<(String, Pixels)>>,
    waker: Arc<OnceLock<Waker>>,
}

impl Pictures {
    pub fn spawn() -> Self {
        let (jobs, todo) = mpsc::channel();
        let (report, done) = mpsc::channel();
        let waker = Arc::new(OnceLock::<Waker>::new());
        std::thread::Builder::new()
            .name("pictures".into())
            .spawn({
                let waker = waker.clone();
                move || {
                    for job in todo {
                        let _ = report.send(draw(job));
                        if let Some(waker) = waker.get() {
                            waker();
                        }
                    }
                }
            })
            .expect("spawn the pictures thread");
        Self {
            shown: HashMap::new(),
            ready: HashMap::new(),
            looks: HashMap::new(),
            asked: HashSet::new(),
            jobs,
            done,
            waker,
        }
    }

    pub fn set_waker(&self, waker: Waker) {
        let _ = self.waker.set(waker);
    }

    pub fn get(&self, clip: &str) -> Option<&Pixels> {
        self.shown.get(clip)
    }

    /// Asks for the pictures of `project` that are missing, and forgets those it does not use.
    pub fn want(&mut self, project: &Project) {
        self.looks = project
            .clips
            .iter()
            .map(|c| {
                let look = emotion_render::look(c, project.size, &project.background);
                (c.id.clone(), look)
            })
            .collect();
        let used: HashSet<&String> = self.looks.values().collect();
        self.ready.retain(|look, _| used.contains(look));
        self.asked.retain(|look| used.contains(look));
        self.shown.retain(|clip, _| self.looks.contains_key(clip));

        let mut clips = Vec::new();
        for clip in &project.clips {
            let look = &self.looks[&clip.id];
            if !self.ready.contains_key(look) && self.asked.insert(look.clone()) {
                clips.push((look.clone(), clip.clone()));
            }
        }
        if !clips.is_empty() {
            let background = project.background.clone();
            let _ = self.jobs.send(Job {
                size: project.size,
                background,
                clips,
            });
            // A snapshot waits for its pictures.
            if rune::is_headless()
                && let Ok(pictures) = self.done.recv_timeout(Duration::from_secs(30))
            {
                self.ready.extend(pictures);
            }
        }
        self.show();
    }

    /// Takes in finished pictures. Returns whether there were any.
    pub fn poll(&mut self) -> bool {
        let before = self.ready.len();
        self.ready.extend(self.done.try_iter().flatten());
        let new = self.ready.len() != before;
        if new {
            self.show();
        }
        new
    }

    fn show(&mut self) {
        for (clip, look) in &self.looks {
            if let Some(picture) = self.ready.get(look) {
                self.shown.insert(clip.clone(), picture.clone());
            }
        }
    }
}

fn draw(job: Job) -> Vec<(String, Pixels)> {
    let (looks, clips): (Vec<_>, Vec<_>) = job.clips.into_iter().unzip();
    match emotion_render::clip_pictures(job.size, &job.background, &clips) {
        Ok(pictures) => {
            let pixels = pictures
                .into_iter()
                .map(|p| Pixels::from_rgba(p.width, p.height, p.rgba));
            looks.into_iter().zip(pixels).collect()
        }
        Err(error) => {
            tracing::warn!(%error, "no pictures for the timeline");
            Vec::new()
        }
    }
}
