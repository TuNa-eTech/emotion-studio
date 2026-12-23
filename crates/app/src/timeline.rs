//! What the timeline shows of a project: zoom, scroll, selection, and the drag going on.
//!
//! The clips are the project's own. A drag changes nothing until it ends: it only says where the
//! clips would go ([`Drag::placed`]), and [`Timeline::release`] returns the edits.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::ops::Range;

use emotion_project::{Clip, Content, Edit, Gesture, Placement, Project, Spot};
use indexmap::IndexSet;
use rune::{Live, LiveText, TextEdit};
use rune_kit::timeline::{RulerTick, compute_ruler_ticks, zoom_around_x};
use serde::{Deserialize, Serialize};

/// The ids of the selected clips, in the order they were selected: the chat numbers them.
pub type Selection = IndexSet<String>;

/// Height of a track.
pub const TRACK: f32 = 50.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Density {
    #[default]
    Standard,
    Compact,
    Tall,
}

impl Density {
    pub fn next(self) -> Self {
        match self {
            Self::Standard => Self::Compact,
            Self::Compact => Self::Tall,
            Self::Tall => Self::Standard,
        }
    }
    pub fn points(self, short: bool) -> f32 {
        match self {
            Self::Compact => 36.,
            Self::Tall => 72.,
            Self::Standard if short => 46.,
            Self::Standard => TRACK,
        }
    }
}

/// Points per frame, from hours on screen to single frames.
pub const ZOOM: Range<f64> = 0.02..40.0;

/// How near an edge has to be to snap, in points.
const SNAP: f64 = 8.0;
/// Width of the part of a clip that trims it.
const HANDLE: f32 = 7.0;
/// Space left beside the clips when everything is in view.
const MARGIN: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Cut,
    Ink,
}

/// Switches the user sets, saved between runs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Switches {
    pub density: Density,
    pub snapping: bool,
    /// Trimming and deleting also move the clips behind.
    pub ripple: bool,
}

impl Default for Switches {
    fn default() -> Self {
        Self {
            density: Density::Standard,
            snapping: true,
            ripple: false,
        }
    }
}

/// The part of the project on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Camera {
    /// Points per frame. 0 until the first draw, which then fits everything.
    pub zoom: f64,
    /// The frame at the left edge.
    pub left: f64,
    /// Points scrolled down.
    pub top: f32,
    /// Of the area with the clips.
    pub size: [f32; 2],
    /// Where that area is in the window.
    pub origin: [f32; 2],
    pub row: f32,
    end: u32,
    rows: usize,
}

impl Camera {
    pub fn x(&self, frame: u32) -> f32 {
        ((f64::from(frame) - self.left) * self.zoom) as f32
    }

    pub fn frame(&self, x: f32) -> f64 {
        self.left + f64::from(x) / self.zoom
    }

    /// Top of a row, counted from the top.
    pub fn y(&self, row: usize) -> f32 {
        row as f32 * self.row - self.top
    }

    fn fit(&mut self, frames: Range<u32>) {
        let length = f64::from(frames.end.saturating_sub(frames.start).max(1));
        let width = f64::from((self.size[0] - MARGIN).max(1.0));
        self.zoom = (width / length).clamp(ZOOM.start, ZOOM.end);
        let spare = f64::from(self.size[0]) / self.zoom - length;
        // From the start there is nothing to show on the left.
        self.left = match frames.start {
            0 => 0.0,
            start => f64::from(start) - spare / 2.0,
        };
    }

