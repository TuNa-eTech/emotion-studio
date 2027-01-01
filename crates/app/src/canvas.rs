//! Pointing at the picture: what is selected there, and the drag going on.
//!
//! Like on the timeline, a drag changes nothing until it ends. [`Canvas::edits`] says what it
//! would do, which the preview shows meanwhile.

use std::cell::Cell;

use emotion_project::{Content, Edit, Project, Size, TextStyle};
use emotion_render::ClipBox;
use rune::{Live, LiveText, TextEdit};
use serde::{Deserialize, Serialize};

use crate::timeline::Selection;

/// Space left around the picture, so the handles at its edges can be taken hold of.
const MARGIN: f32 = 12.0;
/// How near an edge has to be to snap, in points.
const SNAP: f32 = 6.0;
/// How far from a corner a press still takes hold of it, in points.
const REACH: f32 = 9.0;
/// The least an element can shrink to, in composition pixels.
const LEAST: f32 = 8.0;

/// What the preview shows besides the picture, saved between runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub detail: Detail,
    pub grid: bool,
    pub safe: Option<Safe>,
    /// Frame counts and times, for work on the app itself.
    pub numbers: bool,
}

/// How large the preview draws. Exports do not depend on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Detail {
    #[default]
    Full,
    Half,
    Quarter,
}

impl Detail {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Full, "Full"),
        (Self::Half, "Half"),
        (Self::Quarter, "Quarter"),
    ];

    pub fn scale(self) -> f64 {
        match self {
            Self::Full => 1.0,
            Self::Half => 0.5,
            Self::Quarter => 0.25,
        }
    }
}

/// Apps that cover the edges of a vertical video with their own buttons and text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Safe {
    TikTok,
    Reels,
    Shorts,
}

impl Safe {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::TikTok, "TikTok"),
        (Self::Reels, "Reels"),
        (Self::Shorts, "Shorts"),
    ];

    /// Pixels to keep free at the top, right, bottom and left of a 1080 x 1920 frame. From what
    /// is reported of the apps' rules for ads, which are stricter than for other videos.
    pub fn margins(self) -> [f32; 4] {
        match self {
            Self::TikTok => [240.0, 120.0, 660.0, 120.0],
            Self::Reels => [269.0, 65.0, 672.0, 65.0],
            Self::Shorts => [288.0, 192.0, 672.0, 48.0],
        }
    }
}

/// Where the picture is on the stage, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fit {
    pub left: f32,
    pub top: f32,
    /// Points per composition pixel.
    pub zoom: f32,
    /// Of the composition.
    pub size: [f32; 2],
}

impl Fit {
    /// The largest picture that fits a stage, in its middle.
    pub fn new(stage: [f32; 2], size: Size, margin: f32) -> Self {
        let size = size.pixels().map(|s| s as f32);
        let room = stage.map(|s| (s - 2.0 * margin).max(1.0));
        let zoom = (room[0] / size[0]).min(room[1] / size[1]);
        Self {
            left: (stage[0] - size[0] * zoom) / 2.0,
            top: (stage[1] - size[1] * zoom) / 2.0,
            zoom,
            size,
        }
    }

    /// The composition pixel under a point of the stage.
    pub fn pixel(&self, x: f32, y: f32) -> [f32; 2] {
        [(x - self.left) / self.zoom, (y - self.top) / self.zoom]
    }

    /// A rectangle of the composition, on the stage.
    pub fn rect(&self, [x, y, width, height]: [f32; 4]) -> [f32; 4] {
        [
            self.left + x * self.zoom,
            self.top + y * self.zoom,
            width * self.zoom,
            height * self.zoom,
        ]
    }
}

/// What a press took hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grip {
    /// The selected elements.
    Body,
    /// A corner of the only selected element: 0 is left or top, 1 right or bottom.
    Corner([usize; 2]),
    /// The left or right side of the only selected text. Its words flow into the box.
    Side(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    grip: Grip,
    from: [f32; 2],
    /// What it moves, as it was at the start.
    boxes: Vec<ClipBox>,
    /// The element a click, as opposed to a drag, leaves selected alone.
    alone: Option<String>,
    moved: bool,
    /// How far the elements go.
    by: [f32; 2],
    /// How much the element grows.
    grow: [f32; 2],
    /// The lines of the frame it snapped to: one that is crossed going right, one going down.
    pub snapped: [Option<f32>; 2],
}

impl Drag {
    /// The corner that follows the pointer.
    fn corner(&self) -> [usize; 2] {
        match self.grip {
            Grip::Corner(corner) => corner,
            Grip::Side(side) => [side, 1],
            Grip::Body => [1, 1],
        }
    }

