//! A transient document for the viewer, independent of the editable timeline.
use crate::browser::MediaSource;
use crate::speaker;
use crate::studio::{Studio, to_surface};
use emotion_project::{Asset, Clip, Content, Files, Media, Project, Size};
use emotion_render::{FrameRender, PreviewEngine};
use indexmap::IndexMap;
use rune::{Key, KeyEvent, NativeSurface, Tx, Waker, image::Pixels};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock, mpsc};

pub struct Viewer {
    pub id: String,
    pub title: String,
    pub engine: PreviewEngine,
    pub surface: NativeSurface,
    pub duration: u32,
    pub fps: u32,
    pub audio: bool,
    pub still: bool,
    /// Ends when the scenes it shows are compiled.
    building: Option<mpsc::Receiver<()>>,
    /// It shows scenes and there is no engine to compile them.
    pub needs_engine: bool,
}
struct Scene {
    project: Arc<Project>,
    files: Arc<Files>,
}
/// The sandbox requires an existing absolute assets directory even for a template without media.
pub(crate) fn catalog_files(root: &std::path::Path) -> std::io::Result<Files> {
    let cache = root.join(".catalog");
    let assets = cache.join("assets");
    std::fs::create_dir_all(&assets)?;
    Ok(Files { assets, cache })
}

/// Words that show what a font looks like, on a landscape frame.
fn sample(font: &str) -> Vec<Content> {
    let line = |y, size, text: &str| Content::Text {
        style: Default::default(),
        x: 960.0,
        y,
        size,
        fill: "#ffffff".into(),
        text: text.into(),
        font: Some(font.into()),
    };
    vec![line(620.0, 480.0, "Aa"), line(860.0, 110.0, "0123456789")]
}

impl Studio {
    fn scene(&self, id: &str, source: MediaSource) -> Option<Scene> {
        let p = self.history.project();
        let b = &self.media.browser;
        if source == MediaSource::Catalog {
            return Some(Scene {
                project: b.variant(id)?.preview(p.size, p.fps).into(),
                // Every project shares the compiled scenes of the catalog.
                files: Arc::new(catalog_files(self.projects.library().root()).ok()?),
            });
        }
        let (files, fps) = if source == MediaSource::Library {
            let item = b.index.items.get(id)?;
            (
                Arc::new(self.projects.library().files(&item.sources.first()?.0)),
                item.fps,
            )
        } else {
            (self.media.files.clone(), p.fps)
        };
        let a = match source {
            MediaSource::Project => p.asset(id)?,
            MediaSource::Library => &b.index.items.get(id)?.asset,
            MediaSource::Catalog => return None,
        };
        let size = match a.media.size() {
            Some([w, h]) if w < h => Size::Portrait,
            Some([w, h]) if w == h => Size::Square,
            _ => Size::Landscape,
        };
        let duration = a.media.frames().unwrap_or(1);
        let mut doc = Project {
            size,
            fps,
            duration,
            ..Project::new(&a.name)
        };
        doc.assets.push(a.clone());
        let contents = match a.font() {
            Some(font) => sample(font),
            None => vec![a.content(size.pixels())?],
        };
        for (i, content) in contents.into_iter().enumerate() {
            doc.clips.push(Clip {
                id: format!("source-{i}"),
                track: doc.tracks[0].id.clone(),
                label: a.name.clone(),
                start: 0,
                duration,
                content,
                motion: [[0.; 2]; 2],
                fade: [0; 2],
            });
        }
        Some(Scene {
            project: doc.into(),
            files,
        })
    }
    pub fn open_viewer(&mut self, id: &str) {
        let Some(scene) = self.scene(id, self.media.browser.source) else {
            let asset = self.browsing_asset(id);
            if asset.is_some_and(|a| a.media == Media::Document) {
                self.media
                    .complain("Documents open in their own app. Use Show in Finder.".into());
            }
            return;
        };
        let doc = scene.project;
        let asset = doc.assets.first();
        if asset.is_some_and(|a| !scene.files.asset(a).is_file()) {
            self.media.complain("This file is missing.".into());
            return;
        }
        let audio = asset.is_some_and(|a| matches!(a.media, Media::Audio { .. }));
        let still = asset.is_some_and(|a| matches!(a.media, Media::Image { .. } | Media::Font));
        if self.engine.is_playing() {
            self.pause();
        }
        self.media.viewer = None;
        let surface = NativeSurface::new();
        if let Some(w) = self.media.posters.waker.get() {
            surface.set_waker(w.clone());
        }
        let has_scenes = !doc.scenes.is_empty();
        let needs_engine = has_scenes && emotion_scenes::Engine::find().is_none();
        let building = (has_scenes && !needs_engine).then(|| {
            let (done, building) = mpsc::channel();
            let (scenes, cache) = (doc.scenes.clone(), scene.files.cache.clone());
            std::thread::spawn(move || {
                if let Err(error) = emotion_scenes::build(&scenes, &cache) {
                    tracing::warn!(%error, "a template does not compile");
                }
                let _ = done.send(());
            });
            building
        });
        let picture = surface.clone();
        let mut serial = 0;
        let engine = PreviewEngine::spawn(
            doc.clone(),
            scene.files,
            0.5,
            Box::new(speaker::open),
            move |shown| {
                serial += 1;
                let _ = picture.push_bytes(to_surface(shown.picture), serial);
            },
        );
        if !still {
            engine.play();
        }
        self.media.viewer = Some(Viewer {
            id: id.into(),
            title: doc.title.clone(),
            engine,
            surface,
            duration: doc.duration,
            fps: doc.fps,
            audio,
            still,
            building,
            needs_engine,
        });
    }
    pub fn poll_viewer(&mut self) {
        let Some(viewer) = &mut self.media.viewer else {
            return;
        };
        if viewer
            .building
            .as_ref()
            .is_some_and(|b| b.try_recv().is_ok())
        {
            viewer.building = None;
            viewer.engine.reload();
        }
    }
    pub fn next_viewer(&mut self, step: isize) {
        let Some(v) = &self.media.viewer else { return };
        let ids = self.media_ids();
        if let Some(i) = ids.iter().position(|id| *id == v.id) {
            for d in 1..=ids.len() {
                let j = (i as isize + d as isize * step).rem_euclid(ids.len() as isize) as usize;
                let document = |a: &Asset| a.media == Media::Document;
                let hidden = self.browsing_asset(&ids[j]).is_some_and(document);
                if !hidden
                    && (self.media.browser.source != MediaSource::Project
                        || !self.media.is_missing(&ids[j]))
                {
                    self.open_viewer(&ids[j]);
                    break;
                }
            }
        }
    }
    pub fn viewer_toggle(&self) {
        if let Some(v) = &self.media.viewer
            && !v.still
        {
            if v.engine.is_playing() {
                v.engine.pause()
            } else {
                v.engine.play()
            }
        }
    }
    pub fn media_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let space = matches!(&event.key,Key::Text(t) if t==" ");
        if self.media.viewer.is_some() {
            match event.key {
                Key::Escape => self.media.viewer = None,
                Key::Left => self.next_viewer(-1),
                Key::Right => self.next_viewer(1),
                _ if space => self.viewer_toggle(),
                _ => {}
            }
            return true;
        }
        if !tx
            .focused()
            .is_some_and(|key| key.starts_with("media-item-") || key == "media-list")
        {
            return false;
        }
        if event.is_command('a') && self.media.browser.source != MediaSource::Catalog {
            self.media.browser.reset_selection();
            self.media.browser.selected = self.media_ids().into_iter().collect();
        } else if space {
            if let Some(id) = self.media.browser.selected.last().cloned() {
                self.open_viewer(&id);
            }
        } else if event.key == Key::Escape {
            self.media.browser.reset_selection();
        } else if matches!(event.key, Key::Delete | Key::Backspace) {
            if self.media.browser.source == MediaSource::Project {
                self.request_delete();
            }
        } else {
            return false;
        }
        true
    }
    pub fn poster_visible(&mut self, id: &str, source: MediaSource, key: String, visible: bool) {
        if !visible {
            self.media.posters.cancel(&key);
            return;
        }
        if self.media.posters.cache.contains_key(&key) {
            return;
        }
        if source == MediaSource::Catalog
            && emotion_scenes::Engine::find().is_none()
            && let Some(poster) = self.media.browser.variant(id).and_then(|v| v.poster())
            && let Some(pixels) = decode(poster)
        {
            self.media.posters.keep(key, pixels);
            return;
        }
        if let Some(scene) = self.scene(id, source) {
            self.media.posters.enqueue(key, scene);
        }
    }
}

