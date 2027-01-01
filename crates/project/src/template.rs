//! Video templates: what stays the same from one video to the next, and slots for what changes.
//!
//! Everything here is arithmetic on documents. Files, fonts on disk and the width of words are
//! the caller's business. An agent only sends a [`Plan`] or [`Values`], never frame numbers of a
//! timeline, so the same choices give the same video whoever makes them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{Asset, Clip, Content, Project, Size, Track};

mod extract;
mod fill;
mod items;
#[cfg(test)]
mod tests;

pub use extract::{extract, swap};
pub use fill::fill;
pub use items::{Item, Seen, What, facts, items};

/// The template format this code writes. It has nothing to do with [`crate::VERSION`].
/// 2 adds styles and lines to text.
pub const FORMAT: u32 = 2;

/// What becomes of a part of the finished video.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// In every video as it is.
    Keep,
    /// A slot to fill.
    Replace,
    /// Only fits the old footage. One sample of its look stays.
    Remake,
}

/// What a part holds on to when the video gets longer or shorter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Follow {
    #[default]
    Start,
    End,
    Stretch,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Length {
    #[default]
    Fixed,
    /// The video is as much longer or shorter as what fills this slot.
    Follows(String),
}

/// The choice for one part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub role: Role,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow: Option<Follow>,
    /// A video without it is still right.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
}

/// How to turn a project into a template: a choice for each of its [`items`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub name: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub length: Length,
    pub items: BTreeMap<String, Choice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A video or a picture.
    Picture,
    Sound,
    Words,
}

/// How a picture of any shape sits where the old one was.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Framing {
    /// Fills the frame. `focus` is the point of the picture kept in the middle.
    Cover { focus: [f32; 2], zoom: f32 },
    /// All of it inside this box: left, top, width and height.
    Inside([f32; 4]),
}

/// Where a slot shows. A slot can show in several places.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// The look of the old clip, without its file. Several cuts of one file are one place.
    pub clip: Clip,
    pub follow: Follow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<Framing>,
    /// Widest line that fits, in pixels. Only for words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub hint: String,
    pub kind: Kind,
    #[serde(default)]
    pub optional: bool,
    /// The old footage was heard.
    #[serde(default)]
    pub sound: bool,
    /// A frame of the old video that shows it.
    pub sample: u32,
    pub places: Vec<Place>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub clip: Clip,
    pub follow: Follow,
}

/// What has to be made anew for each video.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Remake {
    pub name: String,
    pub clips: usize,
    /// Its look, without the old words. Nothing that needs a file is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<Clip>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub format: u32,
    pub name: String,
    #[serde(default)]
    pub about: String,
    pub length: Length,
    pub size: Size,
    pub fps: u32,
    pub duration: u32,
    /// Shortest footage for the slot that [`Length::Follows`].
    #[serde(default)]
    pub shortest: u32,
    pub background: String,
    pub tracks: Vec<Track>,
    pub kept: Vec<Kept>,
    #[serde(default)]
    pub groups: Vec<Vec<String>>,
    /// Files of the kept clips.
    pub assets: Vec<Asset>,
    /// Code of the kept scenes.
    #[serde(default)]
    pub scenes: BTreeMap<String, String>,
    pub slots: Vec<Slot>,
    #[serde(default)]
    pub remake: Vec<Remake>,
}

/// What goes into a slot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Value {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// From and to in seconds of the file, shown one after the other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

pub type Values = BTreeMap<String, Value>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    PlanIncomplete,
    SlotUnknown,
    SlotEmpty,
    WrongKind,
    PartOutside,
    FootageShort,
    TextWide,
    ClipsMeet,
    FileMissing,
    FontMissing,
    TimelineUsed,
    SceneTaken,
    Invalid,
    NotTheSame,
    Crop,
    NoSound,
    MusicShort,
    Slowed,
}

impl Code {
    /// Whether nothing can be made before this is solved. The others need a look.
    pub fn stops(self) -> bool {
        !matches!(
            self,
            Self::NotTheSame | Self::Crop | Self::NoSound | Self::MusicShort | Self::Slowed
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub code: Code,
    /// The slot or part it is about, or nothing.
    pub at: String,
    pub words: String,
}

impl Problem {
    pub fn new(code: Code, at: impl Into<String>, words: impl Into<String>) -> Self {
        Self {
            code,
            at: at.into(),
            words: words.into(),
        }
    }
}

/// What a try found. `!` stops, `?` needs eyes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub problems: Vec<Problem>,
    pub left: Vec<String>,
    pub look: Vec<u32>,
    pub duration: u32,
    pub clips: usize,
    pub fps: u32,
}

impl Report {
    pub fn stops(&self) -> bool {
        self.problems.iter().any(|p| p.code.stops())
    }

    pub fn add(&mut self, code: Code, at: impl Into<String>, words: impl Into<String>) {
        let problem = Problem::new(code, at, words);
        if !self.problems.contains(&problem) {
            self.problems.push(problem);
        }
    }