    /// Where a rectangle goes that the drag moves or stretches.
    fn place(&self, [x, y, width, height]: [f32; 4]) -> [f32; 4] {
        match self.grip {
            Grip::Body => [x + self.by[0], y + self.by[1], width, height],
            Grip::Corner(_) | Grip::Side(_) => {
                let corner = self.corner();
                let [w, h] = [width * self.grow[0], height * self.grow[1]];
                let fixed = opposite([x, y, width, height], corner);
                let start = |axis: usize, size: f32| match corner[axis] {
                    0 => fixed[axis] - size,
                    _ => fixed[axis],
                };
                [start(0, w), start(1, h), w, h]
            }
        }
    }
}

/// The panel with how the selected text is set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Typography {
    /// The style as a slider has it that is not let go yet.
    pub draft: Option<TextStyle>,
    /// The least and the most weight, if the font has more than one.
    pub weights: Option<[u16; 2]>,
    /// The weight without one of its own.
    pub usual: u16,
}

/// Full screen, which the user can also leave with the window's own button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Screen {
    #[default]
    Window,
    /// Asked for, and the window is on its way.
    Asked,
    Full,
}

pub struct Canvas {
    pub look: Look,
    /// Where the clips are in the paused frame, in drawing order.
    pub boxes: Vec<ClipBox>,
    pub drag: Option<Drag>,
    /// The element clicked last, at which pixel, and the frame it was in.
    pointed: Option<(String, [f32; 2], u32)>,
    /// The words being changed: the clip, the field, and the words the preview shows.
    pub writing: Option<(String, TextEdit, String)>,
    /// What the person types about the selected elements, beside them.
    pub asking: Option<TextEdit>,
    /// Whether the colours are open.
    pub palette: bool,
    pub typography: Option<Typography>,
    /// Whether the bar of the selected elements is above them, which is where its panel goes too.
    pub bar_above: Cell<bool>,
    /// The colour being typed.
    pub color: TextEdit,
    /// In a cell because only drawing knows the size.
    fit: Cell<Fit>,
    pub zoom: f32,
    pub pan: [f32; 2],
    stage: Cell<[f32; 2]>,
    screen: Cell<Screen>,
    /// Where the stage is in the window, as `[x, y, width, height]`.
    place: Cell<[f32; 4]>,
    /// The seek bar: how far along it is and how wide.
    along: Cell<[f32; 2]>,
    /// Live, so that playback does not rebuild the view.
    pub thumb: Live<[f32; 2]>,
    pub clock: LiveText,
}

impl Canvas {
    pub fn new(look: Look) -> Self {
        Self {
            look,
            boxes: Vec::new(),
            drag: None,
            pointed: None,
            writing: None,
            asking: None,
            palette: false,
            typography: None,
            bar_above: Cell::default(),
            color: TextEdit::default(),
            fit: Cell::default(),
            zoom: 1.,
            pan: [0.; 2],
            stage: Cell::default(),
            screen: Cell::default(),
            place: Cell::default(),
            along: Cell::default(),
            thumb: Live::new([0.0, 0.0]),
            clock: LiveText::new(timecode(0, 1)),
        }
    }

    /// Forgets what belongs to the document that was open.
    pub fn leave(&mut self) {
        self.reset_view();
        self.boxes.clear();
        (self.drag, self.writing, self.palette) = (None, None, false);
        (self.pointed, self.asking, self.typography) = (None, None, None);
    }

    /// Called as the stage is drawn, with the size it has.
    pub fn measure_below(&self, stage: [f32; 2], size: Size, tools: f32) -> Fit {
        let margin = if self.is_full() { 0.0 } else { MARGIN };
        let mut fit = Fit::new(stage, size, margin);
        let inset = if fit.top < tools { tools } else { 0. };
        self.stage.set([stage[0], stage[1] - inset]);
        if inset > 0. {
            fit = Fit::new([stage[0], stage[1] - inset], size, margin);
        }
        fit.zoom *= self.zoom;
        let offset = self.clamp_pan(self.pan, fit);
        fit.left = (stage[0] - fit.size[0] * fit.zoom) / 2. + offset[0];
        fit.top = (stage[1] + inset - fit.size[1] * fit.zoom) / 2. + offset[1];
        self.fit.set(fit);
        fit
    }

