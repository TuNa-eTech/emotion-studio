//! What a document written by an agent must keep, on top of what every document must.

use std::collections::HashMap;
use std::fmt;

use crate::{Clip, Content, DocumentError, Layer, Media, Project, TextStyle};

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
    #[error(
        "{place} must keep its Brand Kit font. Only if the person asked for another one: use fonts \
         release on {id:?} first"
    )]
    BrandFont { place: String, id: String },
    #[error("{0}: its Text.font is none of this project. Add the font and use the digest it gets")]
    UnknownFont(String),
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
    #[error("clip {clip:?}: {problem}")]
    Style { clip: String, problem: &'static str },
    #[error("clip {clip:?} needs {needs} frames of its file, which has {has}")]
    PastEnd { clip: String, needs: u64, has: u32 },
    #[error("clip {0:?} shows an asset of another kind")]
    Kind(String),
    #[error("clip {0:?} has a volume below 0 or above 2")]
    Volume(String),
    #[error("cover layer {layer:?} {problem}")]
    CoverLayer {
        layer: String,
        problem: &'static str,
    },
    #[error("the cover shows frame {frame}, but the video has {has} frames, counted from 0")]
    CoverFrame { frame: u32, has: u32 },
    #[error("the title of the post must be one line")]
    PostTitle,
}

/// Where content is. A clip and a cover layer may have the same id.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Place<'a> {
    Clip(&'a str),
    Layer(&'a str),
}

impl<'a> Place<'a> {
    fn id(self) -> &'a str {
        match self {
            Self::Clip(id) | Self::Layer(id) => id,
        }
    }
}