    /// Keeps at least half the view filled, and one row past the last track for its button.
    fn clamp(&mut self) {
        let width = f64::from(self.size[0]) / self.zoom;
        let last = (f64::from(self.end) - width / 2.0).max(0.0);
        self.left = self.left.clamp(0.0, last);
        let height = (self.rows + 1) as f32 * self.row;
        self.top = self.top.clamp(0.0, (height - self.size[1]).max(0.0));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Start,
    Body,
    End,
}

/// First contiguous space with room for the requested source.
pub fn next_gap(project: &Project, track: &str, mut at: u32, length: u32) -> u32 {
    let mut ranges: Vec<_> = project.on_track(track).map(|c| c.start..c.end()).collect();
    ranges.sort_unstable_by_key(|r| r.start);
    for r in ranges {
        if r.start >= at.saturating_add(length) {
            break;
        }
        at = at.max(r.end);
    }
    at
}

/// Where something new would go.
#[derive(Clone, Debug, PartialEq)]
pub struct Landing {
    pub spot: Spot,
    pub warning: Option<&'static str>,
    pub start: u32,
    pub duration: u32,
    /// The frame an edge snapped to.
    pub snapped: Option<u32>,
}

/// What a press took hold of.
#[derive(Clone, Debug, PartialEq)]
enum Grip {
    Clip {
        id: String,
        part: Part,
        /// A click, as opposed to a drag, leaves only this clip selected.
        alone: Option<Vec<String>>,
    },
    /// Empty space: draws a frame around clips, added to those selected before.
    Nothing { before: Selection },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    original: Selection,
    grip: Grip,
    /// Where it started: frame, and points from the top of the first row.
    from: [f64; 2],
    to: [f64; 2],
    /// False while the pointer stays within a click's reach.
    moved: bool,
    /// Where the clips would go.
    pub placed: BTreeMap<String, Placement>,
    /// The frame an edge snapped to.
    pub snapped: Option<u32>,
}

impl Drag {
    pub fn feedback(&self, c: Camera, p: &Project) -> Option<(f32, i64, bool)> {
        let Grip::Clip { id, part, .. } = &self.grip else {
            return None;
        };
        if !self.moved {
            return None;
        }
        let clip = p.clip(id)?;
        let x = ((self.to[0] - c.left) * c.zoom) as f32;
        let Some(to) = self.placed.get(id) else {
            return Some((x, 0, p.is_locked(&clip.track) || self.to != self.from));
        };
        let delta = if *part == Part::End {
            i64::from(to.duration) - i64::from(clip.duration)
        } else if *part == Part::Start {
            i64::from(clip.duration) - i64::from(to.duration)
        } else {
            i64::from(to.start) - i64::from(clip.start)
        };
        Some((x, delta, false))
    }

    /// The selection frame: frames across, points down.
    pub fn marquee(&self) -> Option<[Range<f64>; 2]> {
        let span = |axis: usize| {
            let (a, b) = (self.from[axis], self.to[axis]);
            a.min(b)..a.max(b)
        };
        let drawn = self.moved && matches!(self.grip, Grip::Nothing { .. });
        drawn.then(|| [span(0), span(1)])
    }
}

pub struct RulerDrag {
    pub before: Option<Range<u32>>,
    pub at: u32,
    pub part: Part,
}

impl RulerDrag {
    pub fn range(&self, frame: u32, end: u32) -> Range<u32> {
        let f = frame.min(end.saturating_sub(1));
        match (&self.before, self.part) {
            (Some(r), Part::Start) => f.min(r.end - 1)..r.end,
            (Some(r), Part::End) => r.start..frame.clamp(r.start + 1, end),
            _ => self.at.min(f)..self.at.max(f) + 1,
        }
    }
}

pub struct Timeline {
    pub ink: Vec<crate::timeline_refs::Point>,
    pub clipboard: Vec<Clip>,
    pub copied_groups: Vec<Vec<String>>,
    pub reordering: Option<(String, usize)>,
    pub hover: Option<f32>,
    pub ruler_drag: Option<RulerDrag>,
    pub browsing: Cell<bool>,

    /// In a cell because only drawing knows the size.
    camera: Cell<Camera>,
    fps: u32,
    playhead: u32,
    /// The playhead's place, live so that playback does not rebuild the view.
    pub playhead_at: Live<[f32; 2]>,
    pub clock: LiveText,
    pub selected: Selection,
    pub tool: Tool,
    pub switches: Switches,
    /// What playback loops over.
    pub region: Option<Range<u32>>,
    pub drag: Option<Drag>,
    /// The track whose name is being edited.
    pub renaming: Option<(String, TextEdit)>,
}

impl Timeline {
    pub fn new(fps: u32, switches: Switches) -> Self {
        Self {
            camera: Cell::new(Camera {
                row: switches.density.points(false),
                ..Camera::default()
            }),
            ink: Vec::new(),
            clipboard: Vec::new(),
            copied_groups: vec![],
            reordering: None,
            hover: None,
            ruler_drag: None,
            browsing: Cell::new(false),
            fps,
            playhead: 0,
            playhead_at: Live::new([0.0, 0.0]),
            clock: LiveText::new(timecode(0, fps)),
            selected: Selection::new(),
            tool: Tool::Select,
            switches,
            region: None,
            drag: None,
            renaming: None,
        }
    }