    pub fn fit(&self) -> Fit {
        self.fit.get()
    }
    pub fn reset_view(&mut self) {
        self.zoom = 1.;
        self.pan = [0.; 2];
    }
    fn clamp_pan(&self, pan: [f32; 2], fit: Fit) -> [f32; 2] {
        let stage = self.stage.get();
        std::array::from_fn(|i| {
            let limit = ((fit.size[i] * fit.zoom - stage[i]) * 0.5 + MARGIN).max(0.);
            pan[i].clamp(-limit, limit)
        })
    }
    pub fn slide(&mut self, delta: [f32; 2]) {
        let fit = self.fit();
        let old = self.clamp_pan(self.pan, fit);
        self.pan = self.clamp_pan([old[0] + delta[0], old[1] + delta[1]], fit);
    }
    pub fn zoom_at(&mut self, zoom: f32, anchor: Option<[f32; 2]>) {
        let mut fit = self.fit();
        let old = self.clamp_pan(self.pan, fit);
        // Draw can reserve a strip above the image. Zoom around its actual centre.
        let center = [
            fit.left + fit.zoom * fit.size[0] * 0.5 - old[0],
            fit.top + fit.zoom * fit.size[1] * 0.5 - old[1],
        ];
        let at = anchor.unwrap_or(center);
        let scale = zoom.clamp(1., 8.) / self.zoom;
        self.zoom *= scale;
        fit.zoom *= scale;
        self.pan = self.clamp_pan(
            std::array::from_fn(|i| old[i] * scale + (at[i] - center[i]) * (1. - scale)),
            fit,
        );
        if self.zoom <= 1.001 {
            self.reset_view();
        }
    }

    /// Called as the window is drawn.
    pub fn set_place(&self, place: [f32; 4]) {
        self.place.set(place);
    }

    /// Whether a point of the window is over the stage.
    pub fn is_over(&self, [x, y]: [f32; 2]) -> bool {
        let [left, top, width, height] = self.place.get();
        (left..left + width).contains(&x) && (top..top + height).contains(&y)
    }

    // The seek bar

    pub fn measure_bar(&self, width: f32) {
        let [at, _] = self.along.get();
        self.along.set([at, width]);
        self.thumb.snap([at * width, 0.0]);
    }

    pub fn set_playhead(&self, frame: u32, project: &Project) {
        let last = project.duration.saturating_sub(1).max(1);
        let [_, width] = self.along.get();
        let at = frame as f32 / last as f32;
        self.along.set([at, width]);
        self.thumb.snap([at * width, 0.0]);
        self.clock.set(timecode(frame, project.fps));
    }

    /// The frame at a point of the bar.
    pub fn frame_at(&self, x: f32, project: &Project) -> i64 {
        let [_, width] = self.along.get();
        let last = project.duration.saturating_sub(1) as f32;
        (x / width.max(1.0) * last).round() as i64
    }

    // Full screen

    /// Turns full screen on or off and returns what the window has to do.
    pub fn toggle_full(&self) -> bool {
        let on = self.screen.get() == Screen::Window;
        self.screen.set(match on {
            // A snapshot has no window that could answer.
            true if rune::is_headless() => Screen::Full,
            true => Screen::Asked,
            false => Screen::Window,
        });
        on
    }

    /// Called as the window is drawn, with what it is.
    pub fn see_window(&self, full: bool) {
        match self.screen.get() {
            Screen::Asked if full => self.screen.set(Screen::Full),
            Screen::Full if !full && !rune::is_headless() => self.screen.set(Screen::Window),
            _ => {}
        }
    }

    /// Whether only the preview shows.
    pub fn is_full(&self) -> bool {
        self.screen.get() == Screen::Full
    }

    // Pointing

    pub fn find(&self, clip: &str) -> Option<[f32; 4]> {
        self.boxes.iter().find(|b| b.clip == clip).map(|b| b.rect)
    }