impl fmt::Display for Place<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Clip(id) => write!(f, "clip {id:?}"),
            Self::Layer(id) => write!(f, "cover layer {id:?}"),
        }
    }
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
        // Agents may write in the project's fonts, but must not invent a local file reference or
        // silently discard a reviewed brand font.
        let fonts: HashMap<_, _> = before.fonts().collect();
        for (place, font) in self.fonts() {
            let original = fonts.get(&place).copied().flatten();
            if original == font {
                continue;
            }
            if original.is_some_and(|hash| before.is_brand_font(hash)) {
                let (place, id) = (place.to_string(), place.id().into());
                wrong.push(ReviewError::BrandFont { place, id });
            } else if let Some(hash) = font
                && before.is_brand_font(hash)
                && !fonts.values().any(|f| *f == font)
            {
                wrong.push(ReviewError::UnknownFont(place.to_string()));
            }
        }
        // A track that the new document unlocks was meant to change.
        let locked = |p: &Self, id: &str| p.tracks.iter().any(|t| t.id == id && t.locked);
        for track in before.tracks.iter().filter(|t| t.locked) {
            let gone = !self.tracks.iter().any(|t| t.id == track.id);
            let clips = |p: &Self| p.on_track(&track.id).cloned().collect::<Vec<_>>();
            let code_changed = before.on_track(&track.id).any(|clip| {
                clip.content
                    .scene()
                    .is_some_and(|(name, _)| before.scenes.get(name) != self.scenes.get(name))
            });
            if gone || (locked(self, &track.id) && (clips(self) != clips(before) || code_changed)) {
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
        for (place, content) in self.contents() {
            if let Some(found) = content.color() {
                color(place.to_string(), found);
            }
            if let Some(style) = content.style() {
                let outline = style.outline.as_ref().map(|o| &o.color);
                let shadow = style.shadow.as_ref().map(|s| &s.color);
                for found in outline.into_iter().chain(shadow) {
                    color(place.to_string(), found);
                }
            }
        }
        wrong.extend(self.clips.iter().filter_map(|c| self.review_clip(c)));
        wrong.extend(self.overlaps(before));
        if let Some(cover) = &self.cover {
            wrong.extend(cover.layers.iter().filter_map(|l| self.review_layer(l)));
            // A video that got shorter is no mistake in its cover.
            let chosen = before.cover.as_ref().map(|c| c.frame) != Some(cover.frame);
            let (frame, has) = (cover.frame, self.end());
            if chosen && frame >= has {
                wrong.push(ReviewError::CoverFrame { frame, has });
            }
        }
        if self.post.title.contains(['\n', '\r']) {
            wrong.push(ReviewError::PostTitle);
        }
        wrong
    }

    /// All that is drawn or heard in the video and on its cover.
    fn contents(&self) -> impl Iterator<Item = (Place<'_>, &Content)> {
        let clips = self.clips.iter();
        let layers = self.cover.iter().flat_map(|c| &c.layers);
        clips
            .map(|c| (Place::Clip(&c.id), &c.content))
            .chain(layers.map(|l| (Place::Layer(&l.id), &l.content)))
    }

    fn fonts(&self) -> impl Iterator<Item = (Place<'_>, Option<&str>)> {
        self.contents()
            .filter_map(|(place, content)| match content {
                Content::Text { font, .. } => Some((place, font.as_deref())),
                _ => None,
            })
    }

    /// Whether a font of a text comes from a brand kit: those are no assets.
    pub fn is_brand_font(&self, hash: &str) -> bool {
        self.font_asset(hash).is_none()
    }

    /// The texts in a font of a brand kit, by the id of their clip or cover layer.
    pub fn branded(&self) -> impl Iterator<Item = (&str, &str)> {
        let fonts = self.fonts();
        fonts.filter_map(|(place, font)| {
            let hash = font.filter(|hash| self.is_brand_font(hash))?;
            Some((place.id(), hash))
        })
    }

    /// Takes texts out of the fonts of a brand kit. What is reviewed against this document may
    /// write them in another.
    pub fn release_fonts(&mut self, ids: &[impl AsRef<str>]) {
        let assets = &self.assets;
        let clips = self.clips.iter_mut().map(|c| (&c.id, &mut c.content));
        let layers = self.cover.iter_mut().flat_map(|c| &mut c.layers);
        for (id, content) in clips.chain(layers.map(|l| (&l.id, &mut l.content))) {
            let brand = content.font().is_some_and(|hash| {
                let asset = assets.iter().any(|asset| asset.font() == Some(hash));
                !asset
            });
            if brand && ids.iter().any(|known| known.as_ref() == id) {
                content.set_font(None);
            }
        }
    }

    /// The first frame after the last clip.
    fn end(&self) -> u32 {
        let end = self.clips.iter().map(Clip::end).max();
        end.unwrap_or(self.duration)
    }

    /// The video ends with its last clip. One without clips keeps its length.
    pub fn settle(&mut self) {
        self.duration = self.end();
    }

    fn review_clip(&self, clip: &Clip) -> Option<ReviewError> {
        let id = || clip.id.clone();
        let (numbers, sizes) = measures(&clip.content);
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
        if let Some(problem) = clip.content.style().and_then(TextStyle::problem) {
            return Some(ReviewError::Style {
                clip: id(),
                problem,
            });
        }
        let asset = clip.content.asset().and_then(|id| self.asset(id))?;
        // An asset knows which content shows it.
        let fits = asset.content(self.size.pixels());
        let same =
            |fits: &Content| std::mem::discriminant(fits) == std::mem::discriminant(&clip.content);
        if !fits.as_ref().is_some_and(same) {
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

    fn review_layer(&self, layer: &Layer) -> Option<ReviewError> {
        let (numbers, sizes) = measures(&layer.content);
        let asset = layer.content.asset().and_then(|id| self.asset(id));
        let problem = if !numbers.iter().chain(&sizes).all(|n| n.is_finite()) {
            "has a position that is not a number"
        } else if sizes.iter().any(|size| *size <= 0.0) {
            "needs a size above 0"
        } else if asset.is_some_and(|a| !matches!(a.media, Media::Image { .. })) {
            "shows an asset that is not an image"
        } else {
            layer.content.style().and_then(TextStyle::problem)?
        };
        Some(ReviewError::CoverLayer {
            layer: layer.id.clone(),
            problem,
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

/// The numbers of what is drawn: those that may be anything, and those that must be above 0.
fn measures(content: &Content) -> (Vec<f32>, Vec<f32>) {
    match content {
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
        }
        | Content::Scene {
            x,
            y,
            width,
            height,
            ..
        } => (vec![*x, *y], vec![*width, *height]),
        Content::Audio { .. } => Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Asset, Cover};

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
        let place = || "clip \"title\"".to_owned();
        set(&mut next, Some("a".repeat(64)));
        assert_eq!(next.review(&before), [ReviewError::UnknownFont(place())]);
        set(&mut before, Some("a".repeat(64)));
        assert!(next.review(&before).is_empty());
        set(&mut next, None);
        let lost = ReviewError::BrandFont {
            place: place(),
            id: "title".into(),
        };
        assert_eq!(next.review(&before), [lost]);
        // The person asked for it.
        before.release_fonts(&["counter"]);
        assert_eq!(next.review(&before).len(), 1);
        before.release_fonts(&["title"]);
        assert_eq!(next.review(&before), []);
        assert_eq!(before.branded().count(), 0);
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
                clip.content = p.assets[0].content(p.size.pixels()).unwrap();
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

    fn words(id: &str) -> Layer {
        let title = film().clip("title").unwrap().content.clone();
        Layer {
            id: id.into(),
            content: title,
        }
    }

    #[test]
    fn a_cover_and_a_post_may_be_written_and_mistakes_name_their_layer() {
        let cover = |change: fn(&mut Cover)| {
            move |p: &mut Project| {
                // The id of a clip, to tell the two apart in what is said.
                let layers = vec![words("title")];
                let cover = p.cover.insert(Cover {
                    frame: 299,
                    hide_text: true,
                    layers,
                });
                change(cover);
            }
        };
        assert!(after(cover(|_| {})).is_empty());
        for (change, told) in [
            (
                (|c| c.layers[0].content.set_color("white")) as fn(&mut Cover),
                "cover layer \"title\": \"white\" is not a colour",
            ),
            (
                |c| c.layers[0].content.set_font_size(0.0),
                "cover layer \"title\" needs a size",
            ),
            (
                |c| c.layers[0].content.shift([f32::NAN, 0.0]),
                "cover layer \"title\" has a position",
            ),
            (
                |c| {
                    c.layers[0].content = Content::Image {
                        asset: "sea".into(),
                        x: 0.0,
                        y: 0.0,
                        width: 10.0,
                        height: 10.0,
                    }
                },
                "cover layer \"title\" shows an asset that is not an image",
            ),
            (|c| c.frame = 300, "frame 300, but the video has 300"),
        ] {
            let wrong = one(cover(change));
            assert!(wrong.contains(told), "{wrong}");
        }
        assert!(after(|p| p.post.description = "Two\nlines".into()).is_empty());
        assert!(one(|p| p.post.title = "Two\nlines".into()).contains("one line"));
    }

    #[test]
    fn a_shorter_video_does_not_blame_its_cover() {
        let mut before = film();
        before.cover = Some(Cover {
            frame: 299,
            ..Cover::default()
        });
        let mut after = before.clone();
        after.clips.retain(|c| c.end() < 200);
        assert_eq!(after.review(&before), []);
        assert_eq!(after.cover, before.cover);
    }

    #[test]
    fn agents_preserve_the_fonts_of_a_cover() {
        let set = |p: &mut Project, font: Option<String>| {
            let layer = &mut p.cover.as_mut().unwrap().layers[0];
            if let Content::Text { font: current, .. } = &mut layer.content {
                *current = font;
            }
        };
        let mut plain = film();
        plain.cover = Some(Cover {
            layers: vec![words("headline")],
            ..Cover::default()
        });
        let mut branded = plain.clone();
        set(&mut branded, Some("a".repeat(64)));
        for (after, before) in [(&branded, &plain), (&plain, &branded)] {
            let wrong = after.review(before);
            assert_eq!(wrong.len(), 1, "{wrong:?}");
            assert!(wrong[0].to_string().starts_with("cover layer \"headline\""));
        }
        let mut released = branded.clone();
        released.release_fonts(&["headline"]);
        assert_eq!(plain.review(&released), []);
        // A new layer may use a font the project already has.
        let mut more = branded.clone();
        let mut copy = more.cover.as_ref().unwrap().layers[0].clone();
        copy.id = "second".into();
        more.cover.as_mut().unwrap().layers.push(copy);
        assert_eq!(more.review(&branded), []);
    }

    #[test]
    fn the_video_ends_with_its_last_clip() {
        let mut project = film();
        project.duration = 1;
        project.settle();
        assert_eq!(project.duration, film().duration);
    }
}
