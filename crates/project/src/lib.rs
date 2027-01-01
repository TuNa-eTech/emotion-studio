//! The project document: plain data, with no dependency on the UI or on fframes.
//!
//! Times are whole frames at [`Project::fps`]. Positions and sizes are in composition pixels.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

mod arrange;
mod asset;
mod content;
mod demo;
mod edit;
mod folders;
pub use folders::MediaFolders;
mod history;
mod publishing;
mod review;
mod scene;
pub mod template;
mod text;

pub use arrange::{Gesture, Spot};
pub use asset::{Asset, Files, Media};
pub use edit::{Edit, EditError, Placement};
pub use history::{Author, History};
pub use publishing::{Cover, Layer, Limit, Post};
pub use review::ReviewError;
pub use scene::{OURS, Prop, Props, Scenes, crate_files, is_scene_name};
pub use text::{Align, Outline, Shadow, TextStyle};

/// The document version this code writes. Raise it when older code would misread the file.
/// 2 added assets, 3 added logical media folders, 4 added project-local text fonts, 5 adds the
/// cover and the post, 6 adds scenes written in Rust, 7 preserves their timing through cuts, 8 adds
/// fonts and documents to the assets, 9 adds styles and lines to text.
pub const VERSION: u32 = 9;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub title: String,
    pub size: Size,
    pub fps: u32,
    /// Edits to clips keep it at the end of the last clip.
    pub duration: u32,
    pub background: String,
    /// Bottom to top: later tracks draw over earlier ones.
    pub tracks: Vec<Track>,
    pub clips: Vec<Clip>,
    /// Disjoint sets of clip IDs selected and moved together. Older projects have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Vec<String>>,
    #[serde(default)]
    pub assets: Vec<Asset>,
    #[serde(default)]
    pub folders: MediaFolders,
    /// `None` until one is made. Older projects have none.
    #[serde(default)]
    pub cover: Option<Cover>,
    #[serde(default)]
    pub post: Post,
    /// Files of their own in the project's folder, not a part of `project.json`.
    #[serde(skip)]
    pub scenes: Scenes,
}

/// The frame's aspect ratio. A closed list, because fframes needs each size at compile time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Size {
    #[default]
    #[serde(rename = "16:9")]
    Landscape,
    #[serde(rename = "9:16")]
    Portrait,
    #[serde(rename = "1:1")]
    Square,
    #[serde(rename = "4:5")]
    Feed,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub name: String,
    /// Its clips are not drawn.
    #[serde(default)]
    pub hidden: bool,
    /// Its clips make no sound.
    #[serde(default)]
    pub muted: bool,
    /// Its clips cannot be edited.
    #[serde(default)]
    pub locked: bool,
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
    /// Frames spent fading in and fading out, picture and sound.
    pub fade: [u32; 2],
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
        /// `x` is the middle of its box and `y` where its first line stands.
        text: String,
        /// SHA-256 of the verified project-local font. Absent means bundled Inter.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        font: Option<String>,
        #[serde(default, skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    /// Prints the composition frame, to check that preview and export agree.
    FrameCounter {
        x: f32,
        y: f32,
        size: f32,
        fill: String,
    },
    Image {
        asset: String,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
    Video {
        asset: String,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        /// Frames of the file before the first one shown.
        from: u32,
        /// 1 is the file's own.
        volume: f32,
    },
    Audio {
        asset: String,
        from: u32,
        volume: f32,
    },
    /// Draws a scene written in Rust, which has the size of the composition, into a box.
    Scene {
        /// Its name in [`Project::scenes`].
        scene: String,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        /// Frames of the scene before the first one shown.
        #[serde(default)]
        from: u32,
        /// Original time base of a split scene. Absent on unsplit and version 6 clips.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_duration: Option<u32>,
        /// What the scene asks for: colours, numbers, words and ids of assets.
        #[serde(default)]
        props: Props,
    },
}

/// Why a document cannot be used.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum DocumentError {
    #[error(
        "a group needs at least two existing clips and every clip may belong to just one group"
    )]
    InvalidGroup,
    #[error("version {0} is newer than this app, which reads up to {VERSION}")]
    Newer(u32),
    #[error("fps and duration must be at least 1")]
    Empty,
    #[error("two tracks, clips, assets or cover layers share the id {0:?}")]
    DuplicateId(String),
    #[error("clip {clip:?} is on the missing track {track:?}")]
    MissingTrack { clip: String, track: String },
    #[error("clip {clip:?} uses the missing asset {asset:?}")]
    MissingAsset { clip: String, asset: String },
    #[error("cover layer {layer:?} uses the missing asset {asset:?}")]
    MissingCoverAsset { layer: String, asset: String },
    #[error("cover layer {0:?} must be a Text, Rect, Glow or Image")]
    CoverLayer(String),
    #[error("{0:?} is not the name of a file in the project's folder")]
    BadFile(String),
    #[error("Invalid media folder or membership: {0}")]
    Folder(String),
    #[error("{0:?} cannot be the name of a scene: use up to 40 of a-z, 0-9 and _")]
    SceneName(String),
    #[error("clip {0:?} has no duration or ends too late")]
    ClipTimes(String),
}

