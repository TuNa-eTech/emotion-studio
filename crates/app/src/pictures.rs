//! The small pictures on clips, drawn by a worker thread.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Duration;

use emotion_project::{Asset, Clip, Files, Project, Size};
use rune::Waker;
use rune::image::Pixels;

/// Clips to draw on a background, each with its look.
struct Job {
    size: Size,
    background: String,
    height: u32,
    clips: Vec<(String, Clip)>,
    assets: Vec<Asset>,
    files: Arc<Files>,
}

/// Pixels down, for both screens twice as dense as they are drawn.
const CLIP: u32 = 72;
const TILE: u32 = 160;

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

    /// The picture of a file in the media panel.
    pub fn tile(&self, asset: &str) -> Option<&Pixels> {
        self.shown.get(&tile(asset))
    }

    /// Draws what shows an asset again, because its file is back.
    pub fn forget(&mut self, asset: &str) {
        self.ready.retain(|look, _| !look.contains(asset));
        self.asked.retain(|look| !look.contains(asset));
    }

    /// Asks for the pictures of `project` that are missing, and forgets those it does not use.
    pub fn want(&mut self, project: &Project, files: &Arc<Files>) {
        let drawn = project.clips.iter().filter(|c| c.content.is_drawn());
        let clips: Vec<(String, Clip)> = drawn
            .map(|c| {
                let look = emotion_render::look(c, project.size, &project.background);
                (look, c.clone())
            })
            .collect();
        let tiles = project.assets.iter().filter_map(of_asset);
        let tiles: Vec<(String, Clip)> = tiles
            .map(|c| {
                let look = emotion_render::look(&c, Size::Landscape, BLACK);
                (format!("tile {look}"), c)
            })
            .collect();
        let all = clips.iter().chain(&tiles);
        self.looks = all.map(|(look, c)| (c.id.clone(), look.clone())).collect();
        let used: HashSet<&String> = self.looks.values().collect();
        self.ready.retain(|look, _| used.contains(look));
        self.asked.retain(|look| used.contains(look));
        self.shown.retain(|clip, _| self.looks.contains_key(clip));

        self.ask(
            project,
            files,
            project.size,
            &project.background,
            CLIP,
            clips,
        );
        self.ask(project, files, Size::Landscape, BLACK, TILE, tiles);
        self.show();
    }

    fn ask(
        &mut self,
        project: &Project,
        files: &Arc<Files>,
        size: Size,
        background: &str,
        height: u32,
        mut clips: Vec<(String, Clip)>,
    ) {
        clips.retain(|(look, _)| !self.ready.contains_key(look) && self.asked.insert(look.clone()));
        if clips.is_empty() {
            return;
        }
        let _ = self.jobs.send(Job {
            size,
            background: background.into(),
            height,
            clips,
            assets: project.assets.clone(),
            files: files.clone(),
        });
        // A snapshot waits for its pictures.
        if rune::is_headless()
            && let Ok(pictures) = self.done.recv_timeout(Duration::from_secs(30))
        {
            self.ready.extend(pictures);
        }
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

const BLACK: &str = "#000000";

fn tile(asset: &str) -> String {
    format!("tile:{asset}")
}

/// A clip that shows an asset a quarter of the way in, as the first frame is often empty.
fn of_asset(asset: &Asset) -> Option<Clip> {
    let content = asset.content(Size::Landscape.pixels());
    let frames = asset.media.frames().unwrap_or(1);
    content.is_drawn().then(|| Clip {
        id: tile(&asset.id),
        track: String::new(),
        label: String::new(),
        start: 0,
        duration: (frames / 2).max(1),
        content,
        motion: [[0.0; 2]; 2],
        fade: [0, 0],
    })
}

fn draw(job: Job) -> Vec<(String, Pixels)> {
    let (looks, clips): (Vec<_>, Vec<_>) = job.clips.into_iter().unzip();
    match emotion_render::clip_pictures(
        job.size,
        &job.background,
        job.height,
        &clips,
        &job.assets,
        &job.files,
    ) {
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
