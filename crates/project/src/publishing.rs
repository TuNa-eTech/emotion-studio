//! What goes with the video when it is posted: a cover, a title and a description.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{Clip, Content, DocumentError, Files, Project, Track};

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

/// Before the id of a clip in a cover's scene, so that layers and the video's clips differ.
const LAYER: &str = "layer:";
const VIDEO: &str = "video:";

impl Project {
    /// The cover as a document of its own: the video, which cannot be edited there, below the
    /// layers. Draw it at [`Self::cover_frame`]. What draws and edits videos can do so with it.
    pub fn cover_scene(&self) -> Self {
        let mut scene = self.clone();
        let cover = scene.cover.take().unwrap_or_default();
        scene.groups.clear();
        for track in &mut scene.tracks {
            track.locked = true;
        }
        scene.clips.retain(|clip| match clip.content {
            Content::Text { .. } => !cover.hide_text,
            _ => clip.content.is_drawn(),
        });
        for clip in &mut scene.clips {
            clip.id.insert_str(0, VIDEO);
        }
        let track = self.free_ids("cover").next().expect("ids do not run out");
        scene.tracks.push(Track {
            id: track.clone(),
            name: "Cover".into(),
            ..Track::default()
        });
        scene
            .clips
            .extend(cover.layers.into_iter().map(|layer| Clip {
                id: Layer::clip(&layer.id),
                track: track.clone(),
                label: layer.content.text().unwrap_or(&layer.id).to_owned(),
                start: 0,
                duration: self.duration,
                content: layer.content,
                motion: [[0.0; 2]; 2],
                fade: [0; 2],
            }));
        scene
    }

    /// The frame under the cover's layers, if there is a cover.
    pub fn cover_frame(&self) -> Option<u32> {
        let last = self.duration.saturating_sub(1);
        self.cover.as_ref().map(|cover| cover.frame.min(last))
    }
}

impl Layer {
    /// The id of a layer's clip in [`Project::cover_scene`].
    pub fn clip(id: &str) -> String {
        format!("{LAYER}{id}")
    }

    /// The layers in a scene, as they were changed there.
    pub fn of_scene(scene: &Project) -> Vec<Self> {
        let layer = |clip: &Clip| {
            Some(Self {
                id: clip.id.strip_prefix(LAYER)?.into(),
                content: clip.content.clone(),
            })
        };
        scene.clips.iter().filter_map(layer).collect()
    }
}

impl Cover {
    /// Adds a layer above the others and returns its id.
    pub fn add(&mut self, content: Content) -> String {
        let free = |id: &String| self.layers.iter().all(|l| l.id != *id);
        let mut ids = (1..).map(|n| format!("layer-{n}"));
        let id = ids.find(free).expect("ids do not run out");
        self.layers.push(Layer {
            id: id.clone(),
            content,
        });
        id
    }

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
                Content::FrameCounter { .. }
                | Content::Video { .. }
                | Content::Audio { .. }
                | Content::Scene { .. } => {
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

    fn covered() -> Project {
        let mut project = Project::demo();
        let mut cover = Cover {
            frame: 75,
            ..Cover::default()
        };
        // Named like a clip of the video.
        let content = project.clip("title").unwrap().content.clone();
        for id in ["title", "layer-1"] {
            cover.layers.push(Layer {
                id: id.into(),
                content: content.clone(),
            });
        }
        project.cover = Some(cover);
        project
    }

    #[test]
    fn a_scene_draws_the_layers_over_the_video_and_keeps_it_out_of_reach() {
        let mut project = covered();
        let scene = project.cover_scene();
        assert_eq!(scene.check(), Ok(()));
        assert_eq!(scene.duration, project.duration);
        let drawn = |scene: &Project| -> Vec<(String, bool)> {
            let clips = scene.visible_at(75);
            clips
                .map(|c| (c.id.clone(), scene.is_locked(&c.track)))
                .collect()
        };
        let mut expected: Vec<_> = project
            .visible_at(75)
            .map(|c| (format!("video:{}", c.id), true))
            .collect();
        expected.push(("layer:title".into(), false));
        expected.push(("layer:layer-1".into(), false));
        assert_eq!(drawn(&scene), expected);

        project.cover.as_mut().unwrap().hide_text = true;
        let scene = project.cover_scene();
        let words = |c: &&Clip| c.content.text().is_some();
        assert!(
            scene
                .clips
                .iter()
                .filter(words)
                .all(|c| c.id.starts_with("layer:"))
        );
        assert_eq!(scene.clips.iter().filter(words).count(), 2);
    }

    #[test]
    fn layers_come_back_from_a_scene_as_they_were_changed_there() {
        let project = covered();
        let mut layers = project.cover.clone().unwrap().layers;
        let mut scene = project.cover_scene();
        assert_eq!(Layer::of_scene(&scene), layers);

        layers[1].content.set_text("Tea");
        let edit = crate::Edit::SetContent {
            clip: Layer::clip("layer-1"),
            content: layers[1].content.clone(),
        };
        scene.apply(edit).unwrap();
        assert_eq!(Layer::of_scene(&scene), layers);
        // Without a cover there is just the video.
        assert_eq!(Layer::of_scene(&Project::demo().cover_scene()), []);
    }

    #[test]
    fn a_new_layer_is_on_top_with_an_id_of_its_own() {
        let mut cover = covered().cover.unwrap();
        let content = cover.layers[0].content.clone();
        assert_eq!(cover.add(content), "layer-2");
        assert_eq!(cover.layers[2].id, "layer-2");
    }

    #[test]
    fn past_the_end_the_last_frame_is_meant() {
        let mut project = covered();
        assert_eq!(project.cover_frame(), Some(75));
        project.duration = 50;
        assert_eq!(project.cover_frame(), Some(49));
        project.cover = None;
        assert_eq!(project.cover_frame(), None);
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