    pub fn set_density(&self, short: bool) {
        let row = self.switches.density.points(short);
        if self.camera().row != row {
            self.look(|c| {
                c.top *= row / c.row;
                c.row = row;
            });
        }
    }
    // The camera

    pub fn camera(&self) -> Camera {
        self.camera.get()
    }

    /// Called as the view is drawn, with the size it has.
    pub fn measure(&self, origin: [f32; 2], size: [f32; 2], project: &Project) -> Camera {
        self.look(|c| {
            (c.origin, c.size) = (origin, size);
            (c.end, c.rows) = (project.duration, project.tracks.len());
            if c.zoom == 0.0 {
                c.fit(0..project.duration);
            }
        })
    }

    fn look(&self, change: impl FnOnce(&mut Camera)) -> Camera {
        let mut camera = self.camera.get();
        change(&mut camera);
        // Before the first draw there is no size to keep to.
        if camera.zoom > 0.0 {
            camera.clamp();
            self.playhead_at.snap([camera.x(self.playhead), 0.0]);
        }
        self.camera.set(camera);
        camera
    }

    /// Moves the content by points.
    pub fn pan(&self, dx: f32, dy: f32) {
        if dx != 0. {
            self.browsing.set(true);
        }
        self.look(|c| {
            c.left -= f64::from(dx) / c.zoom;
            c.top -= dy;
        });
    }

    /// Zooms and keeps the frame at `x` where it is.
    pub fn zoom(&self, factor: f64, x: f32) {
        self.look(|c| {
            (c.left, c.zoom) = zoom_around_x(c.left, c.zoom, factor, x, ZOOM.start, ZOOM.end);
        });
    }

    /// Zooms around the playhead, or around the middle when it is out of view.
    pub fn zoom_by(&self, factor: f64) {
        let camera = self.camera();
        let x = camera.x(self.playhead);
        let seen = (0.0..=camera.size[0]).contains(&x);
        self.zoom(factor, if seen { x } else { camera.size[0] / 2.0 });
    }

    pub fn zoom_to_fit(&self) {
        self.look(|c| c.fit(0..c.end));
    }

    /// Zooms to the selected clips, or to everything when none is selected.
    pub fn zoom_to_selection(&self, project: &Project) {
        match self.region.clone().or_else(|| self.selection_span(project)) {
            Some(span) => drop(self.look(|c| c.fit(span))),
            None => self.zoom_to_fit(),
        }
    }

    /// Scrolls to the first row, where new tracks come.
    pub fn show_top(&self) {
        self.look(|c| c.top = 0.0);
    }

    /// Scrolls up or down to the track of the selected clip that is lowest.
    pub fn show_selected(&self, project: &Project) {
        let rows = project.tracks.len();
        let tracks = self.selected_clips(project);
        let rows = tracks.filter_map(|c| Some(rows - 1 - project.track_index(&c.track)?));
        if let Some(row) = rows.max() {
            self.look(|c| {
                c.rows = project.tracks.len();
                let (top, height) = (row as f32 * c.row, c.size[1]);
                c.top = c.top.min(top).max(top + c.row - height);
            });
        }
    }

    pub fn members(project: &Project, id: &str) -> Vec<String> {
        project
            .groups
            .iter()
            .find(|g| g.iter().any(|m| m == id))
            .cloned()
            .unwrap_or_else(|| vec![id.into()])
    }

    pub fn selection_span(&self, project: &Project) -> Option<Range<u32>> {
        let clips = || self.selected_clips(project);
        let start = clips().map(|c| c.start).min()?;
        Some(start..clips().map(Clip::end).max()?)
    }

    pub fn selected_clips<'a>(&'a self, project: &'a Project) -> impl Iterator<Item = &'a Clip> {
        let selected = |c: &&Clip| self.selected.contains(&c.id);
        project.clips.iter().filter(selected)
    }

    pub fn ticks(&self) -> Vec<RulerTick> {
        let c = self.camera();
        compute_ruler_ticks(c.left, c.zoom, c.size[0], f64::from(self.fps))
    }

    // The playhead

    pub fn playhead(&self) -> u32 {
        self.playhead
    }

