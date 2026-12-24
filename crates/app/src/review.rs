//! Temporary preview interaction, separate from the editable project and its history.
use crate::annotation::{self, Annotation, Line, Pen, Point};
use emotion_project::{Files, Project};
use rune::{TextEdit, image::Pixels};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Select,
    Comment,
    Draw,
}
impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Comment => "Comment",
            Self::Draw => "Draw",
        }
    }
}

pub struct Sketch {
    pub note: Annotation,
    pub doc: Arc<Project>,
    pub text: TextEdit,
    pub editing: bool,
    pub undo: Vec<Change>,
    pub redo: Vec<Change>,
}
pub enum Change {
    Added(Line),
    Removed(usize, Line),
    Clear(Vec<Line>),
}
impl Sketch {
    pub fn push(&mut self, change: Change) {
        self.redo.clear();
        self.apply(&change, true);
        self.undo.push(change);
        if self.undo.len() > 128 {
            self.undo.remove(0);
        }
    }
    fn apply(&mut self, change: &Change, forward: bool) {
        let lines = &mut self.note.lines;
        match (change, forward) {
            (Change::Clear(_), true) => lines.clear(),
            (Change::Clear(previous), false) => lines.clone_from(previous),
            (Change::Added(l), true) => lines.push(l.clone()),
            (Change::Added(_), false) => {
                lines.pop();
            }
            (Change::Removed(i, _), true) => {
                lines.remove(*i);
            }
            (Change::Removed(i, l), false) => lines.insert(*i, l.clone()),
        }
    }
    pub fn history(&mut self, redo: bool) {
        if redo && let Some(step) = self.redo.pop() {
            self.apply(&step, true);
            self.undo.push(step);
        }
        if !redo && let Some(step) = self.undo.pop() {
            self.apply(&step, false);
            self.redo.push(step);
        }
    }
}
pub enum Gesture {
    Pan(Point),
    Box(Point, Point, bool),
    Ink(Line),
    Erase,
}
pub enum Leave {
    Go(i64),
    Play,
    Mode(Mode),
    Shuttle(f64),
    Dismiss,
    Show(Box<Annotation>),
    Tab(crate::post::Tab),
}
#[derive(Default)]
pub struct Review {
    pub mode: Mode,
    pub focus: bool,
    pub hidden: bool,
    pub only_open: bool,
    pub pen: Pen,
    pub color: usize,
    pub weight: usize,
    pub gesture: Option<Gesture>,
    pub sketch: Option<Sketch>,
    pub active: Option<Annotation>,
    pub leaving: Option<Leave>,
    pub notice: Option<String>,
    pub speed: usize,
    pub ready: Option<(u64, u32)>,
    pub photos: Photos,
}
impl Review {
    pub fn reset(&mut self) {
        self.active = None;
        self.sketch = None;
        self.leaving = None;
        self.gesture = None;
        self.notice = None;
        self.mode = Mode::Select;
    }
    pub fn rate(&self) -> f64 {
        [1., 0.25, 0.5, 0.75, 1.25, 1.5, 2.][self.speed]
    }
    pub fn can_draw(&self) -> bool {
        self.mode == Mode::Draw && self.sketch.as_ref().is_none_or(|s| !s.editing)
    }
}

struct Job {
    id: String,
    folder: PathBuf,
    capture: Option<(Arc<Project>, Arc<Files>, Annotation)>,
}
impl Job {
    fn run(&self) -> Result<Pixels, String> {
        let path = annotation::reference(&self.folder, &self.id).ok_or("Invalid reference path")?;
        let small = path.with_extension("thumb.png");
        let thumb = if let Some((doc, files, note)) = &self.capture {
            let image = annotation::photograph(doc, files, note)?;
            std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
            save_png(&path, &image)?;
            let thumb = annotation::thumbnail(&image);
            // Losing the small copy is harmless. Older references only have the full image.
            if let Err(error) = save_png(&small, &thumb) {
                tracing::warn!(%error, "no annotation thumbnail");
            }
            thumb
        } else if let Ok(thumb) = read_png(&small, 160) {
            thumb
        } else {
            annotation::thumbnail(&read_png(&path, 1920)?)
        };
        Ok(Pixels::from_rgba(
            thumb.width(),
            thumb.height(),
            thumb.take(),
        ))
    }
}

fn save_png(path: &std::path::Path, image: &tiny_skia::Pixmap) -> Result<(), String> {
    use std::io::Write;
    let bytes = image.encode_png().map_err(|e| e.to_string())?;
    let mut file = std::fs::File::create_new(path).map_err(|e| e.to_string())?;
    file.write_all(&bytes).map_err(|e| e.to_string())
}

fn read_png(path: &std::path::Path, limit: u32) -> Result<tiny_skia::Pixmap, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > 8_000_000 {
        return Err("Invalid annotation image".into());
    }
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    if data.len() < 24
        || data[16..24]
            .as_chunks::<4>()
            .0
            .iter()
            .any(|b| u32::from_be_bytes(*b) > limit)
    {
        return Err("Invalid annotation dimensions".into());
    }
    tiny_skia::Pixmap::decode_png(&data).map_err(|e| e.to_string())
}

type Photo = (String, bool, Result<Pixels, String>);
pub struct Photos {
    send: Option<mpsc::Sender<Job>>,
    done: mpsc::Receiver<Photo>,
    worker: Option<std::thread::JoinHandle<()>>,
    pub cache: HashMap<String, Pixels>,
    pub waiting: usize,
    pub saving: usize,
}
impl Default for Photos {
    fn default() -> Self {
        let (send, jobs) = mpsc::channel::<Job>();
        let (reply, done) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            for job in jobs {
                let result = job.run();
                if reply.send((job.id, job.capture.is_some(), result)).is_err() {
                    break;
                }
            }
        });
        Self {
            send: Some(send),
            done,
            worker: Some(worker),
            cache: HashMap::new(),
            waiting: 0,
            saving: 0,
        }
    }
}
impl Drop for Photos {
    fn drop(&mut self) {
        self.send.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Photos {
    fn submit(&mut self, job: Job) {
        let capture = job.capture.is_some();
        if self.send.as_ref().unwrap().send(job).is_ok() {
            self.waiting += 1;
            self.saving += usize::from(capture);
        }
    }
    pub fn load(&mut self, folder: PathBuf, id: &str) {
        if !self.cache.contains_key(id) {
            self.submit(Job {
                folder,
                id: id.into(),
                capture: None,
            });
        }
    }
    pub fn capture(
        &mut self,
        folder: PathBuf,
        doc: Arc<Project>,
        files: Arc<Files>,
        note: &Annotation,
    ) {
        self.submit(Job {
            folder,
            id: note.id.clone(),
            capture: Some((doc, files, note.clone())),
        });
    }
    pub fn poll(&mut self, notice: &mut Option<String>) -> bool {
        let before = self.waiting;
        while self.waiting > 0 {
            let next = if rune::is_headless() {
                self.done
                    .recv()
                    .map_err(|_| mpsc::TryRecvError::Disconnected)
            } else {
                self.done.try_recv()
            };
            match next {
                Ok((id, writing, result)) => {
                    self.waiting -= 1;
                    self.saving -= usize::from(writing);
                    match result {
                        Ok(pixels) => {
                            self.cache.insert(id, pixels);
                        }
                        Err(error) if writing => {
                            tracing::warn!(%error,"no reference image");
                            *notice = Some("Image unavailable · note saved".into());
                        }
                        Err(_) => {}
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.waiting = 0;
                    self.saving = 0;
                    *notice = Some("Reference worker stopped".into());
                }
            }
        }
        self.waiting != before
    }
}