impl Project {
    /// An empty ten second project with one track.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            version: VERSION,
            title: title.into(),
            size: Size::default(),
            fps: 30,
            duration: 300,
            background: "#000000".into(),
            tracks: vec![Track {
                id: "track-1".into(),
                name: "Track 1".into(),
                ..Track::default()
            }],
            clips: Vec::new(),
            groups: vec![],
            assets: Vec::new(),
            folders: MediaFolders::default(),
            cover: None,
            post: Post::default(),
            scenes: Scenes::new(),
        }
    }

    /// Checks what the rest of the code relies on. Call it on every document from outside.
    pub fn check(&self) -> Result<(), DocumentError> {
        if self.version > VERSION {
            return Err(DocumentError::Newer(self.version));
        }
        if self.fps == 0 || self.duration == 0 {
            return Err(DocumentError::Empty);
        }
        let mut tracks = HashSet::new();
        for track in &self.tracks {
            if !tracks.insert(track.id.as_str()) {
                return Err(DocumentError::DuplicateId(track.id.clone()));
            }
        }
        let mut assets = HashSet::new();
        for asset in &self.assets {
            if !assets.insert(asset.id.as_str()) {
                return Err(DocumentError::DuplicateId(asset.id.clone()));
            }
            asset.check()?;
        }
        if let Some(name) = self.scenes.keys().find(|name| !is_scene_name(name)) {
            return Err(DocumentError::SceneName(name.clone()));
        }
        self.folders.check(&assets)?;
        if let Some(cover) = &self.cover {
            cover.check(&assets)?;
        }
        let mut clips = HashSet::new();
        for clip in &self.clips {
            if !clips.insert(clip.id.as_str()) {
                return Err(DocumentError::DuplicateId(clip.id.clone()));
            }
            if !tracks.contains(clip.track.as_str()) {
                return Err(DocumentError::MissingTrack {
                    clip: clip.id.clone(),
                    track: clip.track.clone(),
                });
            }
            if let Content::Text {
                font: Some(hash), ..
            } = &clip.content
            {
                Files::font_name(hash)?;
            }
            if let Content::Scene { scene, .. } = &clip.content
                && !is_scene_name(scene)
            {
                return Err(DocumentError::SceneName(scene.clone()));
            }
            if let Some(asset) = clip.content.asset().filter(|a| !assets.contains(a)) {
                return Err(DocumentError::MissingAsset {
                    clip: clip.id.clone(),
                    asset: asset.into(),
                });
            }
            if clip.duration == 0 || clip.start.checked_add(clip.duration).is_none() {
                return Err(DocumentError::ClipTimes(clip.id.clone()));
            }
        }
        let mut grouped = HashSet::new();
        if self.groups.iter().any(|g| {
            g.len() < 2
                || g.iter()
                    .any(|id| !clips.contains(id.as_str()) || !grouped.insert(id))
        }) {
            return Err(DocumentError::InvalidGroup);
        }
        Ok(())
    }

    /// Brings a document of an older version up to this one. It looks the same as before.
    pub fn upgrade(&mut self) {
        if self.version < 9 {
            let clips = self.clips.iter_mut().map(|clip| &mut clip.content);
            let layers = self.cover.iter_mut().flat_map(|cover| &mut cover.layers);
            for content in clips.chain(layers.map(|layer| &mut layer.content)) {
                content.join_lines();
            }
        }
        self.version = VERSION;
    }

    /// Clips on screen at `frame`, in drawing order.
    pub fn visible_at(&self, frame: u32) -> impl Iterator<Item = &Clip> {
        self.tracks
            .iter()
            .filter(|track| !track.hidden)
            .flat_map(|track| self.clips.iter().filter(|clip| clip.track == track.id))
            .filter(move |clip| clip.contains(frame))
    }
}

impl Clip {
    /// The first frame after the clip.
    pub fn end(&self) -> u32 {
        self.start.saturating_add(self.duration)
    }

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
        let local = frame.saturating_sub(self.start);
        let left = self.duration.saturating_sub(local);
        let ramp = |frames: u32, over: u32| match over {
            0 => 1.0,
            _ => (frames as f32 / over as f32).min(1.0),
        };
        let [fade_in, fade_out] = self.fade;
        ramp(local + 1, fade_in).min(ramp(left, fade_out))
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
    fn a_hidden_track_is_not_drawn() {
        let mut project = Project::demo();
        assert!(project.visible_at(75).any(|c| c.track == "titles"));
        let titles = project.tracks.iter_mut().find(|t| t.id == "titles");
        titles.unwrap().hidden = true;
        assert!(!project.visible_at(75).any(|c| c.track == "titles"));
    }

    #[test]
    fn check_accepts_good_documents_and_names_what_is_wrong() {
        assert_eq!(Project::demo().check(), Ok(()));
        assert_eq!(Project::new("x").check(), Ok(()));

        let broken = |change: fn(&mut Project)| {
            let mut project = Project::demo();
            change(&mut project);
            project.check().unwrap_err()
        };
        assert_eq!(
            broken(|p| p.version = VERSION + 1),
            DocumentError::Newer(VERSION + 1)
        );
        assert_eq!(broken(|p| p.fps = 0), DocumentError::Empty);
        assert_eq!(
            broken(|p| p.clips[1].id = "glow".into()),
            DocumentError::DuplicateId("glow".into())
        );
        assert!(matches!(
            broken(|p| p.clips[0].track = "nope".into()),
            DocumentError::MissingTrack { .. }
        ));
        assert_eq!(
            broken(|p| p.clips[0].start = u32::MAX),
            DocumentError::ClipTimes("glow".into())
        );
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
