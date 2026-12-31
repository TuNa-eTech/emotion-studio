//! Review geometry lives in video coordinates. It never becomes project content.
use crate::request::Pick;
use emotion_project::{Files, Project};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tiny_skia::{IntSize, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

pub type Point = [f32; 2];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pen {
    #[default]
    Pencil,
    Arrow,
    Box,
    Oval,
    Erase,
}
impl Pen {
    pub const ALL: [Self; 5] = [
        Self::Pencil,
        Self::Arrow,
        Self::Box,
        Self::Oval,
        Self::Erase,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Pencil => "Pen",
            Self::Arrow => "Arrow",
            Self::Box => "Rectangle",
            Self::Oval => "Ellipse",
            Self::Erase => "Eraser",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub pen: Pen,
    pub color: u32,
    pub weight: f32,
    pub points: Vec<Point>,
}
pub const COLORS: [u32; 6] = [0xff536c, 0x43efca, 0xffcc45, 0x469cff, 0xffffff, 0x161616];

pub fn scale([x, y]: Point, size: Point) -> Point {
    [x * size[0], y * size[1]]
}
pub fn distance(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t =
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(0.0001)).clamp(0., 1.);
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}
impl Line {
    pub fn extend(&mut self, p: Point, size: Point) {
        if self.pen == Pen::Pencil {
            let [x, y] = scale(*self.points.last().unwrap(), size);
            let [u, v] = scale(p, size);
            if (u - x).hypot(v - y) < 1.5 {
                return;
            }
            if self.points.len() >= 2048 {
                self.points = self.points.iter().copied().step_by(2).collect();
            }
            self.points.push(p);
        } else if self.points.len() == 1 {
            self.points.push(p)
        } else {
            self.points[1] = p;
        }
    }
    pub fn width(&self, size: Point) -> f32 {
        (self.weight * size[0].min(size[1]) / 540.).clamp(1., 64.)
    }
    /// The on-screen overlay and agent image share this geometry.
    pub fn path(&self, size: Point) -> Vec<Point> {
        let Some(first) = self.points.first() else {
            return vec![];
        };
        let a = scale(*first, size);
        let [x, y] = a;
        let b = scale(*self.points.last().unwrap(), size);
        let [u, v] = b;
        if a == b && self.points.len() < 3 {
            return vec![a, [x + 0.5, y + 0.5]];
        }
        match self.pen {
            Pen::Pencil => self
                .points
                .iter()
                .take(2048)
                .map(|p| scale(*p, size))
                .collect(),
            Pen::Box => vec![a, [u, y], b, [x, v], a],
            Pen::Oval => (0..=64)
                .map(|i| {
                    let (s, c) = (i as f32 * std::f32::consts::TAU / 64.).sin_cos();
                    [(x + u + (u - x) * c) * 0.5, (y + v + (v - y) * s) * 0.5]
                })
                .collect(),
            Pen::Arrow => {
                let len = ((u - x).hypot(v - y) * 0.45).min(self.width(size) * 5.5);
                let head = |a: f32| {
                    let (s, c) = ((v - y).atan2(u - x) + a).sin_cos();
                    [u - c * len, v - s * len]
                };
                vec![a, b, head(0.52), b, head(-0.52)]
            }
            Pen::Erase => vec![],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    #[serde(default = "version")]
    pub version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<crate::timeline_refs::Reference>,
    pub id: String,
    pub number: u32,
    pub label: String,
    pub text: String,
    pub frame: u32,
    pub range: Option<std::ops::Range<u32>>,
    pub fps: u32,
    pub size: [u32; 2],
    pub at: Point,
    pub picks: Vec<Pick>,
    pub lines: Vec<Line>,
    pub stamp: u64,
    pub resolved: bool,
}
pub const fn version() -> u8 {
    1
}
pub fn stamp(p: &Project, frame: u32) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.size.pixels().hash(&mut h);
    p.background.hash(&mut h);
    for t in &p.tracks {
        t.id.hash(&mut h);
        t.hidden.hash(&mut h);
        for c in p
            .clips
            .iter()
            .filter(|c| c.track == t.id && (c.start..c.end()).contains(&frame))
        {
            if let Ok(data) = serde_json::to_vec(c) {
                data.hash(&mut h);
            }
        }
    }
    h.finish()
}
impl Annotation {
    pub fn has_path(&self) -> bool {
        self.timeline.as_ref().is_some_and(|t| !t.path.is_empty())
    }
    pub fn applies(&self, frame: u32) -> bool {
        self.range
            .as_ref()
            .map_or(self.frame == frame, |r| r.contains(&frame))
    }
    pub fn changed(&self, p: &Project) -> bool {
        self.frame >= p.duration
            || self.size != p.size.pixels()
            || self.fps != p.fps
            || self.stamp != stamp(p, self.frame)
    }
    pub fn title(&self) -> String {
        if let Some(reference) = &self.timeline {
            return format!("#{} · {}", self.number, reference.label);
        }
        format!(
            "#{} · {} · {}",
            self.number,
            crate::canvas::timecode(self.frame, self.fps),
            self.label
        )
    }
    pub fn describe(&self, p: &Project, native: bool) -> String {
        use std::fmt::Write;
        let mut info = format!(
            "{} at frame {} ({} fps, {} × {} px). Note {}.",
            self.title(),
            self.frame,
            self.fps,
            self.size[0],
            self.size[1],
            serde_json::to_string(&self.text).unwrap_or_default()
        );
        let dims = self.size.map(|v| v as f32);
        let pixel = |at| scale(at, dims).map(|n| n.round() as i32);
        if let Some(t) = &self.timeline {
            let _ = write!(info, " {}", t.describe(p));
        } else {
            let _ = write!(info, " Anchor {:?}.", pixel(self.at));
        }
        if let Some(r) = &self.range {
            let _ = write!(info, " Applies to frames [{}, {}).", r.start, r.end);
        }
        for (i, pick) in self.picks.iter().enumerate() {
            let _ = write!(info, " Layer {} is {}.", i + 1, pick.described(p));
            if p.clip(&pick.clip).is_none()
                && let Some(rect) = pick.rect
            {
                let _ = write!(
                    info,
                    " Original bounds {:?}, clicked at {:?}.",
                    rect, pick.at
                );
            }
        }
        for line in self.lines.iter().take(64) {
            let (Some(start), Some(end)) = (line.points.first(), line.points.last()) else {
                continue;
            };
            let (mut lo, mut hi) = (pixel(*start), pixel(*start));
            for pt in &line.points {
                let at = pixel(*pt);
                for i in 0..2 {
                    lo[i] = lo[i].min(at[i]);
                    hi[i] = hi[i].max(at[i]);
                }
            }
            let _ = write!(
                info,
                " {} #{:06x} from {:?} to {:?}, bounds {:?}–{:?}.",
                line.pen.label(),
                line.color,
                pixel(*start),
                pixel(*end),
                lo,
                hi
            );
        }
        if self.changed(p) {
            info.push_str(" The frame has changed. Check the current project before editing.");
        }
        if native {
            info.push_str(" Marks are instructions only.");
        } else if valid_id(&self.id) {
            let _ = write!(
                info,
                " View the marked reference with `studio annotation {}`. Marks are instructions only.",
                self.id
            );
        }
        info
    }
}
pub fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())
}
pub fn reference(folder: &Path, id: &str) -> Option<PathBuf> {
    if !valid_id(id) {
        return None;
    }
    let dir = folder.join(".annotations");
    let file = dir.join(format!("{id}.png"));
    (!dir.is_symlink() && !file.is_symlink()).then_some(file)
}
fn paint(color: u32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8((color >> 16) as u8, (color >> 8) as u8, color as u8, 255);
    p
}
fn outline(img: &mut Pixmap, path: &[Point], color: u32, width: f32) {
    let Some(start) = path.first() else {
        return;
    };
    let mut p = PathBuilder::new();
    p.move_to(start[0], start[1]);
    for [x, y] in &path[1..] {
        p.line_to(*x, *y);
    }
    let stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    if let Some(p) = p.finish() {
        img.stroke_path(&p, &paint(color), &stroke, Transform::identity(), None);
    }
}