    pub fn set_playhead(&mut self, frame: u32) {
        self.playhead = frame;
        self.clock.set(timecode(frame, self.fps));
        let camera = self.camera();
        if camera.zoom > 0.0 {
            self.playhead_at.snap([camera.x(frame), 0.0]);
        }
    }

    /// Turns the page when the playhead has left the view. Returns whether it did.
    pub fn follow(&self, backwards: bool) -> bool {
        let camera = self.camera();
        let (x, width) = (camera.x(self.playhead), camera.size[0]);
        if camera.zoom == 0.0 || (0.0..=width).contains(&x) {
            return false;
        }
        let margin = width * if backwards { 0.9 } else { 0.1 };
        self.look(|c| c.left = f64::from(self.playhead) - f64::from(margin) / c.zoom);
        self.camera() != camera
    }

    // Pointing

    /// The track at `y`, as its index in the project. Rows run the other way.
    pub fn track_at(&self, y: f32, project: &Project) -> Option<usize> {
        let row = ((y + self.camera().top) / self.camera().row).floor();
        let rows = project.tracks.len();
        (row >= 0.0 && (row as usize) < rows).then(|| rows - 1 - row as usize)
    }

    /// The clip at a point. Of clips that overlap it is the last, which is drawn on top.
    pub fn clip_at<'a>(&self, x: f32, y: f32, project: &'a Project) -> Option<(&'a Clip, Part)> {
        let camera = self.camera();
        let track = &project.tracks[self.track_at(y, project)?].id;
        let under = |c: &&Clip| {
            c.track == *track
                && camera.x(c.start) <= x
                && x < camera.x(c.end()).max(x_min(c, &camera))
        };
        let clip = project.clips.iter().rev().find(under)?;
        let (left, right) = (camera.x(clip.start), camera.x(clip.end()));
        let handle = handle(right - left);
        let part = match x {
            x if x < left + handle => Part::Start,
            x if x >= right - handle => Part::End,
            _ => Part::Body,
        };
        Some((clip, part))
    }

    /// Says that the clips are not in view, so nothing can be dropped on them.
    pub fn fold(&self) {
        self.look(|c| c.origin = [f32::INFINITY; 2]);
    }

    /// Where `length` frames go when they are let go of at a point of the window. `free` turns
    /// snapping off. Away from the free tracks it is wherever there is room for `content`.
    pub fn land(
        &self,
        [x, y]: [f32; 2],
        length: u32,
        free: bool,
        content: Option<&Content>,
        project: &Project,
    ) -> Option<Landing> {
        let camera = self.camera();
        let (x, y) = (x - camera.origin[0], y - camera.origin[1]);
        let [width, height] = camera.size;
        if camera.zoom == 0.0 || !(0.0..width).contains(&x) || !(0.0..height).contains(&y) {
            return None;
        }
        let at = camera.frame(x).max(0.0);
        let clips = project.clips.iter().flat_map(|c| [c.start, c.end()]);
        let targets: Vec<u32> = [0, self.playhead]
            .into_iter()
            .chain(clips)
            .chain(self.region.iter().flat_map(|r| [r.start, r.end]))
            .collect();
        let snapped = match self.switches.snapping && !free {
            true => snap(&[0, length], &targets, at, SNAP / camera.zoom),
            false => None,
        };
        let snapped = snapped.filter(|(start, _)| *start >= 0);
        let track = self.track_at(y, project).map(|i| &project.tracks[i]);
        let start = snapped.map_or(at.round() as u32, |(start, _)| start as u32);
        let room = || match content {
            Some(content) => project.spot(content, start..start.saturating_add(length)),
            None => Spot::New(project.tracks.len()),
        };
        let warning = match track {
            Some(t) if t.locked => Some("Locked · free track"),
            Some(t)
                if content.is_some()
                    && project
                        .on_track(&t.id)
                        .any(|c| c.start < start.saturating_add(length) && start < c.end()) =>
            {
                Some("Occupied · free track")
            }
            _ => None,
        };
        let track = track.filter(|_| warning.is_none());
        Some(Landing {
            warning,
            spot: track.map_or_else(room, |t| Spot::On(t.id.clone())),
            start,
            duration: length,
            snapped: snapped.map(|(_, target)| target),
        })
    }

