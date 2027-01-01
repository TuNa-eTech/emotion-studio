//! What a finished video is made of, with what can be known about each part without looking.

use std::collections::{HashMap, HashSet};

use super::{Choice, Follow, Length, Plan, Role, clock};
use crate::{Clip, Content, Project};

/// So many lines of one look on a track are captions.
const CAPTIONS: usize = 4;
/// Longest silence between two captions, in seconds.
const PAUSE: u32 = 3;
/// Letters of a name that are shown.
const NAME: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Video,
    Image,
    Audio,
    Text,
    Captions,
    Shape,
    Scene,
}

/// How often things are in other projects of this library. Strong evidence of what is kept.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub assets: HashMap<String, usize>,
    pub words: HashMap<String, usize>,
    /// Files that belong to a Brand Kit.
    pub brand: HashSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// A, B … Z, AA. Stable while the timeline stays the same.
    pub id: String,
    pub what: What,
    pub name: String,
    pub clips: Vec<String>,
    pub track: String,
    pub start: u32,
    pub duration: u32,
    /// Shows from the first to the last frame.
    pub whole: bool,
    pub at_end: bool,
    /// Covers the frame.
    pub full: bool,
    pub sound: bool,
    pub locked: bool,
    /// In how many other projects it is.
    pub elsewhere: usize,
    pub brand: bool,
    pub role: Role,
    pub follow: Follow,
}

impl Item {
    pub fn end(&self) -> u32 {
        self.start + self.duration
    }

    /// One line of facts.
    pub fn line(&self, fps: u32) -> String {
        let kind = match self.what {
            What::Video => "video",
            What::Image => "image",
            What::Audio => "audio",
            What::Text => "text",
            What::Captions => "captions",
            What::Shape => "shape",
            What::Scene => "scene",
        };
        let mut facts = Vec::new();
        if self.clips.len() > 1 {
            let unit = if self.what == What::Captions {
                "lines"
            } else {
                "pieces"
            };
            facts.push(format!("{} {unit}", self.clips.len()));
        }
        for (is, words) in [
            (self.whole, "whole video"),
            (self.at_end && !self.whole, "touches the end"),
            (self.full, "full frame"),
            (self.sound, "sound"),
            (self.locked, "locked"),
            (self.brand, "brand kit"),
        ] {
            if is {
                facts.push(words.into());
            }
        }
        facts.push(match self.elsewhere {
            0 => "only here".into(),
            1 => "in 1 other project".into(),
            n => format!("in {n} other projects"),
        });
        let role = match self.role {
            Role::Keep => "keep",
            Role::Replace => "replace",
            Role::Remake => "remake",
        };
        let follow = match (self.role, self.follow) {
            (Role::Remake, _) => "",
            (_, Follow::Start) => ", start",
            (_, Follow::End) => ", end",
            (_, Follow::Stretch) => ", stretch",
        };
        let mut name: String = self.name.chars().take(NAME).collect();
        if name.len() < self.name.len() {
            name.push('…');
        }
        format!(
            "{}  {kind} {name:?}  {}–{}  {}  suggests {role}{follow}",
            self.id,
            clock(self.start, fps),
            clock(self.end(), fps),
            facts.join(", "),
        )
    }
}

/// What is known about a video, for an agent.
pub fn facts(project: &Project, items: &[Item]) -> String {
    let mut lines = vec![format!(
        "{}, {} fps, {}",
        project.size.name(),
        project.fps,
        clock(project.duration, project.fps)
    )];
    lines.extend(items.iter().map(|i| i.line(project.fps)));
    lines.join("\n")
}

fn letters(mut n: usize) -> String {
    let mut id = String::new();
    loop {
        id.insert(0, char::from(b'A' + (n % 26) as u8));
        if n < 26 {
            return id;
        }
        n = n / 26 - 1;
    }
}

