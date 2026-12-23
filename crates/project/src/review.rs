//! What a document written by an agent must keep, on top of what every document must.

use crate::{Clip, Content, DocumentError, Project};

/// Colours are text in the document, and the renderer draws what it cannot read as black.
fn is_color(text: &str) -> bool {
    let digits = text.strip_prefix('#').unwrap_or_default();
    digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum ReviewError {
    #[error(transparent)]
    Document(#[from] DocumentError),
    #[error("{0} cannot be changed")]
    Fixed(&'static str),
    #[error("asset {0:?} is not one of the project's media files, or was changed")]
    Asset(String),
    #[error("clip {0:?} must preserve its font or use Brand Kit review")]
    Font(String),
    #[error("track {0:?} is locked, so its clips cannot be changed")]
    Locked(String),
    #[error("clips {0:?} and {1:?} are on the same track at the same time")]
    Overlap(String, String),
    #[error("{place}: {color:?} is not a colour like \"#ff8800\"")]
    Color { place: String, color: String },
    #[error("clip {0:?} has a position that is not a number")]
    Number(String),
    #[error("clip {0:?} needs a size above 0")]
    Size(String),
    #[error("clip {clip:?} needs {needs} frames of its file, which has {has}")]
    PastEnd { clip: String, needs: u64, has: u32 },
    #[error("clip {0:?} shows an asset of another kind")]
    Kind(String),
    #[error("clip {0:?} has a volume below 0 or above 2")]
    Volume(String),
}

impl Project {
    /// Everything that is wrong with this document as the next version of `before`, except what
    /// was already wrong there.
    pub fn review(&self, before: &Self) -> Vec<ReviewError> {
        let old = before.wrong(before);
        let mut wrong = self.wrong(before);
        wrong.retain(|error| !old.contains(error));
        wrong
    }

    fn wrong(&self, before: &Self) -> Vec<ReviewError> {
        if let Err(error) = self.check() {
            return vec![error.into()];
        }
        let mut wrong = Vec::new();
        if self.version != before.version {
            wrong.push(ReviewError::Fixed("version"));
        }
        if self.folders != before.folders {
            wrong.push(ReviewError::Fixed("folders"));
        }
        if self.fps != before.fps {
            wrong.push(ReviewError::Fixed("fps"));
        }
        for asset in &self.assets {
            if before.asset(&asset.id) != Some(asset) {
                wrong.push(ReviewError::Asset(asset.id.clone()));
            }
        }
        // Agents may split or duplicate text, but must not invent a local
        // file reference or silently discard a reviewed font on an edit.
        let mut fonts = std::collections::HashMap::new();
        for clip in &before.clips {
            if let Content::Text { font, .. } = &clip.content {
                fonts.insert(&clip.id, font);
            }
        }
        for clip in &self.clips {
            if let Content::Text { font, .. } = &clip.content {
                let changed = match fonts.get(&clip.id) {
                    Some(original) => *original != font,
                    None => font.is_some() && !fonts.values().any(|f| *f == font),
                };
                if changed {
                    wrong.push(ReviewError::Font(clip.id.clone()))
                }
            }
        }
        // A track that the new document unlocks was meant to change.
        let locked = |p: &Self, id: &str| p.tracks.iter().any(|t| t.id == id && t.locked);
        for track in before.tracks.iter().filter(|t| t.locked) {
            let gone = !self.tracks.iter().any(|t| t.id == track.id);
            let clips = |p: &Self| p.on_track(&track.id).cloned().collect::<Vec<_>>();
            if gone || (locked(self, &track.id) && clips(self) != clips(before)) {
                wrong.push(ReviewError::Locked(track.id.clone()));
            }
        }
        let mut color = |place: String, color: &str| {
            if !is_color(color) {
                let color = color.into();
                wrong.push(ReviewError::Color { place, color });
            }
        };
        color("background".into(), &self.background);
        for clip in &self.clips {
            if let Some(found) = clip.content.color() {
                color(format!("clip {:?}", clip.id), found);
            }
        }
        wrong.extend(self.clips.iter().filter_map(|c| self.review_clip(c)));
        wrong.extend(self.overlaps(before));
        wrong
    }

    /// The video ends with its last clip. One without clips keeps its length.
    pub fn settle(&mut self) {
        if let Some(end) = self.clips.iter().map(Clip::end).max() {
            self.duration = end;
        }
    }

    fn review_clip(&self, clip: &Clip) -> Option<ReviewError> {
        let id = || clip.id.clone();
        let (numbers, sizes): (Vec<f32>, Vec<f32>) = match &clip.content {
            Content::Rect {
                x,
                y,
                width,
                height,
                radius,
                ..
            } => (vec![*x, *y, *radius], vec![*width, *height]),
            Content::Glow { x, y, radius, .. } => (vec![*x, *y], vec![*radius]),
            Content::Text { x, y, size, .. } | Content::FrameCounter { x, y, size, .. } => {
                (vec![*x, *y], vec![*size])
            }
            Content::Image {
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
            } => (vec![*x, *y], vec![*width, *height]),
            Content::Audio { .. } => Default::default(),
        };
        let motion = clip.motion.as_flattened();
        if !numbers
            .iter()
            .chain(&sizes)
            .chain(motion)
            .all(|n| n.is_finite())
        {
            return Some(ReviewError::Number(id()));
        }
        if sizes.iter().any(|size| *size <= 0.0) {
            return Some(ReviewError::Size(id()));
        }
        let asset = clip.content.asset().and_then(|id| self.asset(id))?;
        // An asset knows which content shows it.
        let fits = asset.content(self.size.pixels());
        if std::mem::discriminant(&fits) != std::mem::discriminant(&clip.content) {
            return Some(ReviewError::Kind(id()));
        }
        let (from, volume) = match &clip.content {
            Content::Video { from, volume, .. } | Content::Audio { from, volume, .. } => {
                (*from, *volume)
            }
            _ => return None,
        };
        if !(0.0..=2.0).contains(&volume) {
            return Some(ReviewError::Volume(id()));
        }
        let needs = u64::from(from) + u64::from(clip.duration);
        let has = asset.media.frames()?;
        (needs > u64::from(has)).then(|| ReviewError::PastEnd {
            clip: id(),
            needs,
            has,
        })
    }

    /// Clips that are in each other's way on a track and were not in `before`.
    fn overlaps(&self, before: &Self) -> Vec<ReviewError> {
        let together =
            |a: &Clip, b: &Clip| a.track == b.track && a.start < b.end() && b.start < a.end();
        let mut found = Vec::new();
        for track in &self.tracks {
            let mut clips: Vec<_> = self.on_track(&track.id).collect();
            clips.sort_by_key(|c| c.start);
            let mut last: Option<&Clip> = None;
            for clip in clips {
                if let Some(last) = last.filter(|last| together(last, clip)) {
                    let old = before.clip(&last.id).zip(before.clip(&clip.id));
                    if !old.is_some_and(|(a, b)| together(a, b)) {
                        found.push(ReviewError::Overlap(last.id.clone(), clip.id.clone()));
                    }
                }
                last = last.filter(|l| l.end() > clip.end()).or(Some(clip));
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Asset, Media};

    /// What is wrong after `change`.
    fn after(change: impl FnOnce(&mut Project)) -> Vec<String> {
        let before = film();
        let mut project = before.clone();
        change(&mut project);
        let wrong = project.review(&before);
        wrong.iter().map(ToString::to_string).collect()
    }

    fn film() -> Project {
        let mut project = Project::demo();
        project.assets.push(Asset {
            id: "sea".into(),
            name: "sea.mp4".into(),
            file: "sea.mp4".into(),
            media: Media::Video {
                width: 640,
                height: 360,
                turn: 0,
                frames: 60,
                sound: true,
            },
        });
        project
    }

    fn one(change: impl FnOnce(&mut Project)) -> String {
        let wrong = after(change);
        assert_eq!(wrong.len(), 1, "{wrong:?}");
        wrong.into_iter().next().unwrap()
    }

    #[test]
    fn ordinary_changes_pass() {
        assert!(after(|_| {}).is_empty());
        assert!(
            after(|p| {
                p.title = "Other".into();
                p.clips[0].start += 5;
                p.clips.pop();
            })
            .is_empty()
        );
    }

    #[test]
    fn everything_wrong_is_told_at_once() {
        let wrong = after(|p| {
            p.fps = 60;
            p.background = "black".into();
            p.clips[0].motion[0][0] = f32::INFINITY;
        });
        assert_eq!(wrong.len(), 3, "{wrong:?}");
    }

    #[test]
    fn what_was_wrong_before_is_nobodys_fault() {
        let mut before = film();
        before.background = "black".into();
        let mut after = before.clone();
        after.title = "Other".into();
        assert_eq!(after.review(&before), []);
        after.background = "white".into();
        assert_eq!(after.review(&before).len(), 1);
    }

    #[test]
    fn agents_preserve_project_font_references() {
        let mut before = Project::demo();
        let mut next = before.clone();
        let set = |p: &mut Project, font: Option<String>| {
            let c = p.clips.iter_mut().find(|c| c.id == "title").unwrap();
            if let Content::Text { font: current, .. } = &mut c.content {
                *current = font;
            }
        };
        set(&mut next, Some("a".repeat(64)));
        assert_eq!(next.review(&before), [ReviewError::Font("title".into())]);
        set(&mut before, Some("a".repeat(64)));
        assert!(next.review(&before).is_empty());
        set(&mut next, None);
        assert_eq!(next.review(&before), [ReviewError::Font("title".into())]);
    }

    #[test]
    fn clips_must_not_share_a_moment_on_a_track() {
        let wrong = after(|p| {
            let mut copy = p.clips[0].clone();
            copy.id = "copy".into();
            copy.start += 1;
            p.clips.push(copy);
        });
        // The demo's own overlaps are older, and nobody asked about them.
        assert!(wrong.iter().all(|w| w.contains("\"copy\"")), "{wrong:?}");
        assert!(!wrong.is_empty());
    }

    #[test]
    fn media_stays_what_it_is() {
        let shows = |from, frames| {
            move |p: &mut Project| {
                let mut clip = p.clips[0].clone();
                clip.id = "shot".into();
                clip.start = 10_000;
                clip.duration = frames;
                clip.content = p.assets[0].content(p.size.pixels());
                clip.content.set_from(from);
                p.clips.push(clip);
            }
        };
        assert!(after(shows(10, 50)).is_empty());
        assert!(one(shows(10, 51)).contains("which has 60"));
        assert!(one(|p| p.assets[0].file = "other.mp4".into()).contains("\"sea\""));
        assert!(after(|p| p.assets.clear()).is_empty());
    }

    #[test]
    fn a_locked_track_changes_only_after_it_is_unlocked() {
        let mut before = film();
        let track = before.clips[0].track.clone();
        let lock = |p: &mut Project, on| {
            let track = p.tracks.iter_mut().find(|t| t.id == track);
            track.unwrap().locked = on;
        };
        lock(&mut before, true);
        let mut after = before.clone();
        after.clips[0].label = "new".into();
        assert_eq!(after.review(&before), [ReviewError::Locked(track.clone())]);
        lock(&mut after, false);
        assert_eq!(after.review(&before), []);
    }

    #[test]
    fn the_video_ends_with_its_last_clip() {
        let mut project = film();
        project.duration = 1;
        project.settle();
        assert_eq!(project.duration, film().duration);
    }
}
