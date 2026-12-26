//! Time references are frozen when attached, not when a queued prompt runs.
use crate::request::{Attachment, Kind};
use crate::studio::Studio;
use crate::timeline::{Selection, timecode};
use emotion_project::{Clip, Project};
use rune::Tx;
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reference {
    pub project: String,
    pub fps: u32,
    pub frame: u32,
    pub range: Option<Range<u32>>,
    pub label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<Point>,
    clips: Vec<Span>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preview: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sound: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<emotion_ai_core::visual::Role>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scene: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub track: String,
    pub frame: u32,
    /// Vertical position as a fraction of this track, measured from its top edge.
    pub y: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Span {
    id: String,
    name: String,
    track: String,
    kind: Kind,
    asset: Option<String>,
    frames: Range<u32>,
    source: Range<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    content: Option<String>,
}
impl Span {
    fn new(c: &Clip) -> Self {
        let at = c.content.from();
        Self {
            id: c.id.clone(),
            name: c.label.clone(),
            track: c.track.clone(),
            kind: Kind::of(&c.content),
            asset: c.content.asset().map(str::to_owned),
            frames: c.start..c.end(),
            source: at..at.saturating_add(c.duration),
            content: Some(emotion_ai_core::digest(
                &serde_json::to_vec(c).unwrap_or_default(),
            )),
        }
    }
    fn find<'a>(&self, p: &'a Project) -> Option<&'a Clip> {
        p.clip(&self.id).filter(|c| {
            c.content.asset() == self.asset.as_deref() && Kind::of(&c.content) == self.kind
        })
    }
}
impl Reference {
    pub fn capture(
        project: &str,
        p: &Project,
        sel: &Selection,
        range: Option<Range<u32>>,
        at: u32,
    ) -> Self {
        let clips: Vec<_> = sel
            .iter()
            .filter_map(|id| p.clip(id))
            .filter(|c| {
                range
                    .as_ref()
                    .is_none_or(|r| c.start < r.end && c.end() > r.start)
            })
            .map(Span::new)
            .collect();
        let span = range.clone().or_else(|| {
            Some(
                clips.iter().map(|c| c.frames.start).min()?
                    ..clips.iter().map(|c| c.frames.end).max()?,
            )
        });
        let frame = span.as_ref().map_or(at, |r| r.start);
        let tc = |f| timecode(f, p.fps);
        let mut label = match span {
            Some(r) => format!("{} – {}", tc(r.start), tc(r.end)),
            None => format!("Frame {}", tc(at)),
        };
        if let Some(first) = clips.first() {
            label += &format!(" · {}", first.name);
            if clips.len() > 1 {
                label += &format!(" +{}", clips.len() - 1);
            }
        } else if range.is_some() {
            label += " · I/O";
        }
        Self {
            project: project.into(),
            fps: p.fps,
            frame,
            range,
            label,
            path: vec![],
            clips,
            preview: false,
            sound: false,
            role: None,
            scene: Some(Self::fingerprint(p)),
        }
    }
    fn fingerprint(p: &Project) -> String {
        emotion_ai_core::digest(
            &serde_json::to_vec(&(p.fps, p.size, &p.background, &p.clips, &p.tracks))
                .unwrap_or_default(),
        )
    }
    pub fn check_input(&self, p: &Project) -> bool {
        self.status(p).is_none()
            && self
                .scene
                .as_ref()
                .is_some_and(|s| s == &Self::fingerprint(p))
    }
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.clips.iter().map(|clip| clip.id.as_str())
    }
    pub fn status(&self, p: &Project) -> Option<&'static str> {
        if self.clips.iter().any(|s| s.find(p).is_none()) {
            return Some("Missing clip");
        }
        let changed = self.clips.iter().any(|s| {
            s.find(p).is_some_and(|c| {
                let mut current = Span::new(c);
                if s.content.is_none() {
                    current.content = None;
                }
                current != *s
            })
        });
        (changed
            || self.fps != p.fps
            || self.frame >= p.duration
            || self.range.as_ref().is_some_and(|r| r.end > p.duration))
        .then_some("Changed")
    }
    pub fn describe(&self, p: &Project) -> String {
        let data = serde_json::to_string(self).unwrap_or_default();
        let geometry = if self.path.is_empty() {
            ""
        } else {
            " The path is drawn over the timeline. Each y is the fraction down that track."
        };
        let warning = self.status(p).map_or(String::new(), |s| {
            format!(" {s}. Verify current IDs and positions before editing.")
        });
        format!(
            "Pinned timeline reference. All ranges use frames with an exclusive end.{geometry} {data}.{warning}"
        )
    }
    pub fn help(&self) -> String {
        let mut lines = vec![self.label.clone()];
        for c in &self.clips {
            lines.push(format!(
                "{} · {} · {}–{}",
                c.track, c.name, c.frames.start, c.frames.end
            ));
        }
        lines.join("\n")
    }
}