    /// Takes hold of what is at a point. `add` keeps the clips selected before.
    pub fn press(&mut self, x: f32, y: f32, add: bool, project: &Project) {
        let original = self.selected.clone();
        let at = self.content_point(x, y);
        let grip = match self.clip_at(x, y, project) {
            Some((clip, part)) => {
                let id = clip.id.clone();
                let group = Self::members(project, &id);
                let was = group.iter().all(|i| self.selected.contains(i));
                if add && was {
                    for member in &group {
                        self.selected.shift_remove(member);
                    }
                } else if !was {
                    if !add {
                        self.selected.clear();
                    }
                    self.selected.extend(group.clone());
                }
                let alone = (!add).then_some(group);
                Grip::Clip { id, part, alone }
            }
            None => {
                if !add {
                    self.selected.clear();
                }
                let before = self.selected.clone();
                Grip::Nothing { before }
            }
        };
        self.drag = Some(Drag {
            grip,
            original,
            from: at,
            to: at,
            moved: false,
            placed: BTreeMap::new(),
            snapped: None,
        });
    }

    /// Follows the pointer. `free` turns snapping off.
    pub fn drag_to(&mut self, x: f32, y: f32, free: bool, project: &Project) {
        let to = self.content_point(x, y);
        let (camera, snaps) = (self.camera(), self.switches.snapping && !free);
        let Some(drag) = &mut self.drag else {
            return;
        };
        (drag.to, drag.moved) = (to, true);
        let by = to[0] - drag.from[0];
        let (id, part) = match &drag.grip {
            Grip::Clip { id, part, .. } => (id.clone(), *part),
            Grip::Nothing { before } => {
                self.selected = before.clone();
                let framed = framed(drag, project, camera.row);
                for id in framed {
                    self.selected.extend(Self::members(project, &id));
                }
                return;
            }
        };
        if !self.selected.contains(&id) {
            return;
        }
        let ripple = self.switches.ripple;
        let gesture = |by: i64| match part {
            Part::Start => Gesture::TrimStart {
                clip: id.clone(),
                by,
                ripple,
            },
            Part::End => Gesture::TrimEnd {
                clip: id.clone(),
                by,
                ripple,
            },
            Part::Body => Gesture::Move {
                clips: self.selected.iter().cloned().collect(),
                by,
                up: rows_between(drag.to[1], drag.from[1], project.tracks.len(), camera.row),
            },
        };
        let target = match snaps {
            true => {
                let (edges, targets) = snapping(
                    project,
                    &self.selected,
                    (&id, part),
                    ripple,
                    self.playhead,
                    self.region.as_ref(),
                );
                snap(&edges, &targets, by, SNAP / camera.zoom)
            }
            false => None,
        };
        drag.placed = project.place(&gesture(target.map_or(by.round() as i64, |(by, _)| by)));
        if part == Part::Body
            && rows_between(drag.to[1], drag.from[1], project.tracks.len(), camera.row) != 0
            && drag
                .placed
                .iter()
                .any(|(id, to)| project.clip(id).is_some_and(|c| c.track == to.track))
        {
            drag.placed.clear();
        }
        // The start of the video can stop a clip before it gets to the target.
        let reached = |at: &u32| {
            let mut placed = drag.placed.values();
            placed.any(|p| p.start == *at || p.start + p.duration == *at)
        };
        drag.snapped = target.map(|(_, at)| at).filter(reached);
    }

    /// Ends the drag. The edits put the clips where they were last drawn.
    pub fn release(&mut self) -> (&'static str, Vec<Edit>) {
        let Some(drag) = self.drag.take() else {
            return ("", Vec::new());
        };
        let label = match &drag.grip {
            Grip::Clip { alone, .. } if !drag.moved => {
                if let Some(members) = alone {
                    self.selected = members.iter().cloned().collect();
                }
                ""
            }
            Grip::Clip { part, .. } if *part == Part::Body => "Move clip",
            _ => "Trim clip",
        };
        (label, Project::placing(drag.placed).collect())
    }

    pub fn cancel_drag(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.selected = drag.original;
        }
    }

    /// Adapts to a changed document: clips may be gone and the video shorter.
    pub fn changed(&mut self, project: &Project) {
        self.selected
            .retain(|id| project.clips.iter().any(|c| c.id == *id));
        self.look(|c| (c.end, c.rows) = (project.duration, project.tracks.len()));
    }

    fn content_point(&self, x: f32, y: f32) -> [f64; 2] {
        let camera = self.camera();
        [camera.frame(x), f64::from(y + camera.top)]
    }
}

