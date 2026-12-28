//! Optional pictures of the moments a successful save changed.
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use emotion_agent::{Event, Step, StepKind};
use emotion_project::{Clip, Content, Project};
use serde_json::Value;

use crate::{Host, Shot, Stop, key, pictures, tools::time};

pub struct Previews {
    batches: usize,
    remaining: Duration,
    limit: usize,
}

impl Previews {
    pub fn new(vision: bool, limit: usize) -> Self {
        Self {
            batches: if vision { 2 } else { 0 },
            remaining: Duration::from_secs(3),
            limit: limit.min(3),
        }
    }

    pub fn available(&self) -> bool {
        self.batches > 0 && !self.remaining.is_zero() && self.limit > 0
    }

    pub fn draw(
        &mut self,
        before: &Project,
        after: &Project,
        host: &mut dyn Host,
        stop: &Stop<'_>,
    ) -> Vec<Value> {
        let mut parts = Vec::new();
        let shots = moments(before, after);
        if shots.is_empty() || stop.stopped() {
            return parts;
        }
        self.batches -= 1;
        let start = (stop.now)();
        let budget = Stop {
            deadline: stop.deadline.min(start + self.remaining),
            ..*stop
        };
        let id = key();
        stop.link.tell(Event::Started(Step {
            id: id.clone(),
            kind: StepKind::Other,
            what: "View the changes".into(),
        }));
        for shot in shots.iter().take(self.limit) {
            if budget.stopped() {
                break;
            }
            let Ok(picture) = host.still(after, shot, &budget) else {
                continue;
            };
            if budget.stopped() {
                break;
            }
            let moment = match shot {
                Shot::Frame { frame, .. } => time(*frame, after.fps),
                Shot::Cover => format!(
                    "Cover {}",
                    time(after.cover_frame().unwrap_or_default(), after.fps)
                ),
            };
            // The host draws the same reduced-size frames as look. A failed
            // optional picture must never turn a successful save into an error.
            let _ = pictures::append(&mut parts, &format!("{moment}, saved changes"), &picture);
        }
        stop.link.tell(Event::Finished { id, error: None });
        self.remaining = self
            .remaining
            .saturating_sub((stop.now)().saturating_duration_since(start));
        parts
    }
}

fn visible(project: &Project) -> impl Iterator<Item = &Clip> {
    let tracks = project
        .tracks
        .iter()
        .filter(|track| !track.hidden)
        .map(|track| track.id.as_str())
        .collect::<BTreeSet<_>>();
    project.clips.iter().filter(move |clip| {
        tracks.contains(clip.track.as_str()) && !matches!(clip.content, Content::Audio { .. })
    })
}

fn same_picture(old: &Clip, clip: &Clip) -> bool {
    if old.track != clip.track
        || old.start != clip.start
        || old.duration != clip.duration
        || old.fade != clip.fade
        || old.motion != clip.motion
    {
        return false;
    }
    if old.content == clip.content {
        return true;
    }
    // A video's volume affects the soundtrack only.
    if let Content::Video { volume, .. } = &clip.content {
        let mut content = old.content.clone();
        if let Content::Video {
            volume: old_volume, ..
        } = &mut content
        {
            *old_volume = *volume;
        }
        return content == clip.content;
    }
    false
}

fn moments(before: &Project, after: &Project) -> Vec<Shot> {
    let mut shots = vec![];
    if before.cover != after.cover && after.cover.is_some() {
        shots.push(Shot::Cover);
    }
    let mut old = visible(before)
        .map(|clip| (clip.id.as_str(), clip))
        .collect::<BTreeMap<_, _>>();
    let mut frames = vec![];
    let last = after.duration.saturating_sub(1);
    let add = |frames: &mut Vec<u32>, frame: u32| {
        let frame = frame.min(last);
        if frames.len() < 3 && !frames.contains(&frame) {
            frames.push(frame);
        }
    };
    for clip in visible(after) {
        let previous = old.remove(clip.id.as_str());
        let scene_changed = matches!(&clip.content,Content::Scene{scene,..}
            if before.scenes.get(scene) != after.scenes.get(scene));
        if !scene_changed && previous.is_some_and(|item| same_picture(item, clip)) {
            continue;
        }
        add(&mut frames, clip.start + clip.duration / 2);
        if let Some(previous) = previous {
            if previous.start != clip.start {
                add(&mut frames, clip.start);
            } else if previous.duration != clip.duration {
                add(&mut frames, clip.end());
            }
        }
        if frames.len() >= 3 {
            break;
        }
    }
    // A removal or newly hidden layer also changes what is underneath it.
    for removed in old.values().take(3) {
        add(&mut frames, removed.start + removed.duration / 2);
    }
    if frames.is_empty() && (before.size != after.size || before.background != after.background) {
        add(&mut frames, after.duration / 2);
    }
    shots.extend(
        frames
            .into_iter()
            .map(|frame| Shot::Frame { frame, clip: None }),
    );
    shots
}
