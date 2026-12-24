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
