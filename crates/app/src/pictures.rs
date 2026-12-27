//! The small pictures on clips, drawn by a worker thread.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Duration;

use emotion_project::{Asset, Clip, Files, Project, Scenes, Size};
use rune::Waker;
use rune::image::Pixels;

/// Clips to draw on a background, each with its look.
struct Job {
    fps: u32,
    size: Size,
    background: String,
    height: u32,
    clips: Vec<(String, Clip)>,
    assets: Vec<Asset>,
    files: Arc<Files>,
    /// The code of the scenes among the clips.
    scenes: Scenes,
}

const CLIP: u32 = 72;
pub struct Pictures {
    pub strip: std::cell::RefCell<Strip>,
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
            strip: std::cell::RefCell::new(Strip::spawn(waker.clone())),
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

    /// Draws what shows an asset again, because its file is back.
    pub fn forget(&mut self, asset: &str) {
        self.strip.get_mut().invalidate();
        self.ready.retain(|look, _| !look.contains(asset));
        self.asked.retain(|look| !look.contains(asset));
    }

    /// Asks for the pictures of `project` that are missing, and forgets those it does not use.
    pub fn want(&mut self, project: &Project, files: &Arc<Files>) {
        self.strip.get_mut().invalidate();
        let drawn = project.clips.iter().filter(|c| c.content.is_drawn());
        // A scene looks different once new code is compiled.
        let program = emotion_scenes::latest(&project.scenes, &files.cache);
        let program = program.map(|program| program.key).unwrap_or_default();
        let clips: Vec<(String, Clip)> = drawn
            .map(|c| {
                let mut look = emotion_render::look(c, project.size, &project.background);
                if c.content.scene().is_some() {
                    look = format!("{look} {program}");
                }
                (look, c.clone())
            })
            .collect();
        let all = clips.iter();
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
            fps: project.fps,
            size,
            background: background.into(),
            height,
            clips,
            assets: project.assets.clone(),
            files: files.clone(),
            scenes: project.scenes.clone(),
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
        let sampled = self.strip.get_mut().poll();
        let before = self.ready.len();
        self.ready.extend(self.done.try_iter().flatten());
        let new = self.ready.len() != before;
        if new {
            self.show();
        }
        new || sampled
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
    match emotion_render::timeline_pictures(
        job.size,
        &job.background,
        job.height,
        &clips,
        &job.assets,
        &job.files,
        job.fps,
        &job.scenes,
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

/// Video strip tiles use the project's frame rate and clip source offsets. At most one
/// batch is in flight. Each redraw replaces the remaining work with the current viewport.
type Key = (String, u32);
type Tiles = Vec<(Key, Option<Pixels>)>;
const BATCH: usize = 12;
/// Each tile is at most 128 × 72 RGBA. 512 tiles occupy at most 18 MiB.
const CAPACITY: usize = 512;
pub struct Strip {
    generation: u64,
    active: bool,
    pending: indexmap::IndexMap<Key, bool>,
    cache: indexmap::IndexMap<Key, Option<Pixels>>,
    jobs: mpsc::Sender<(u64, Job, Vec<Key>)>,
    done: mpsc::Receiver<(u64, Tiles)>,
}

impl Strip {
    fn spawn(wake: Arc<OnceLock<Waker>>) -> Self {
        let (jobs, rx) = mpsc::channel::<(u64, Job, Vec<Key>)>();
        let (tx, done) = mpsc::channel();
        std::thread::Builder::new()
            .name("timeline tiles".into())
            .spawn(move || {
                for (generation, job, keys) in rx {
                    let mut images = draw(job).into_iter().map(|(_, image)| image);
                    let tiles = keys.into_iter().map(|key| (key, images.next())).collect();
                    if tx.send((generation, tiles)).is_err() {
                        break;
                    }
                    if let Some(wake) = wake.get() {
                        wake();
                    }
                }
            })
            .expect("spawn timeline tile worker");
        Self {
            active: false,
            generation: 0,
            pending: Default::default(),
            cache: Default::default(),
            jobs,
            done,
        }
    }
    pub fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.pending.clear();
        self.cache.clear();
    }
    fn poll(&mut self) -> bool {
        if let Ok((generation, tiles)) = self.done.try_recv() {
            self.active = false;
            if generation == self.generation {
                self.cache.extend(tiles);
                while self.cache.len() > CAPACITY {
                    self.cache.shift_remove_index(0);
                }
            }
            return true;
        }
        false
    }
    pub fn begin(&mut self) {
        self.pending.clear();
    }
    pub fn tile(&mut self, id: &str, frame: u32, visible: bool) -> Option<Pixels> {
        let key = (id.to_owned(), frame);
        let image = self.cache.get(&key).cloned().flatten();
        if !self.active {
            // Count cache hits as well as misses. A very large viewport must converge
            // instead of decoding and immediately evicting the same tiles forever.
            *self.pending.entry(key).or_default() |= visible;
        }
        image
    }
    fn batch(&mut self) -> Vec<Key> {
        if self.active || self.pending.is_empty() {
            return vec![];
        }
        self.pending.sort_by(|_, a, _, b| b.cmp(a));
        self.pending.truncate(CAPACITY);
        let batch: Vec<_> = self
            .pending
            .keys()
            .filter(|k| !self.cache.contains_key(*k))
            .take(BATCH)
            .cloned()
            .collect();
        if self.cache.len() + batch.len() > CAPACITY {
            self.cache.retain(|key, _| self.pending.contains_key(key));
        }
        batch
    }
    pub fn submit(&mut self, p: &Project, files: &Arc<Files>) {
        let mut clips = Vec::new();
        let mut keys = Vec::new();
        for key in self.batch() {
            let Some(source) = p.clip(&key.0) else {
                continue;
            };
            let mut clip = source.clone();
            let offset = key
                .1
                .saturating_sub(source.content.from())
                .min(source.duration - 1);
            clip.motion = [source.offset_at(source.start + offset); 2];
            clip.content.set_from(key.1);
            clip.duration = 1;
            clips.push((clip.id.clone(), clip));
            keys.push(key);
        }
        if clips.is_empty() {
            return;
        }
        let assets = p
            .assets
            .iter()
            .filter(|a| clips.iter().any(|(_, c)| c.content.uses(&a.id)))
            .cloned()
            .collect();
        let job = Job {
            fps: p.fps,
            size: p.size,
            background: p.background.clone(),
            height: CLIP,
            clips,
            assets,
            files: files.clone(),
            scenes: p.scenes.clone(),
        };
        self.active = self.jobs.send((self.generation, job, keys)).is_ok();
    }
}

/// Quantize to powers of two in source space, so small zoom steps reuse images.
pub fn sample(from: u32, duration: u32, cell: usize, frames_per_cell: f64) -> u32 {
    let stride = 2f64.powf((frames_per_cell / 3.).max(1.).log2().floor());
    let middle = (cell as f64 + 0.5) * frames_per_cell;
    let offset = ((middle / stride).floor() * stride) as u32;
    from.saturating_add(offset.min(duration.saturating_sub(1)))
}

#[cfg(test)]
mod strip_tests {
    use super::*;
    #[test]
    fn sampling_stays_on_source_and_in_trim() {
        let frames: Vec<_> = (0..4).map(|i| sample(0, 180, i, 48.)).collect();
        assert!(frames.windows(2).all(|a| a[0] < a[1]));
        for i in 0..8 {
            assert_eq!(sample(40, 180, i, 48.), 40 + sample(0, 180, i, 48.));
        }
        assert_eq!(sample(7, 1, 15, 12.), 7);
    }
    #[test]
    fn oversized_viewport_finishes_and_prioritizes_visible_frames() {
        let mut strip = Strip::spawn(Default::default());
        for _ in 0..CAPACITY.div_ceil(BATCH) {
            strip.begin();
            strip.tile("preload", 1, false);
            for i in 0..=CAPACITY {
                strip.tile("visible", i as u32, true);
            }
            for key in strip.batch() {
                assert_eq!(key.0, "visible");
                strip.cache.insert(key, None);
            }
        }
        assert_eq!(strip.cache.len(), CAPACITY);
        strip.tile("visible", CAPACITY as u32, true);
        assert!(strip.batch().is_empty());
        strip.begin();
        strip.tile("other", 1, true);
        assert_eq!(strip.batch(), vec![("other".to_owned(), 1)]);
        assert!(strip.cache.len() < CAPACITY);
    }
    #[test]
    fn stale_batch_cannot_replace_tiles_in_next_project() {
        let mut strip = Strip::spawn(Default::default());
        let (tx, rx) = mpsc::channel();
        strip.done = rx;
        let key = ("same-id".to_owned(), 3);
        strip.active = true;
        tx.send((0, vec![(key.clone(), None)])).unwrap();
        strip.invalidate();
        assert!(strip.poll() && !strip.active && !strip.cache.contains_key(&key));
    }
}