/// Same look, whatever the words say.
fn alike(a: &Content, b: &Content) -> bool {
    match (a, b) {
        (
            Content::Text {
                y,
                size,
                fill,
                font,
                style,
                ..
            },
            Content::Text {
                y: y2,
                size: size2,
                fill: fill2,
                font: font2,
                style: style2,
                ..
            },
        ) => (y, size, fill, font, style) == (y2, size2, fill2, font2, style2),
        _ => false,
    }
}

/// Whether `b` goes on where `a` stops: another cut of the same file, or of the same scene.
fn goes_on(a: &Clip, b: &Clip) -> bool {
    a.end() == b.start
        && match (&a.content, &b.content) {
            (Content::Video { asset: a, .. }, Content::Video { asset: b, .. })
            | (Content::Audio { asset: a, .. }, Content::Audio { asset: b, .. }) => a == b,
            (
                Content::Scene {
                    scene: a,
                    source_duration: Some(_),
                    ..
                },
                Content::Scene {
                    scene: b,
                    source_duration: Some(_),
                    ..
                },
            ) => a == b,
            _ => false,
        }
}

pub(super) fn covers(content: &Content, frame: [u32; 2]) -> bool {
    let (Content::Rect {
        x,
        y,
        width,
        height,
        ..
    }
    | Content::Image {
        x,
        y,
        width,
        height,
        ..
    }
    | Content::Video {
        x,
        y,
        width,
        height,
        ..
    }
    | Content::Scene {
        x,
        y,
        width,
        height,
        ..
    }) = content
    else {
        return false;
    };
    let [w, h] = frame.map(|n| n as f32);
    *x <= 1.0 && *y <= 1.0 && x + width >= w - 1.0 && y + height >= h - 1.0
}

/// The parts of a project from back to front, each with what it probably is.
pub fn items(project: &Project, seen: &Seen) -> Vec<Item> {
    let mut found = Vec::new();
    for track in &project.tracks {
        let mut clips: Vec<&Clip> = project.on_track(&track.id).collect();
        clips.sort_by_key(|c| (c.start, &c.id));
        let mut rest = clips.as_slice();
        while !rest.is_empty() {
            // Titles of one look far from each other are titles.
            let near = |pair: &&[&Clip]| {
                alike(&pair[0].content, &pair[1].content)
                    && pair[1].start.saturating_sub(pair[0].end()) <= PAUSE * project.fps
            };
            let alike = 1 + rest.windows(2).take_while(near).count();
            let count = if alike >= CAPTIONS {
                alike
            } else {
                1 + rest
                    .windows(2)
                    .take_while(|pair| goes_on(pair[0], pair[1]))
                    .count()
            };
            let (run, after) = rest.split_at(count);
            found.push(item(project, seen, run, alike >= CAPTIONS, track.locked));
            rest = after;
        }
    }
    for (n, item) in found.iter_mut().enumerate() {
        item.id = letters(n);
    }
    let main = main(&found).map(|m| (m.start, m.end()));
    for item in &mut found {
        item.follow = follows(item, main, project.duration);
    }
    found
}

/// The part that carries the video: the longest footage that changes.
fn main(items: &[Item]) -> Option<&Item> {
    items
        .iter()
        .filter(|i| i.what == What::Video && i.role == Role::Replace)
        .max_by_key(|i| (i.duration, std::cmp::Reverse(i.start)))
}

pub(super) fn follows(item: &Item, main: Option<(u32, u32)>, total: u32) -> Follow {
    let (start, end) = main.unwrap_or((0, total));
    if item.whole || (item.start <= start && item.end() >= end) {
        Follow::Stretch
    } else if item.start >= end || item.at_end {
        Follow::End
    } else {
        Follow::Start
    }
}