    /// The report as an agent reads it, after a line on what happened.
    pub fn text(&self, first: &str) -> String {
        let mut lines = vec![format!(
            "{first} {}, {} clip{}",
            clock(self.duration, self.fps),
            self.clips,
            if self.clips == 1 { "" } else { "s" }
        )];
        let (stop, look): (Vec<_>, Vec<_>) = self.problems.iter().partition(|p| p.code.stops());
        for (mark, problems) in [("!", stop), ("?", look)] {
            for p in problems {
                let at = if p.at.is_empty() {
                    String::new()
                } else {
                    format!("{}: ", p.at)
                };
                lines.push(format!("{mark} {at}{}", p.words));
            }
        }
        lines.extend(self.left.iter().map(|l| format!("left to make: {l}")));
        if !self.look.is_empty() {
            let frames: Vec<_> = self.look.iter().map(u32::to_string).collect();
            lines.push(format!("look at frames: {}", frames.join(" ")));
        }
        lines.join("\n")
    }
}

/// `0:05.5`, as it is written in chat.
pub fn clock(frame: u32, fps: u32) -> String {
    let tenths = (u64::from(frame) * 10 + u64::from(fps.max(1)) / 2) / u64::from(fps.max(1));
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

impl Template {
    pub fn slot(&self, id: &str) -> Option<&Slot> {
        self.slots.iter().find(|s| s.id == id)
    }

    /// The slot that makes the video longer or shorter.
    pub fn main(&self) -> Option<&Slot> {
        match &self.length {
            Length::Fixed => None,
            Length::Follows(id) => self.slot(id),
        }
    }

    /// Brings a template of an older format up to this one. It makes the same videos as before.
    pub fn upgrade(&mut self) {
        if self.format < 2 {
            let places = self.slots.iter_mut().flat_map(|s| &mut s.places);
            let samples = self.remake.iter_mut().filter_map(|r| r.sample.as_mut());
            let kept = self.kept.iter_mut().map(|k| &mut k.clip);
            for clip in kept.chain(places.map(|p| &mut p.clip)).chain(samples) {
                clip.content.join_lines();
            }
        }
        self.format = FORMAT;
    }

    /// Fonts its words need, by the digest in their file name.
    pub fn fonts(&self) -> BTreeSet<&str> {
        let places = self.slots.iter().flat_map(|s| &s.places).map(|p| &p.clip);
        let samples = self.remake.iter().filter_map(|r| r.sample.as_ref());
        self.kept
            .iter()
            .map(|k| &k.clip)
            .chain(places)
            .chain(samples)
            .filter_map(|c| match &c.content {
                Content::Text { font, .. } => font.as_deref(),
                _ => None,
            })
            .collect()
    }

    /// Checks one from outside. Newer ones are never half understood.
    pub fn check(&self) -> Result<(), String> {
        if !(1..=FORMAT).contains(&self.format) {
            return Err("This video template needs a newer Emotion Studio.".into());
        }
        let broken = || "This video template cannot be read.".to_owned();
        if self.name.trim().is_empty() || self.fps == 0 || self.duration == 0 {
            return Err(broken());
        }
        let mut ids = BTreeSet::new();
        if self
            .slots
            .iter()
            .any(|s| s.places.is_empty() || !ids.insert(&s.id))
        {
            return Err(broken());
        }
        if let Length::Follows(id) = &self.length
            && self.slot(id).is_none_or(|s| s.places.len() != 1)
        {
            return Err(broken());
        }
        let mut doc = Project::new("");
        doc.fps = self.fps;
        doc.tracks.clone_from(&self.tracks);
        doc.assets.clone_from(&self.assets);
        doc.clips = self.kept.iter().map(|k| k.clip.clone()).collect();
        doc.scenes = self
            .scenes
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().into()))
            .collect();
        doc.check().map_err(|_| broken())?;
        let tracks: BTreeSet<_> = self.tracks.iter().map(|t| t.id.as_str()).collect();
        let mut places = self.slots.iter().flat_map(|s| &s.places);
        if places.any(|p| {
            !tracks.contains(p.clip.track.as_str())
                || p.clip.duration == 0
                || p.clip.start.checked_add(p.clip.duration).is_none()
        }) {
            return Err(broken());
        }
        Ok(())
    }
}

/// The start and the length of what follows, once the video is `by` frames longer.
fn moved(clip: &Clip, follow: Follow, by: i64) -> (i64, i64) {
    let (start, duration) = (i64::from(clip.start), i64::from(clip.duration));
    match follow {
        Follow::Start => (start, duration),
        Follow::End => (start + by, duration),
        Follow::Stretch => (start, duration + by),
    }
}

/// What a message calls a clip.
fn called(clip: &Clip) -> &str {
    if clip.label.is_empty() {
        &clip.id
    } else {
        &clip.label
    }
}