    /// Where the selected elements are, with the drag going on.
    pub fn outlines<'a>(
        &'a self,
        selected: &'a Selection,
    ) -> impl Iterator<Item = (&'a str, [f32; 4])> {
        self.boxes
            .iter()
            .filter(|b| selected.contains(&b.clip))
            .map(|b| {
                let drag = self.drag.as_ref().filter(|d| d.moved);
                let held = drag.and_then(|d| {
                    let start = d.boxes.iter().find(|s| s.clip == b.clip)?;
                    Some(d.place(start.rect))
                });
                (b.clip.as_str(), held.unwrap_or(b.rect))
            })
    }

    /// The element on top at a pixel. Those on locked tracks are passed through, so that a
    /// background can be put out of the way.
    pub fn element_at(&self, at: [f32; 2], project: &Project) -> Option<&str> {
        let boxes = self.boxes.iter().rev();
        let mut hit = boxes.filter(|b| self.covers(b, at, project));
        hit.next().map(|b| b.clip.as_str())
    }

    fn covers(&self, found: &ClipBox, at: [f32; 2], project: &Project) -> bool {
        // Small things are easier to hit when some space around them counts.
        let slack = 3.0 / self.fit.get().zoom.max(0.001);
        let [x, y, width, height] = found.rect;
        let Some(clip) = project.clip(&found.clip) else {
            return false;
        };
        if project.is_locked(&clip.track) {
            return false;
        }
        match clip.content {
            Content::Glow { .. } => {
                let across = (at[0] - x) / width.max(1.0) - 0.5;
                let down = (at[1] - y) / height.max(1.0) - 0.5;
                across.hypot(down) <= 0.5
            }
            _ => {
                (x - slack..=x + width + slack).contains(&at[0])
                    && (y - slack..=y + height + slack).contains(&at[1])
            }
        }
    }

    /// What surrounds all selected elements that show.
    pub fn around(&self, selected: &Selection) -> Option<[f32; 4]> {
        let outlines = self.outlines(selected);
        let boxes = outlines.map(|(clip, rect)| ClipBox {
            clip: clip.into(),
            rect,
        });
        union(&boxes.collect::<Vec<_>>())
    }

    /// Remembers what is at a point of the stage, for what the person says about it.
    pub fn point_at(&mut self, x: f32, y: f32, frame: u32, project: &Project) {
        let at = self.fit.get().pixel(x, y);
        let top = self.element_at(at, project).map(String::from);
        self.pointed = top.map(|clip| (clip, at, frame));
    }

    /// Where a clip was clicked, if it was the last and still is in that place.
    pub fn clicked(&self, clip: &str, frame: u32) -> Option<[f32; 2]> {
        let (pointed, at, when) = self.pointed.as_ref()?;
        let [x, y, width, height] = self.find(clip)?;
        let inside = (x..=x + width).contains(&at[0]) && (y..=y + height).contains(&at[1]);
        (pointed == clip && *when == frame && inside).then_some(*at)
    }

    /// The element whose corners can be dragged.
    pub fn stretchable(&self, selected: &Selection, project: &Project) -> Option<&ClipBox> {
        let id = selected.first().filter(|_| selected.len() == 1)?;
        let free = !project.is_locked(&project.clip(id)?.track);
        self.boxes.iter().find(|b| free && b.clip == *id)
    }

    pub fn on_handle(&self, x: f32, y: f32, selected: &Selection, project: &Project) -> bool {
        self.stretchable(selected, project)
            .is_some_and(|b| self.grip_at(b, x, y, project).is_some())
    }

    /// The handle of the selected element at a point of the stage.
    fn grip_at(&self, found: &ClipBox, x: f32, y: f32, project: &Project) -> Option<Grip> {
        let rect = self.fit().rect(found.rect);
        let corner = corner_at(rect, x, y).map(Grip::Corner);
        let text = || project.clip(&found.clip)?.content.style();
        corner.or_else(|| text().and_then(|_| side_at(rect, x, y)).map(Grip::Side))
    }

    /// Takes hold of what is at a point of the stage. `add` keeps what was selected before.
    pub fn press(
        &mut self,
        x: f32,
        y: f32,
        add: bool,
        selected: &mut Selection,
        project: &Project,
    ) {
        let fit = self.fit.get();
        let at = fit.pixel(x, y);
        let drag = |grip, boxes, alone| Drag {
            grip,
            from: at,
            boxes,
            alone,
            moved: false,
            by: [0.0; 2],
            grow: [1.0; 2],
            snapped: [None; 2],
        };
        if let Some(found) = self.stretchable(selected, project)
            && let Some(grip) = self.grip_at(found, x, y, project)
        {
            self.drag = Some(drag(grip, vec![found.clone()], None));
            return;
        }
        let top = self.element_at(at, project).map(String::from);
        // A drag that starts on a selected element moves it, even from below another one.
        let held = self
            .boxes
            .iter()
            .any(|b| selected.contains(&b.clip) && self.covers(b, at, project));
        match &top {
            Some(top) if add => {
                if !selected.shift_remove(top) {
                    selected.insert(top.clone());
                }
            }
            Some(top) if !held => *selected = [top.clone()].into(),
            None if !add => selected.clear(),
            _ => {}
        }
        let moves = |b: &&ClipBox| {
            let clip = project.clip(&b.clip);
            selected.contains(&b.clip) && clip.is_some_and(|c| !project.is_locked(&c.track))
        };
        let boxes: Vec<ClipBox> = self.boxes.iter().filter(moves).cloned().collect();
        let takes = top.as_ref().is_some_and(|top| selected.contains(top)) || held;
        self.drag = takes.then(|| drag(Grip::Body, boxes, top.filter(|_| !add)));
    }

    /// Follows the pointer. `snaps` draws edges and middles to those of the frame; `even` keeps
    /// the proportions of what could lose them.
    pub fn drag_to(&mut self, x: f32, y: f32, snaps: bool, even: bool, project: &Project) {
        let fit = self.fit.get();
        let at = fit.pixel(x, y);
        let Some(drag) = &mut self.drag else {
            return;
        };
        drag.moved = true;
        self.pointed = None;
        let by = [at[0] - drag.from[0], at[1] - drag.from[1]];
        let near = if snaps { SNAP / fit.zoom } else { 0.0 };
        drag.snapped = [None; 2];
        match drag.grip {
            Grip::Body => {
                let Some(around) = union(&drag.boxes) else {
                    return;
                };
                for axis in [0, 1] {
                    let (start, size) = (around[axis], around[axis + 2]);
                    let edges = [start, start + size / 2.0, start + size];
                    let moved = edges.map(|edge| edge + by[axis]);
                    let (more, line) = snap(&moved, fit.size[axis], near);
                    drag.snapped[axis] = line;
                    // Whole pixels, unless something in between is what it snapped to.
                    drag.by[axis] = match line {
                        Some(_) => by[axis] + more,
                        None => by[axis].round(),
                    };
                }
            }
            Grip::Corner(_) | Grip::Side(_) => {
                let corner = drag.corner();
                let Some(found) = drag.boxes.first() else {
                    return;
                };
                let size = [found.rect[2].max(1.0), found.rect[3].max(1.0)];
                let fixed = opposite(found.rect, corner);
                let least = size.map(|s| LEAST.min(s) / s);
                let start = [0, 1].map(|i| found.rect[i] + size[i] * corner[i] as f32);
                // From the corner that stays to the one that moves.
                let out = [0, 1].map(|i| start[i] - fixed[i]);
                let clip = project.clip(&found.clip);
                let corners = matches!(drag.grip, Grip::Corner(_));
                if corners && (even || clip.is_some_and(|c| c.content.keeps_proportions())) {
                    // How far the pointer went along the diagonal.
                    let along = (by[0] * out[0] + by[1] * out[1])
                        / (out[0] * out[0] + out[1] * out[1]).max(1.0);
                    drag.grow = [(1.0 + along).max(least[0].max(least[1])); 2];
                } else {
                    // A side goes across only.
                    let axes = if matches!(drag.grip, Grip::Side(_)) {
                        1
                    } else {
                        2
                    };
                    for axis in 0..axes {
                        let to = start[axis] + by[axis];
                        let (more, line) = snap(&[to], fit.size[axis], near);
                        let grow = (to + more - fixed[axis]) / out[axis];
                        drag.grow[axis] = grow.max(least[axis]);
                        drag.snapped[axis] = line.filter(|_| grow > least[axis]);
                    }
                }
            }
        }
    }

    /// What the drag would do to the document at the frame shown.
    pub fn edits(&self, frame: u32, project: &Project) -> Vec<Edit> {
        let Some(drag) = self.drag.as_ref().filter(|d| d.moved) else {
            return Vec::new();
        };
        let change = |found: &ClipBox| {
            let clip = project.clip(&found.clip)?;
            let mut content = clip.content.clone();
            match drag.grip {
                Grip::Body => content.shift(drag.by),
                Grip::Corner(corner) => {
                    // The content does not know about the clip's motion.
                    let offset = clip.offset_at(frame);
                    let fixed = opposite(found.rect, corner);
                    let fixed = [fixed[0] - offset[0], fixed[1] - offset[1]];
                    content.stretch(fixed, drag.grow);
                }
                Grip::Side(_) => {
                    let left = drag.place(found.rect)[0] - clip.offset_at(frame)[0];
                    content.set_box(left, left + found.rect[2] * drag.grow[0]);
                }
            }
            let clip = found.clip.clone();
            Some(Edit::SetContent { clip, content })
        };
        drag.boxes.iter().filter_map(change).collect()
    }

    /// Ends the drag and says how to name its step. Ask for [`Self::edits`] first.
    pub fn release(&mut self, selected: &mut Selection) -> &'static str {
        let Some(drag) = self.drag.take() else {
            return "";
        };
        if !drag.moved {
            if let Some(alone) = drag.alone {
                *selected = [alone].into();
            }
            return "";
        }
        // Until the new frame is drawn, the outlines stay where the drag left them.
        for found in &mut self.boxes {
            if let Some(start) = drag.boxes.iter().find(|b| b.clip == found.clip) {
                found.rect = drag.place(start.rect);
            }
        }
        match drag.grip {
            Grip::Body => "Move element",
            Grip::Corner(_) => "Resize element",
            Grip::Side(_) => "Change text width",
        }
    }
}

