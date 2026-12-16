//! The project document: plain data, with no dependency on the UI or on fframes.
//!
//! Times are whole frames at [`Project::fps`]. Positions and sizes are in composition pixels.

use serde::{Deserialize, Serialize};

mod demo;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub title: String,
    pub fps: u32,
    pub duration: u32,
    pub background: String,
    /// Bottom to top: later tracks draw over earlier ones.
    pub tracks: Vec<Track>,
    pub clips: Vec<Clip>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: String,
    pub track: String,
    pub label: String,
    pub start: u32,
    pub duration: u32,
    pub content: Content,
    /// Offset at the start and at the end of the clip, interpolated linearly.
    pub motion: [[f32; 2]; 2],
    /// Frames spent fading in and out.
    pub fade: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Content {
    Rect {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        fill: String,
    },
    Glow {
        x: f32,
        y: f32,
        radius: f32,
        color: String,
    },
    Text {
        x: f32,
        y: f32,
        size: f32,
        fill: String,
        text: String,
    },
    /// Prints the composition frame, to check that preview and export agree.
    FrameCounter {
        x: f32,
        y: f32,
        size: f32,
        fill: String,
    },
}

/// Where a clip moves or is trimmed to.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub track: String,
    pub start: u32,
    pub duration: u32,
}

impl Project {
    /// Moves or trims a clip. Returns whether the project changed.
    pub fn place_clip(&mut self, id: &str, to: Placement) -> bool {
        if to.duration == 0 || !self.tracks.iter().any(|t| t.id == to.track) {
            return false;
        }
        let Some(clip) = self.clips.iter_mut().find(|c| c.id == id) else {
            return false;
        };
        if (&clip.track, clip.start, clip.duration) == (&to.track, to.start, to.duration) {
            return false;
        }
        (clip.track, clip.start, clip.duration) = (to.track, to.start, to.duration);
        true
    }

    /// Clips on screen at `frame`, in drawing order.
    pub fn visible_at(&self, frame: u32) -> impl Iterator<Item = &Clip> {
        self.tracks
            .iter()
            .flat_map(|track| self.clips.iter().filter(|clip| clip.track == track.id))
            .filter(move |clip| clip.contains(frame))
    }
}

impl Clip {
    pub fn contains(&self, frame: u32) -> bool {
        frame >= self.start && frame - self.start < self.duration
    }

    /// Offset of the clip at `frame`.
    pub fn offset_at(&self, frame: u32) -> [f32; 2] {
        let last = self.duration.saturating_sub(1).max(1);
        let t = frame.saturating_sub(self.start) as f32 / last as f32;
        let [from, to] = self.motion;
        [
            from[0] + (to[0] - from[0]) * t,
            from[1] + (to[1] - from[1]) * t,
        ]
    }

    /// Opacity of the clip at `frame`, from its fades.
    pub fn opacity_at(&self, frame: u32) -> f32 {
        if self.fade == 0 {
            return 1.0;
        }
        let local = frame.saturating_sub(self.start);
        let left = self.duration.saturating_sub(local);
        ((local + 1).min(left) as f32 / self.fade as f32).min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_shows_from_its_start_up_to_its_end() {
        let project = Project::demo();
        let clip = project.clips.iter().find(|c| c.start > 0).unwrap();
        assert!(!clip.contains(clip.start - 1));
        assert!(clip.contains(clip.start));
        assert!(clip.contains(clip.start + clip.duration - 1));
        assert!(!clip.contains(clip.start + clip.duration));
    }

    #[test]
    fn placing_a_clip_changes_what_is_visible() {
        let mut project = Project::demo();
        let clip = project
            .clips
            .iter()
            .find(|c| c.id == "title")
            .unwrap()
            .clone();
        let to = Placement {
            track: clip.track.clone(),
            start: clip.start + 30,
            duration: 40,
        };
        assert!(project.place_clip("title", to.clone()));
        assert!(!project.visible_at(clip.start).any(|c| c.id == "title"));
        assert!(project.visible_at(clip.start + 30).any(|c| c.id == "title"));
        assert!(
            !project.place_clip("title", to),
            "the same placement is not a change"
        );
    }

    #[test]
    fn a_placement_on_an_unknown_track_is_refused() {
        let mut project = Project::demo();
        let before = project.clone();
        let to = Placement {
            track: "nope".into(),
            start: 0,
            duration: 10,
        };
        assert!(!project.place_clip("title", to));
        assert_eq!(project, before);
    }

    #[test]
    fn fades_reach_full_opacity_between_the_ends() {
        let project = Project::demo();
        let clip = project.clips.iter().find(|c| c.id == "title").unwrap();
        assert!(clip.opacity_at(clip.start) < 0.2);
        assert_eq!(clip.opacity_at(clip.start + clip.duration / 2), 1.0);
        assert!(clip.opacity_at(clip.start + clip.duration - 1) < 0.2);
    }

    #[test]
    fn the_document_survives_json() {
        let project = Project::demo();
        let json = serde_json::to_string(&project).unwrap();
        assert_eq!(serde_json::from_str::<Project>(&json).unwrap(), project);
    }
}