pub fn photograph(
    doc: &Arc<Project>,
    files: &Arc<Files>,
    note: &Annotation,
) -> Result<Pixmap, String> {
    let mut frame = emotion_render::FrameRender::new()
        .map_err(|e| e.to_string())?
        .with_project(doc, files, 0.5, |draw| draw.render(note.frame, true))
        .map_err(|e| e.to_string())?;
    for pixel in frame.bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let size = IntSize::from_wh(frame.width, frame.height).ok_or("Empty preview")?;
    let mut image = Pixmap::from_vec(frame.bgra, size).ok_or("Invalid preview")?;
    let dims = [frame.width as f32, frame.height as f32];
    for pick in &note.picks {
        if let Some(rect) = pick.rect {
            let [x, y, w, h] = rect.map(|n| n * 0.5);
            outline(
                &mut image,
                &[[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]],
                0x43efca,
                2.,
            );
        }
    }
    for l in &note.lines {
        outline(&mut image, &l.path(dims), l.color, l.width(dims));
    }
    if note.timeline.is_some() {
        return Ok(image);
    }
    let [x, y] = scale(note.at, dims);
    for (radius, color) in [(10., 0x171b26), (7., 0x43efca)] {
        if let Some(dot) = PathBuilder::from_circle(x, y, radius) {
            image.fill_path(
                &dot,
                &paint(color),
                tiny_skia::FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
    Ok(image)
}
pub fn thumbnail(image: &Pixmap) -> Pixmap {
    let scale = 160. / image.width().max(image.height()) as f32;
    let (w, h) = (
        (image.width() as f32 * scale).round().max(1.) as u32,
        (image.height() as f32 * scale).round().max(1.) as u32,
    );
    let mut thumb = Pixmap::new(w, h).unwrap();
    thumb.draw_pixmap(
        0,
        0,
        image.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        Transform::from_scale(scale, scale),
        None,
    );
    thumb
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{Chats, Item};
    use crate::request::{Attachment, Message, Request};
    use crate::review::{Change, Sketch};
    use emotion_project::{Asset, Clip, Media, Size};
    use emotion_render::{Export, FrameRender, Quality};

    fn arrow() -> Line {
        Line {
            pen: Pen::Arrow,
            color: COLORS[0],
            weight: 4.,
            points: vec![[0.25, 0.5], [0.75, 0.5]],
        }
    }

    fn note(doc: &Project) -> Annotation {
        Annotation {
            timeline: None,
            version: version(),
            id: format!("{:032x}", 135),
            number: 3,
            label: "Drawing".into(),
            text: "Move the title".into(),
            frame: 75,
            range: Some(72..90),
            fps: doc.fps,
            size: doc.size.pixels(),
            at: [0.25, 0.5],
            picks: vec![Pick::new(
                doc.clip("title").unwrap(),
                Some([200., 300., 700., 120.]),
                Some([480., 540.]),
            )],
            lines: vec![arrow()],
            stamp: stamp(doc, 75),
            resolved: false,
        }
    }

    #[test]
    fn gesture_history_is_independent_and_clear_is_reversible() {
        let doc = Arc::new(Project::demo());
        let mut sk = Sketch {
            note: note(&doc),
            doc,
            text: Default::default(),
            editing: false,
            undo: vec![],
            redo: vec![],
        };
        let rect = Line {
            pen: Pen::Box,
            ..arrow()
        };
        sk.push(Change::Added(rect.clone()));
        sk.push(Change::Removed(0, arrow()));
        sk.push(Change::Clear(sk.note.lines.clone()));
        assert!(sk.note.lines.is_empty());
        sk.history(false);
        assert_eq!(sk.note.lines, vec![rect.clone()]);
        sk.history(false);
        assert_eq!(sk.note.lines, vec![arrow(), rect.clone()]);
        sk.history(true);
        sk.push(Change::Added(arrow()));
        assert!(sk.redo.is_empty());
        assert_eq!(sk.note.lines, vec![rect, arrow()]);
        assert_eq!(*sk.doc, Project::demo());
    }

    #[test]
    fn drawing_geometry_and_eraser_use_the_same_image_coordinates() {
        let dims = [800., 600.];
        let mut line = arrow();
        line.extend([0.8, 0.7], dims);
        assert_eq!(line.path(dims)[1], [640., 420.]);
        assert_eq!(line.points.len(), 2);
        assert!(distance([420., 360.], [200., 300.], [640., 420.]) < 0.01);
        assert!(distance([660., 420.], [200., 300.], [640., 420.]) > 19.);
        line.pen = Pen::Box;
        assert_eq!(
            line.path(dims),
            [
                [200., 300.],
                [640., 300.],
                [640., 420.],
                [200., 420.],
                [200., 300.]
            ]
        );
        line.pen = Pen::Oval;
        assert_eq!(line.path(dims).len(), 65);
        line.pen = Pen::Pencil;
        for i in 0..10000 {
            line.extend([(i % 500) as f32 / 500., 0.35], dims);
        }
        assert!(line.points.len() <= 2048);
    }

    #[test]
    fn a_sent_card_and_its_prompt_survive_edits_deletion_and_chat_switching() {
        let mut project = Project::demo();
        let mark = note(&project);
        assert!(mark.applies(72) && mark.applies(89) && !mark.applies(90));
        assert!(!mark.changed(&project));
        project
            .tracks
            .iter_mut()
            .find(|t| t.id == "titles")
            .unwrap()
            .hidden = true;
        assert!(mark.changed(&project));
        let mut chats = Chats::default();
        let item = Attachment::Mark(Box::new(mark.clone()));
        let request = Request {
            generation: None,
            frame: 132,
            words: "Use this reference".into(),
            attachments: vec![
                item.clone(),
                Attachment::Asset {
                    id: "video".into(),
                    name: "abc.mp4".into(),
                },
                Attachment::Preset {
                    id: "preset".into(),
                    name: "Intro".into(),
                    layers: vec![],
                    background: true,
                },
            ],
            picks: vec![],
        };
        let message = Message(vec![request.clone()]);
        let current = chats.now_mut();
        current.items.push(Item::You(message.clone()));
        current.draft.push(item);
        current.waiting.push(request);
        current.marks.push(mark);
        current.marks[0].resolved = true;
        current.marks[0].text = "Changed".into();
        chats.start();
        assert!(chats.now().draft.is_empty() && chats.now().waiting.is_empty());
        let mut saved = Chats::read(Some(serde_json::to_vec(&chats).unwrap()));
        assert_eq!(saved, chats);
        saved.open(0);
        let Item::You(original) = &saved.now().items[0] else {
            panic!()
        };
        assert_eq!(*original, message);
        project.clips.retain(|c| c.id != "title");
        let text = original.prompt(&project, None);
        for expected in [
            "frame 75",
            "Move the title",
            "from [480, 540] to [1440, 540]",
            "[72, 90)",
            "deleted",
            "Original bounds",
            "studio annotation",
            "abc.mp4",
            "Intro",
            "frame has changed",
        ] {
            assert!(text.contains(expected), "{text}");
        }
        assert!(!text.contains("Changed"));
    }

    #[test]
    fn older_chat_moves_pending_requests_into_the_original_conversation() {
        let json =
            br#"{"all":[{"items":[],"sessions":{}}],"open":0,"waiting":[{"words":"before"}]}"#;
        let mut chats = Chats::read(Some(json.to_vec()));
        assert_eq!(chats.now().waiting[0].words, "before");
        chats.start();
        assert!(chats.now().waiting.is_empty());
        chats.open(0);
        assert_eq!(chats.now().waiting.len(), 1);
    }

    #[test]
    fn references_cannot_traverse_outside_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let id = "a".repeat(32);
        for invalid in ["", "../project", "123", &"g".repeat(32), &"1".repeat(33)] {
            assert!(reference(dir.path(), invalid).is_none());
        }
        assert!(reference(dir.path(), &id).is_some());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path(), dir.path().join(".annotations")).unwrap();
            assert!(reference(dir.path(), &id).is_none());
        }
    }

    // Decode two independently exported short reels. Only the marked PNG is allowed
    // to contain the stroke, even when it runs right across the centre of the image.
    #[test]
    fn a_review_png_does_not_change_the_movie_or_the_project() {
        let _encoder = crate::test_encoder();
        let tmp = tempfile::tempdir().unwrap();
        let files = Arc::new(Files {
            assets: tmp.path().into(),
            cache: tmp.path().join("cache"),
        });
        let mut mark = note(&Project::demo());
        mark.frame = 1;
        mark.range = None;
        mark.picks.clear();
        for size in Size::ALL {
            let doc = Arc::new(Project {
                size,
                fps: 5,
                duration: 3,
                background: "#152334".into(),
                ..Project::new("Review")
            });
            mark.size = size.pixels();
            let json = serde_json::to_vec(&*doc).unwrap();
            let movie = |file: &str| {
                let output = files.assets.join(file);
                let how = Export {
                    scale: 0.2,
                    quality: Quality::Best,
                };
                emotion_render::export(&doc, &files, how, &output, &Arc::default()).unwrap();
                let [width, height] = size.pixels().map(|n| n / 5);
                let a = Asset {
                    id: "file".into(),
                    name: file.into(),
                    file: file.into(),
                    media: Media::Video {
                        width,
                        height,
                        turn: 0,
                        frames: 3,
                        sound: false,
                    },
                };
                let mut decoded = Project {
                    size,
                    fps: 5,
                    duration: 3,
                    ..Project::new("Decode")
                };
                decoded.clips.push(Clip {
                    id: "clip".into(),
                    track: "track-1".into(),
                    label: "movie".into(),
                    content: a.content(size.pixels()).unwrap(),
                    start: 0,
                    duration: 3,
                    motion: [[0.; 2]; 2],
                    fade: [0; 2],
                });
                decoded.assets.push(a);
                FrameRender::new()
                    .unwrap()
                    .with_project(&Arc::new(decoded), &files, 0.2, |frames| {
                        frames.render(1, true)
                    })
                    .unwrap()
                    .bgra
            };
            let before = movie(&format!("{size:?}-a.mp4"));
            let marked = photograph(&doc, &files, &mark).unwrap();
            let center = marked
                .pixel(marked.width() / 2, marked.height() / 2)
                .unwrap();
            assert_eq!(center.red(), 255);
            assert_eq!(center.green(), 0x53);
            let after = movie(&format!("{size:?}-b.mp4"));
            assert!(before == after, "decoded video changed for {size:?}");
            assert!(after.as_chunks::<4>().0.iter().all(|pixel| pixel[2] < 100));
            assert_eq!(serde_json::to_vec(&*doc).unwrap(), json);
        }
    }
}