// Only mount jobs for visible tiles. Skip jobs scrolled away before decode starts.
pub struct Posters {
    jobs: mpsc::Sender<(String, Scene)>,
    done: mpsc::Receiver<(String, Option<Pixels>)>,
    active: Arc<Mutex<HashSet<String>>>,
    pub cache: IndexMap<String, Pixels>,
    pub waker: Arc<OnceLock<Waker>>,
}
impl Posters {
    pub fn new() -> Self {
        let (jobs, rx) = mpsc::channel::<(String, Scene)>();
        let (tx, done) = mpsc::channel();
        let active = Arc::new(Mutex::new(HashSet::new()));
        let waker = Arc::new(OnceLock::<Waker>::new());
        let (wanted, wake) = (active.clone(), waker.clone());
        std::thread::spawn(move || {
            for (id, scene) in rx {
                if !wanted.lock().unwrap().remove(&id) {
                    continue;
                }
                let pixels = draw(scene);
                if tx.send((id, pixels)).is_err() {
                    break;
                }
                if let Some(w) = wake.get() {
                    w();
                }
            }
        });
        Self {
            jobs,
            done,
            active,
            cache: IndexMap::new(),
            waker,
        }
    }
    fn enqueue(&mut self, key: String, scene: Scene) {
        if self.active.lock().unwrap().insert(key.clone()) {
            let _ = self.jobs.send((key, scene));
            if rune::is_headless()
                && let Ok((id, Some(p))) = self.done.recv()
            {
                self.keep(id, p);
            }
        }
    }
    fn cancel(&self, key: &str) {
        self.active.lock().unwrap().remove(key);
    }
    fn keep(&mut self, id: String, p: Pixels) {
        self.cache.insert(id, p);
        if self.cache.len() > 128 {
            self.cache.shift_remove_index(0);
        }
    }
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok((id, picture)) = self.done.try_recv() {
            if let Some(p) = picture {
                self.keep(id, p);
                changed = true;
            }
        }
        changed
    }
}
fn decode(png: &[u8]) -> Option<Pixels> {
    // Posters have no holes, so premultiplied colors are the plain ones.
    let picture = tiny_skia::Pixmap::decode_png(png).ok()?;
    let (width, height) = (picture.width(), picture.height());
    Some(Pixels::from_rgba(width, height, picture.take()))
}
fn draw(scene: Scene) -> Option<Pixels> {
    let p = &scene.project;
    let mut frame = FrameRender::new()
        .ok()?
        .with_project(p, &scene.files, 0.15, |frames| {
            frames.render(p.duration / 3, false)
        })
        .ok()?;
    for pixel in frame.bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Pixels::from_rgba(frame.width, frame.height, frame.bgra))
}