/// Very short clips stay wide enough to see and to hit.
pub const NARROWEST: f32 = 3.0;

fn x_min(clip: &Clip, camera: &Camera) -> f32 {
    camera.x(clip.start) + NARROWEST
}

/// Width of a clip's trim handles. The middle always stays free.
pub fn handle(width: f32) -> f32 {
    HANDLE.min(width / 4.0)
}

/// `mm:ss:ff`.
pub fn timecode(frame: u32, fps: u32) -> String {
    let seconds = frame / fps;
    format!("{:02}:{:02}:{:02}", seconds / 60, seconds % 60, frame % fps)
}

/// Clips the selection frame touches.
fn framed(drag: &Drag, project: &Project, height: f32) -> Vec<String> {
    let Some([frames, down]) = drag.marquee() else {
        return Vec::new();
    };
    let row = |track: &str| {
        let index = project.track_index(track)?;
        let top = (project.tracks.len() - 1 - index) as f64 * f64::from(height);
        Some(top..top + f64::from(height))
    };
    let touches = |clip: &&Clip| {
        f64::from(clip.start) < frames.end
            && f64::from(clip.end()) > frames.start
            && row(&clip.track).is_some_and(|row| row.start < down.end && row.end > down.start)
    };
    let clips = project.clips.iter().filter(touches);
    clips.map(|c| c.id.clone()).collect()
}

/// How many tracks up it is from one height to another. Past the last row counts as the last.
fn rows_between(to: f64, from: f64, rows: usize, height: f32) -> i64 {
    let row = |y: f64| ((y / f64::from(height)).floor() as i64).clamp(0, rows.max(1) as i64 - 1);
    row(from) - row(to)
}

/// The edges a drag moves, and the frames they may snap to.
fn snapping(
    project: &Project,
    selected: &Selection,
    (id, part): (&str, Part),
    ripple: bool,
    playhead: u32,
    region: Option<&Range<u32>>,
) -> (Vec<u32>, Vec<u32>) {
    let Some(clip) = project.clip(id) else {
        return Default::default();
    };
    let moves = |c: &Clip| match part {
        Part::Body => selected.contains(&c.id) && !project.is_locked(&c.track),
        _ => c.id == id || (ripple && c.track == clip.track && c.start >= clip.end()),
    };
    let edges = match part {
        // With ripple the start stays where it is.
        Part::Start if ripple => Vec::new(),
        Part::Start => vec![clip.start],
        Part::End => vec![clip.end()],
        Part::Body => {
            let moved = project.clips.iter().filter(|c| moves(c));
            moved.flat_map(|c| [c.start, c.end()]).collect()
        }
    };
    let others = project.clips.iter().filter(|c| !moves(c));
    let targets = [0, playhead]
        .into_iter()
        .chain(region.into_iter().flat_map(|r| [r.start, r.end]))
        .chain(others.flat_map(|c| [c.start, c.end()]));
    (edges, targets.collect())
}

