//! What goes with the video when it is posted: a cover, a title and a description.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{Content, DocumentError, Files};

/// A picture made of one frame of the video with layers over it. It keeps no copy of the frame, so
/// editing what the frame shows changes the cover too.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cover {
    /// Stays when the video gets shorter. Past the end, the last frame is meant.
    pub frame: u32,
    /// Leaves the video's own text out of the frame.
    #[serde(default)]
    pub hide_text: bool,
    /// Bottom to top, like tracks.
    #[serde(default)]
    pub layers: Vec<Layer>,
}

/// Part of a cover. It stands still, so only some kinds of content can be one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: String,
    pub content: Content,
}

/// The words of a post on a social network. Its title is not that of the project, which names it
/// in lists and exported files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Post {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
}

/// How much of what a network takes a post uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    pub name: &'static str,
    pub used: usize,
    pub most: usize,
}

impl Limit {
    /// How much there is too much of.
    pub fn over(&self) -> usize {
        self.used.saturating_sub(self.most)
    }
}

impl Post {
    /// The title and the description as one text, for networks that have a single field.
    pub fn caption(&self) -> String {
        let parts = [self.title.trim(), self.description.trim()];
        parts
            .map(str::to_owned)
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// What the networks take, as their help pages say. All count what would be pasted.
    pub fn limits(&self) -> [Limit; 3] {
        let limit = |name, text: &str, most| Limit {
            name,
            used: length(text),
            most,
        };
        [
            limit("YouTube title", &self.title, 100),
            limit("YouTube description", &self.description, 5000),
            limit("TikTok, Instagram", &self.caption(), 2200),
        ]
    }
}

/// Characters of a text without the space around it. TikTok counts UTF-16 units. The others only
/// say "characters", of which there are never more than that.
fn length(text: &str) -> usize {
    text.trim().encode_utf16().count()
}

impl Cover {
    pub(crate) fn check(&self, assets: &HashSet<&str>) -> Result<(), DocumentError> {
        let mut layers = HashSet::new();
        for Layer { id, content } in &self.layers {
            if !layers.insert(id.as_str()) {
                return Err(DocumentError::DuplicateId(id.clone()));
            }
            match content {
                Content::Text { font, .. } => {
                    if let Some(hash) = font {
                        Files::font_name(hash)?;
                    }
                }
                Content::Rect { .. } | Content::Glow { .. } | Content::Image { .. } => {}
                Content::FrameCounter { .. } | Content::Video { .. } | Content::Audio { .. } => {
                    return Err(DocumentError::CoverLayer(id.clone()));
                }
            }
            if let Some(asset) = content.asset().filter(|a| !assets.contains(a)) {
                return Err(DocumentError::MissingCoverAsset {
                    layer: id.clone(),
                    asset: asset.into(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(title: &str, description: &str) -> Post {
        Post {
            title: title.into(),
            description: description.into(),
        }
    }

    #[test]
    fn a_caption_has_no_gap_for_what_is_missing() {
        assert_eq!(post(" Tea ", "Hot.\n#tea\n").caption(), "Tea\n\nHot.\n#tea");
        assert_eq!(post("Tea", " ").caption(), "Tea");
        assert_eq!(post("", "Hot.").caption(), "Hot.");
        assert_eq!(post("", "").caption(), "");
    }

    #[test]
    fn limits_count_what_would_be_pasted() {
        let used = |post: Post| post.limits().map(|l| l.used);
        assert_eq!(used(post("", "")), [0, 0, 0]);
        // Marks above letters cost nothing extra, an emoji counts twice.
        assert_eq!(used(post("Trà đá ", "Mát 🧊\n")), [6, 6, 14]);
    }

    #[test]
    fn only_what_is_past_a_limit_is_over_it() {
        let over = |post: Post| post.limits().map(|l| l.over());
        assert_eq!(over(post(&"a".repeat(100), &"b".repeat(2098))), [0, 0, 0]);
        assert_eq!(over(post(&"a".repeat(101), &"b".repeat(2098))), [1, 0, 1]);
        assert_eq!(over(post("", &"b".repeat(5003))), [0, 3, 2803]);
    }
}