impl Studio {
    pub fn timeline_reference(&self) -> Reference {
        Reference::capture(
            &self.projects.open,
            self.history.project(),
            &self.timeline.selected,
            self.timeline.region.clone(),
            self.timeline.playhead(),
        )
    }
    pub fn attach_time(&mut self, tx: &mut Tx) {
        let reference = self.timeline_reference();
        self.attach(Attachment::Timeline(Box::new(reference)));
        self.timeline.selected.clear();
        self.save_chats();
        tx.focus("composer", false);
        tx.scroll_to_bottom("attachments");
    }
    pub fn revisit(&mut self, r: &Reference) {
        if r.project != self.projects.open || self.hold_review(crate::review::Leave::Dismiss) {
            return;
        }
        self.pause();
        let p = self.history.project();
        let end = p.duration;
        let status = r.status(p);
        self.timeline.selected = r
            .clips
            .iter()
            .filter_map(|c| Some(c.find(p)?.id.clone()))
            .collect();
        self.timeline.show_selected(p);
        self.set_region(r.range.clone().filter(|v| v.end <= end && v.start < v.end));
        self.seek(r.frame.into());
        self.timeline.follow(false);
        self.review.notice = status.map(|s| format!("{s} · showing the original time"));
    }
    pub fn refresh_time(&mut self, index: usize) {
        let Some(Attachment::Timeline(old)) = self.chat.attachments.get(index) else {
            return;
        };
        let p = self.history.project();
        if old.project != self.projects.open || old.clips.iter().any(|c| c.find(p).is_none()) {
            self.review.notice =
                Some("Missing clip · remove the card and select a new clip".into());
            return;
        }
        let ids = old.clips.iter().map(|c| c.id.clone()).collect();
        let range = old
            .range
            .clone()
            .map(|r| r.start.min(p.duration - 1)..r.end.min(p.duration));
        let next = Reference::capture(
            &self.projects.open,
            p,
            &ids,
            range,
            old.frame.min(p.duration - 1),
        );
        self.chat.attachments[index] = Attachment::Timeline(Box::new(next));
        self.save_chats();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::{Message, Pick, Request};

    #[test]
    fn pinned_range_survives_queue_trim_delete_and_a_duplicate_name() {
        let mut p = Project::demo();
        let selection = ["title".into(), "subtitle".into()].into();
        let r = Reference::capture("doc", &p, &selection, Some(40..160), 75);
        assert_eq!(r.clips.len(), 1);
        assert_eq!(r.clips[0].frames, 15..145);
        let mut req = Request {
            generation: None,
            attachments: vec![Attachment::Timeline(Box::new(r.clone()))],
            picks: vec![Pick::new(p.clip("subtitle").unwrap(), None, None)],
            frame: 175,
            words: "Change it".into(),
        };
        req.prefer_attached_time();
        assert!(req.picks.is_empty());
        assert_eq!(req.frame, 40);
        let message = Message(vec![req]);
        let saved = serde_json::to_string(&message).unwrap();
        let restored: Message = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored, message);
        assert_eq!(r.status(&p), None);
        let c = p.clips.iter_mut().find(|c| c.id == "title").unwrap();
        c.start += 10;
        c.duration -= 10;
        assert_eq!(r.status(&p), Some("Changed"));
        let prompt = restored.prompt(&p, None);
        assert!(prompt.contains("15") && prompt.contains("145") && prompt.contains("Changed"));
        assert!(!prompt.contains("subtitle"));
        p.clips.iter_mut().find(|c| c.id == "title").unwrap().id = "renumbered".into();
        assert_eq!(r.status(&p), Some("Missing clip"));
        assert_eq!(r.range, Some(40..160));
    }
    #[test]
    fn no_selection_targets_the_current_frame_and_multiple_clips_keep_their_own_spans() {
        let p = Project::demo();
        let r = Reference::capture("doc", &p, &Default::default(), None, 56);
        assert_eq!(r.frame, 56);
        assert!(r.range.is_none() && r.clips.is_empty());
        let r = Reference::capture(
            "doc",
            &p,
            &["title".into(), "subtitle".into()].into(),
            None,
            0,
        );
        assert_eq!(r.clips[1].frames, 160..290);
        assert_eq!(r.clips[0].frames, 15..145);
        assert_eq!(r.frame, 15);
    }
}