/// The whole frames to move by so that the nearest edge lands on a target, and that target.
fn snap(edges: &[u32], targets: &[u32], by: f64, reach: f64) -> Option<(i64, u32)> {
    let pairs = edges
        .iter()
        .flat_map(|edge| targets.iter().map(move |target| (*edge, *target)));
    let distance = |(edge, target): &(u32, u32)| (f64::from(*edge) + by - f64::from(*target)).abs();
    let (edge, target) = pairs.min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
    (distance(&(edge, target)) <= reach).then_some((i64::from(target) - i64::from(edge), target))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The demo at 2 points a frame, 400 points wide. Rows: overlay, titles, shapes, background.
    fn demo() -> (Timeline, Project) {
        let project = Project::demo();
        let timeline = Timeline::new(30, Switches::default());
        timeline.measure([0.0; 2], [400.0, 300.0], &project);
        timeline.look(|c| (c.zoom, c.left) = (2.0, 0.0));
        (timeline, project)
    }

    #[test]
    fn every_density_uses_the_same_geometry_for_drawing_hit_testing_and_marquee() {
        let (mut t, p) = demo();
        t.measure([0.; 2], [400., 84.], &p);
        for density in [Density::Standard, Density::Compact, Density::Tall] {
            t.switches.density = density;
            t.set_density(false);
            t.look(|c| c.top = c.row);
            let y = t.camera().y(1) + 6.;
            assert_eq!(t.clip_at(120., y, &p).unwrap().0.id, "title");
            t.press(2., y, false, &p);
            t.drag_to(115., y + 2., true, &p);
            assert!(t.selected.contains("title"));
            t.cancel_drag();
            assert!(t.selected.is_empty());
        }
    }
    #[test]
    fn ruler_reverses_handles_clamp_and_end_excludes_the_next_frame() {
        let mut drag = RulerDrag {
            at: 75,
            before: None,
            part: Part::Body,
        };
        assert_eq!(drag.range(45, 300), 45..76);
        assert_eq!(drag.range(75, 300), 75..76);
        drag.before = Some(4..86);
        drag.part = Part::End;
        assert_eq!(drag.range(0, 300), 4..5);
        assert_eq!(drag.range(305, 300), 4..300);
        drag.part = Part::Start;
        assert_eq!(drag.range(150, 300), 85..86);
    }
    #[test]
    fn media_uses_first_long_enough_gap() {
        let p = Project::demo();
        assert_eq!(next_gap(&p, "titles", 145, 15), 145);
        assert_eq!(next_gap(&p, "titles", 145, 16), 290);
        assert_eq!(next_gap(&p, "titles", 5, 30), 290);
    }
    #[test]
    fn move_to_locked_track_and_cancel_restore_the_document_and_selection() {
        let (mut t, mut p) = demo();
        p.tracks[3].locked = true;
        t.press(130., TITLES, false, &p);
        t.drag_to(170., 10., true, &p);
        assert!(t.release().1.is_empty());
        t.selected = ["subtitle".into()].into();
        t.press(130., TITLES, false, &p);
        t.cancel_drag();
        assert!(t.selected.contains("subtitle"));
    }
    const TITLES: f32 = TRACK + 10.0;

    fn drag(t: &mut Timeline, p: &Project, from: (f32, f32), to: (f32, f32)) -> Vec<Edit> {
        t.press(from.0, from.1, false, p);
        t.drag_to(to.0, to.1, false, p);
        t.release().1
    }

    fn place(clip: &str, track: &str, start: u32, duration: u32) -> Edit {
        let track = track.into();
        Edit::Place {
            clip: clip.into(),
            to: Placement {
                track,
                start,
                duration,
                from: 0,
            },
        }
    }

    #[test]
    fn a_new_track_is_the_first_row_and_scrolled_to() {
        let (timeline, mut project) = demo();
        timeline.measure([0.0; 2], [400.0, 84.0], &project);
        timeline.pan(0.0, -1000.0);
        assert!(timeline.camera().top > 0.0);
        let track = emotion_project::Track {
            id: "new".into(),
            ..Default::default()
        };
        let at = usize::MAX;
        project
            .apply(emotion_project::Edit::AddTrack { track, at })
            .unwrap();
        timeline.show_top();
        let index = timeline.track_at(1.0, &project).unwrap();
        assert_eq!(project.tracks[index].id, "new");
    }

    #[test]
    fn something_dropped_lands_on_the_track_under_it() {
        let (timeline, mut project) = demo();
        timeline.measure([100.0, 500.0], [400.0, 300.0], &project);
        timeline.look(|c| (c.zoom, c.left) = (2.0, 0.0));
        let land = |x: f32, y: f32, project: &Project| {
            timeline.land([100.0 + x, 500.0 + y], 50, true, None, project)
        };
        let landing = land(80.0, TITLES, &project).unwrap();
        assert_eq!(landing.spot, Spot::On("titles".into()));
        assert_eq!((landing.start, landing.duration), (40, 50));
        // Beside the clips is no place, and neither is a locked track.
        assert_eq!(land(-1.0, TITLES, &project), None);
        assert_eq!(land(80.0, 301.0, &project), None);
        project.tracks[2].locked = true;
        let landing = land(80.0, TITLES, &project).unwrap();
        assert_eq!(landing.spot, Spot::New(project.tracks.len()));
        // It snaps like a clip does: a tile starts at 16.
        let snapped = timeline.land([134.0, 505.0], 50, false, None, &project);
        assert_eq!(snapped.unwrap().start, 16);
        timeline.fold();
        assert_eq!(land(80.0, TITLES, &project), None);
    }

    #[test]
    fn the_first_draw_shows_everything() {
        let project = Project::demo();
        let timeline = Timeline::new(30, Switches::default());
        let camera = timeline.measure([0.0; 2], [624.0, 300.0], &project);
        assert_eq!((camera.zoom, camera.left), (2.0, 0.0));
        // The user's zoom stays when the panel gets another size.
        assert_eq!(
            timeline.measure([0.0; 2], [300.0, 200.0], &project).zoom,
            2.0
        );
    }

    #[test]
    fn zooming_keeps_the_frame_under_the_pointer() {
        let (t, _) = demo();
        let before = t.camera().frame(150.0);
        t.zoom(1.7, 150.0);
        assert!((t.camera().frame(150.0) - before).abs() < 1e-6);
        t.zoom(1e9, 150.0);
        assert_eq!(t.camera().zoom, ZOOM.end);
    }

    #[test]
    fn a_drag_moves_the_selected_clips_to_another_track() {
        let (mut t, p) = demo();
        // `title` is at 15..145, so its middle is at 160 points.
        t.switches.snapping = false;
        let edits = drag(&mut t, &p, (160.0, TITLES), (180.0, 10.0));
        assert_eq!(edits, [place("title", "overlay", 25, 130)]);
        assert_eq!(t.selected, Selection::from(["title".into()]));
    }

    #[test]
    fn the_nearest_edge_snaps_unless_it_is_turned_off() {
        let (mut t, mut p) = demo();
        // The shapes have an edge every four frames.
        p.clips.retain(|c| c.track != "shapes");
        t.set_playhead(150);
        // The end at 145 goes 4 frames right and is then one from the playhead.
        t.press(160.0, TITLES, false, &p);
        t.drag_to(168.0, TITLES, false, &p);
        assert_eq!(t.drag.as_ref().unwrap().snapped, Some(150));
        t.drag_to(168.0, TITLES, true, &p);
        assert_eq!(t.drag.as_ref().unwrap().snapped, None);
        assert_eq!(t.release().1, [place("title", "titles", 19, 130)]);
    }

    #[test]
    fn the_edges_trim() {
        let (mut t, p) = demo();
        t.switches.snapping = false;
        let edits = drag(&mut t, &p, (32.0, TITLES), (52.0, TITLES));
        assert_eq!(edits, [place("title", "titles", 25, 120)]);
        let edits = drag(&mut t, &p, (288.0, TITLES), (268.0, TITLES));
        assert_eq!(edits, [place("title", "titles", 15, 120)]);
    }

    #[test]
    fn clicks_select_and_never_edit() {
        let (mut t, p) = demo();
        let mut click = |x, y, add| {
            t.press(x, y, add, &p);
            assert_eq!(t.release().1, []);
            t.selected.iter().cloned().collect::<Vec<_>>()
        };
        assert_eq!(click(160.0, TITLES, false), ["title"]);
        assert_eq!(click(100.0, 10.0, true), ["title", "counter"]);
        assert_eq!(click(100.0, 10.0, true), ["title"]);
        assert_eq!(click(100.0, 10.0, true), ["title", "counter"]);
        // Of several selected clips a plain click leaves one.
        assert_eq!(click(160.0, TITLES, false), ["title"]);
        assert!(click(10.0, TITLES, false).is_empty());
    }

    #[test]
    fn a_frame_around_clips_selects_them() {
        let (mut t, p) = demo();
        // From the gap before `title` up into the overlay track.
        assert!(drag(&mut t, &p, (10.0, TITLES), (60.0, 30.0)).is_empty());
        assert_eq!(
            t.selected,
            Selection::from(["counter".into(), "title".into()])
        );
        t.press(10.0, TITLES, false, &p);
        t.drag_to(60.0, TITLES, false, &p);
        t.cancel_drag();
        // Esc restores the selection from before the marquee began.
        assert_eq!(
            t.selected,
            Selection::from(["counter".into(), "title".into()])
        );
    }

    #[test]
    fn the_view_turns_the_page_for_the_playhead() {
        let (mut t, _) = demo();
        t.set_playhead(100);
        assert!(!t.follow(false));
        t.set_playhead(201);
        assert!(t.follow(false));
        assert!((0.0..400.0).contains(&t.camera().x(201)));
    }

    #[test]
    fn timecodes_count_frames() {
        assert_eq!(timecode(0, 30), "00:00:00");
        assert_eq!(timecode(30 * 61 + 7, 30), "01:01:07");
    }
}