pub fn timecode(frame: u32, fps: u32) -> String {
    format!("{}:{:02}", minutes(frame, fps), frame % fps.max(1))
}

/// `mm:ss`.
pub fn minutes(frame: u32, fps: u32) -> String {
    let seconds = frame / fps.max(1);
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// The corner across from one.
fn opposite([x, y, width, height]: [f32; 4], corner: [usize; 2]) -> [f32; 2] {
    [
        x + width * (1 - corner[0]) as f32,
        y + height * (1 - corner[1]) as f32,
    ]
}

/// The left or right side of a rectangle within reach of a point, as far as corners leave room.
fn side_at([left, top, width, height]: [f32; 4], x: f32, y: f32) -> Option<usize> {
    let middle = (top..=top + height).contains(&y);
    let sides = [1, 0].into_iter().filter(|_| middle);
    let mut near = sides.filter(|side| (x - left - width * *side as f32).abs() <= REACH);
    near.next()
}

/// The corner of a rectangle within reach of a point.
fn corner_at([left, top, width, height]: [f32; 4], x: f32, y: f32) -> Option<[usize; 2]> {
    let corners = [[1, 1], [0, 0], [1, 0], [0, 1]];
    corners.into_iter().find(|[right, down]| {
        let across = x - (left + width * *right as f32);
        let along = y - (top + height * *down as f32);
        across.abs() <= REACH && along.abs() <= REACH
    })
}

fn union(boxes: &[ClipBox]) -> Option<[f32; 4]> {
    let mut rects = boxes.iter().map(|b| b.rect);
    let first = rects.next()?;
    Some(rects.fold(first, |a, b| {
        let (left, top) = (a[0].min(b[0]), a[1].min(b[1]));
        let right = (a[0] + a[2]).max(b[0] + b[2]);
        let bottom = (a[1] + a[3]).max(b[1] + b[3]);
        [left, top, right - left, bottom - top]
    }))
}

/// How much further the nearest of `edges` has to go to reach an edge or the middle of the
/// frame, and that line.
fn snap(edges: &[f32], size: f32, near: f32) -> (f32, Option<f32>) {
    let lines = [size / 2.0, 0.0, size];
    let pairs = edges
        .iter()
        .flat_map(|edge| lines.map(|line| (line - edge, line)));
    let best = pairs
        .filter(|(by, _)| by.abs() < near)
        .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
    best.map_or((0.0, None), |(by, line)| (by, Some(line)))
}

#[cfg(test)]
mod tests {
    use emotion_project::{Clip, Track};

    use super::*;

    const FRAME: u32 = 10;

    /// A glow under a rectangle under a title, at one point per pixel.
    fn scene() -> (Canvas, Project) {
        let clip = |id: &str, content: Content| Clip {
            id: id.into(),
            track: "track-1".into(),
            label: id.into(),
            start: 0,
            duration: 100,
            content,
            motion: [[40.0, 0.0]; 2],
            fade: [0, 0],
        };
        let fill = || String::from("#fff");
        let mut project = Project::new("test");
        project.clips = vec![
            clip(
                "glow",
                Content::Glow {
                    x: 960.0,
                    y: 540.0,
                    radius: 500.0,
                    color: fill(),
                },
            ),
            clip(
                "rect",
                Content::Rect {
                    x: 200.0,
                    y: 200.0,
                    width: 400.0,
                    height: 200.0,
                    radius: 0.0,
                    fill: fill(),
                },
            ),
            clip(
                "text",
                Content::Text {
                    style: Default::default(),
                    font: None,
                    x: 400.0,
                    y: 320.0,
                    size: 50.0,
                    fill: fill(),
                    text: "Hi".into(),
                },
            ),
        ];
        let found = |clip: &str, rect| ClipBox {
            clip: clip.into(),
            rect,
        };
        let mut canvas = Canvas::new(Look::default());
        canvas.boxes = vec![
            found("glow", [500.0, 40.0, 1000.0, 1000.0]),
            found("rect", [240.0, 200.0, 400.0, 200.0]),
            found("text", [390.0, 280.0, 100.0, 50.0]),
        ];
        canvas.fit.set(Fit {
            zoom: 1.0,
            size: [1920.0, 1080.0],
            ..Fit::default()
        });
        (canvas, project)
    }

    fn ids<const N: usize>(ids: [&str; N]) -> Selection {
        ids.into_iter().map(String::from).collect()
    }

    /// Applies the edits and returns what became of a clip.
    fn after(canvas: &Canvas, project: &Project, clip: &str) -> Content {
        let mut project = project.clone();
        for edit in canvas.edits(FRAME, &project.clone()) {
            project.apply(edit).unwrap();
        }
        project.clip(clip).unwrap().content.clone()
    }

    #[test]
    fn the_picture_fills_the_stage_at_every_ratio() {
        for size in Size::ALL {
            let fit = Fit::new([400.0, 300.0], size, 10.0);
            let [width, height] = fit.size.map(|s| s * fit.zoom);
            assert!(width <= 380.01 && height <= 280.01);
            assert!((width - 380.0).abs() < 0.01 || (height - 280.0).abs() < 0.01);
            let middle = fit.pixel(200.0, 150.0);
            assert!((middle[0] - fit.size[0] / 2.0).abs() < 0.01);
            assert!((middle[1] - fit.size[1] / 2.0).abs() < 0.01);
        }
    }

    #[test]
    fn elements_keep_the_order_they_were_selected_in() {
        let (mut canvas, project) = scene();
        let mut selected = Selection::new();
        for (x, y) in [(400.0, 300.0), (300.0, 220.0), (1000.0, 500.0)] {
            canvas.press(x, y, true, &mut selected, &project);
            canvas.release(&mut selected);
        }
        assert!(selected.iter().eq(["text", "rect", "glow"]));
        // Taking out the first leaves the others in order.
        canvas.press(400.0, 300.0, true, &mut selected, &project);
        assert!(selected.iter().eq(["rect", "glow"]));
    }

    #[test]
    fn a_press_that_is_let_go_at_once_only_selects() {
        let (mut canvas, project) = scene();
        let mut selected = ids(["text", "rect"]);
        canvas.press(400.0, 300.0, false, &mut selected, &project);
        canvas.release(&mut selected);
        assert_eq!(selected, ids(["text"]));
        assert!(canvas.drag.is_none());
        assert!(canvas.edits(FRAME, &project).is_empty());
    }

    #[test]
    fn the_clicked_point_is_kept_until_things_move() {
        let (mut canvas, project) = scene();
        let mut selected = Selection::new();
        canvas.point_at(400.0, 300.0, FRAME, &project);
        assert_eq!(canvas.clicked("text", FRAME), Some([400.0, 300.0]));
        assert_eq!(canvas.clicked("rect", FRAME), None);
        assert_eq!(canvas.clicked("text", FRAME + 1), None);
        canvas.press(400.0, 300.0, false, &mut selected, &project);
        canvas.drag_to(450.0, 300.0, false, false, &project);
        assert_eq!(canvas.clicked("text", FRAME), None);
    }

    #[test]
    fn a_click_selects_what_is_on_top() {
        let (mut canvas, project) = scene();
        let mut selected = Selection::new();
        let mut click = |x, y, add| {
            canvas.press(x, y, add, &mut selected, &project);
            canvas.release(&mut selected);
            selected.clone()
        };
        assert_eq!(click(400.0, 300.0, false), ids(["text"]));
        assert_eq!(click(300.0, 220.0, false), ids(["rect"]));
        // Below the title again: a click goes to the top even inside the selected rectangle.
        assert_eq!(click(400.0, 300.0, false), ids(["text"]));
        assert_eq!(click(300.0, 220.0, true), ids(["rect", "text"]));
        assert_eq!(click(300.0, 220.0, true), ids(["text"]));
        assert_eq!(click(1000.0, 500.0, false), ids(["glow"]));
        // Inside the glow's box, outside its circle.
        assert_eq!(click(1490.0, 50.0, false), ids([]));
    }

    #[test]
    fn locked_elements_are_passed_through() {
        let (mut canvas, mut project) = scene();
        project.tracks.push(Track {
            id: "top".into(),
            locked: true,
            ..Track::default()
        });
        project.clips[2].track = "top".into();
        let mut selected = Selection::new();
        canvas.press(400.0, 300.0, false, &mut selected, &project);
        assert_eq!(selected, ids(["rect"]));
        // Selected on the timeline, it still does not move.
        let mut selected = ids(["text"]);
        assert_eq!(canvas.stretchable(&selected, &project), None);
        canvas.press(400.0, 300.0, true, &mut selected, &project);
        canvas.drag_to(500.0, 300.0, false, false, &project);
        assert_eq!(after(&canvas, &project, "text"), project.clips[2].content);
    }

    #[test]
    fn a_drag_moves_the_whole_selection_even_from_below() {
        let (mut canvas, project) = scene();
        let mut selected = ids(["rect", "glow"]);
        // The title is on top here, but the selected rectangle is held.
        canvas.press(400.0, 300.0, false, &mut selected, &project);
        canvas.drag_to(430.4, 290.0, false, false, &project);
        assert_eq!(selected, ids(["rect", "glow"]));
        assert_eq!(canvas.edits(FRAME, &project).len(), 2);
        let Content::Rect { x, y, .. } = after(&canvas, &project, "rect") else {
            unreachable!()
        };
        assert_eq!([x, y], [230.0, 190.0]);
        assert_eq!(canvas.release(&mut selected), "Move element");
        assert_eq!(canvas.find("rect"), Some([270.0, 190.0, 400.0, 200.0]));
    }

    #[test]
    fn moving_snaps_to_the_middle_of_the_frame() {
        let (mut canvas, project) = scene();
        let mut selected = ids(["text"]);
        canvas.press(400.0, 300.0, false, &mut selected, &project);
        // Its middle is at 440; 516 would bring it to 956.
        canvas.drag_to(916.0, 300.0, true, false, &project);
        assert_eq!(canvas.drag.as_ref().unwrap().snapped, [Some(960.0), None]);
        let Content::Text { x, .. } = after(&canvas, &project, "text") else {
            unreachable!()
        };
        assert_eq!(x, 920.0);
        canvas.drag_to(916.0, 300.0, false, false, &project);
        assert_eq!(canvas.drag.as_ref().unwrap().snapped, [None, None]);
    }

    #[test]
    fn a_corner_stretches_away_from_the_opposite_one() {
        let (mut canvas, project) = scene();
        let mut selected = ids(["rect"]);
        // The top left corner, 100 to the left and 50 up.
        canvas.press(242.0, 201.0, false, &mut selected, &project);
        canvas.drag_to(142.0, 151.0, false, false, &project);
        let Content::Rect {
            x,
            y,
            width,
            height,
            ..
        } = after(&canvas, &project, "rect")
        else {
            unreachable!()
        };
        assert_eq!([x, y, width, height], [100.0, 150.0, 500.0, 250.0]);
        let outline = canvas.outlines(&selected).next().unwrap().1;
        assert_eq!(outline, [140.0, 150.0, 500.0, 250.0]);
        // Past the opposite corner it stops at the least size.
        canvas.drag_to(2000.0, 2000.0, false, false, &project);
        let Content::Rect { width, height, .. } = after(&canvas, &project, "rect") else {
            unreachable!()
        };
        assert_eq!([width, height], [LEAST, LEAST]);
    }

    #[test]
    fn text_grows_evenly() {
        let (mut canvas, project) = scene();
        let mut selected = ids(["text"]);
        canvas.press(490.0, 330.0, false, &mut selected, &project);
        canvas.drag_to(590.0, 380.0, true, false, &project);
        assert_eq!(
            after(&canvas, &project, "text").font_size(),
            Some(100.0),
            "twice the diagonal"
        );
        let outline = canvas.outlines(&selected).next().unwrap().1;
        assert_eq!(outline, [390.0, 280.0, 200.0, 100.0]);
    }

    #[test]
    fn a_side_of_text_gives_it_a_width() {
        let (mut canvas, project) = scene();
        let mut selected = ids(["text"]);
        // The middle of the right side. The left one stays, and the size does too.
        canvas.press(490.0, 305.0, false, &mut selected, &project);
        canvas.drag_to(590.0, 350.0, false, true, &project);
        let outline = canvas.outlines(&selected).next().unwrap().1;
        assert_eq!(outline, [390.0, 280.0, 200.0, 50.0]);
        let wide = after(&canvas, &project, "text");
        assert_eq!(wide.font_size(), Some(50.0));
        assert_eq!(wide.style().unwrap().width, Some(200.0));
        let Content::Text { x, .. } = wide else {
            unreachable!()
        };
        // The box is 40 to the right of where the document has it, as it moves.
        assert_eq!(x, 450.0);
        assert_eq!(canvas.release(&mut selected), "Change text width");

        // A rectangle has no such handle: this takes hold of all of it.
        let mut selected = ids(["rect"]);
        canvas.press(640.0, 300.0, false, &mut selected, &project);
        canvas.drag_to(650.0, 300.0, false, false, &project);
        assert_eq!(canvas.release(&mut selected), "Move element");
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;
    #[test]
    fn zoom_anchor_and_pixel_round_trip_at_all_ratios() {
        let mut canvas = Canvas::new(Look::default());
        for size in Size::ALL {
            for stage in [[200., 138.], [422., 212.], [516., 437.], [785., 566.]] {
                canvas.reset_view();
                let fit = canvas.measure_below(stage, size, 0.);
                let at = stage.map(|v| v * 0.5 + 3.);
                let pixel = fit.pixel(at[0], at[1]);
                canvas.zoom_at(4., Some(at));
                let zoomed = canvas.measure_below(stage, size, 0.);
                let [x, y] = zoomed.pixel(at[0], at[1]);
                assert!((pixel[0] - x).abs() < 1. && (pixel[1] - y).abs() < 1.);
                canvas.slide([120., -75.]);
                let fit = canvas.measure_below(stage, size, 0.);
                let [x, y, ..] = fit.rect([pixel[0], pixel[1], 20., 30.]);
                let [u, v] = fit.pixel(x, y);
                assert!((pixel[0] - u).abs() < 1. && (pixel[1] - v).abs() < 1.);
                canvas.reset_view();
                let fit = canvas.measure_below(stage, size, 44.);
                assert!(fit.top >= 43.99);
                let at = [
                    fit.left + fit.size[0] * fit.zoom * 0.5,
                    fit.top + fit.size[1] * fit.zoom * 0.5,
                ];
                canvas.zoom_at(2., Some(at));
                let zoom = canvas.measure_below(stage, size, 44.);
                let [px, py] = zoom.pixel(at[0], at[1]);
                assert!((px - fit.size[0] * 0.5).abs() < 1. && (py - fit.size[1] * 0.5).abs() < 1.);
            }
        }
        assert_eq!(timecode(75, 30), "00:02:15");
    }
}