fn item(project: &Project, seen: &Seen, run: &[&Clip], captions: bool, locked: bool) -> Item {
    let first = run[0];
    let last = run[run.len() - 1];
    let asset = first.content.asset().and_then(|id| project.asset(id));
    let what = match &first.content {
        _ if captions => What::Captions,
        Content::Video { .. } => What::Video,
        Content::Image { .. } => What::Image,
        Content::Audio { .. } => What::Audio,
        Content::Text { .. } => What::Text,
        Content::Scene { .. } => What::Scene,
        Content::Rect { .. } | Content::Glow { .. } | Content::FrameCounter { .. } => What::Shape,
    };
    let (start, duration) = (first.start, last.end() - first.start);
    let name = match (&first.content, asset) {
        (_, Some(asset)) => asset.name.clone(),
        (Content::Text { text, .. }, _) if !captions => text.clone(),
        _ if captions => project
            .tracks
            .iter()
            .find(|t| t.id == first.track)
            .map_or_else(String::new, |t| t.name.clone()),
        _ => first.label.clone(),
    };
    let elsewhere = match first.content.text().filter(|_| !captions) {
        Some(text) => seen.words.get(text.trim()),
        None => asset.and_then(|a| seen.assets.get(&a.id)),
    };
    let whole = start == 0 && last.end() >= project.duration;
    let muted = project
        .tracks
        .iter()
        .any(|t| t.id == first.track && t.muted);
    let mut item = Item {
        id: String::new(),
        what,
        name,
        clips: run.iter().map(|c| c.id.clone()).collect(),
        track: first.track.clone(),
        start,
        duration,
        whole,
        at_end: last.end() >= project.duration,
        full: covers(&first.content, project.size.pixels()),
        sound: !muted
            && asset.is_some_and(|a| a.media.has_sound())
            && run.iter().any(|c| c.content.volume() > Some(0.0)),
        locked,
        elsewhere: elsewhere.copied().unwrap_or_default(),
        brand: asset.is_some_and(|a| seen.brand.contains(&a.id)),
        role: Role::Keep,
        follow: Follow::Start,
    };
    item.role = role(&item, project.fps);
    item
}

/// A guess from the facts alone. It cannot know what words and pictures mean.
fn role(item: &Item, fps: u32) -> Role {
    if item.what == What::Captions {
        return Role::Remake;
    }
    if item.locked || item.brand || item.elsewhere > 0 {
        return Role::Keep;
    }
    match item.what {
        What::Video => Role::Replace,
        What::Image if item.full => Role::Replace,
        What::Audio if !item.whole && item.duration >= 3 * fps => Role::Replace,
        What::Text => {
            let figures = item.name.chars().any(|c| c.is_ascii_digit());
            match item.at_end && !item.whole && !figures {
                true => Role::Keep,
                false => Role::Replace,
            }
        }
        _ => Role::Keep,
    }
}

impl Plan {
    /// What the facts alone suggest. It works without an agent and is what one has to beat.
    pub fn suggested(project: &Project, items: &[Item]) -> Self {
        let main = main(items);
        let mut counts = HashMap::<&str, usize>::new();
        let mut plan = Self {
            name: project.title.clone(),
            ..Self::default()
        };
        for item in items {
            let mut choice = Choice {
                role: item.role,
                slot: None,
                name: None,
                hint: None,
                follow: (item.role != Role::Remake).then_some(item.follow),
                optional: false,
            };
            if item.role == Role::Replace {
                let (id, name) = match item.what {
                    What::Video if main.is_some_and(|m| m.id == item.id) => ("main", "Main video"),
                    What::Video => ("video", "Video"),
                    What::Image => ("picture", "Picture"),
                    What::Audio => ("sound", "Sound"),
                    _ => ("words", "Words"),
                };
                let n = counts.entry(id).or_default();
                *n += 1;
                let (mut slot, mut title) = (id.to_owned(), name.to_owned());
                if *n > 1 {
                    slot = format!("{id}-{n}");
                    title = format!("{name} {n}");
                }
                choice.slot = Some(slot.clone());
                choice.name = Some(title);
                // Speech cannot be cut to a number of seconds.
                if id == "main" && item.sound && item.duration >= 20 * project.fps {
                    plan.length = Length::Follows(slot);
                    choice.follow = Some(Follow::Stretch);
                }
            }
            plan.items.insert(item.id.clone(), choice);
        }
        plan
    }
}
