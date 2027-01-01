//! Every change to a document is an [`Edit`]: the user's and, later, the agent's.

use std::sync::Arc;

use crate::{
    Asset, Clip, Content, Cover, DocumentError, Post, Project, Size, Track, is_scene_name,
};

/// Where a clip moves or is trimmed to.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub track: String,
    pub start: u32,
    pub duration: u32,
    /// Frames of its file before the first one used, see [`Content::from`].
    pub from: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    MoveTrack {
        track: String,
        to: usize,
    },
    Group {
        clips: Vec<String>,
        join: bool,
    },
    SetFolders(crate::MediaFolders),
    Rename {
        title: String,
    },
    /// Changes the aspect ratio. Everything keeps its distance to the middle of the frame, so
    /// going back to the old ratio restores the picture.
    SetSize {
        size: Size,
    },
    /// Moves or trims a clip.
    Place {
        clip: String,
        to: Placement,
    },
    /// Cuts a clip in two at a frame inside it. The second half gets the id `second`.
    Split {
        clip: String,
        at: u32,
        second: String,
    },
    Add {
        clip: Clip,
    },
    Remove {
        clip: String,
    },
    SetContent {
        clip: String,
        content: Content,
    },
    /// Sets the frames a clip fades in and out for.
    SetFade {
        clip: String,
        fade: [u32; 2],
    },
    /// Adds a file that is already in the project's folder.
    AddAsset {
        asset: Asset,
    },
    /// Removes an asset with the clips and cover layers that use it. The file stays.
    RemoveAsset {
        asset: String,
    },
    /// Replaces the track with the same id.
    SetTrack {
        track: Track,
    },
    /// Adds a track. `at` counts from the bottom; past the last is on top.
    AddTrack {
        track: Track,
        at: usize,
    },
    /// Removes a track and its clips.
    RemoveTrack {
        track: String,
    },
    /// Replaces the cover. `None` removes it.
    SetCover(Option<Cover>),
    /// Replaces the title and description for posting the video.
    SetPost(Post),
    /// Replaces the code of a scene. `None` removes it. Clips that show it stay.
    SetScene {
        name: String,
        source: Option<Arc<str>>,
    },
}

/// Why an edit was refused. The document is then unchanged.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum EditError {
    #[error("there is no clip {0:?}")]
    NoClip(String),
    #[error("there is no track {0:?}")]
    NoTrack(String),
    #[error("there is no asset {0:?}")]
    NoAsset(String),
    #[error("asset {0:?} already exists")]
    AssetExists(String),
    #[error(transparent)]
    Document(#[from] DocumentError),
    #[error("track {0:?} is locked")]
    Locked(String),
    #[error("clip {0:?} already exists")]
    ClipExists(String),
    #[error("track {0:?} already exists")]
    TrackExists(String),
    #[error("a clip needs a duration and must end before the last possible frame")]
    Times,
    #[error("frame {0} is not inside the clip")]
    CutOutside(u32),
}

impl Project {
    /// Applies one edit. A refused edit changes nothing.
    pub fn apply(&mut self, edit: Edit) -> Result<(), EditError> {
        let removing = matches!(
            &edit,
            Edit::Remove { .. } | Edit::RemoveAsset { .. } | Edit::RemoveTrack { .. }
        );
        match edit {
            Edit::MoveTrack { track, to } => {
                self.editable_track(&track)?;
                let at = self.track_index(&track).ok_or(EditError::NoTrack(track))?;
                let t = self.tracks.remove(at);
                self.tracks.insert(to.min(self.tracks.len()), t);
            }
            Edit::Group { clips, join } => {
                for id in &clips {
                    self.editable_clip(id)?;
                }
                let unique: std::collections::HashSet<_> = clips.iter().collect();
                if join && (clips.len() < 2 || unique.len() != clips.len()) {
                    return Err(DocumentError::InvalidGroup.into());
                }
                self.groups
                    .retain(|g| !g.iter().any(|id| unique.contains(id)));
                if join {
                    self.groups.push(clips);
                }
            }
            Edit::SetFolders(folders) => {
                folders.check(&self.assets.iter().map(|a| a.id.as_str()).collect())?;
                self.folders = folders;
            }
            Edit::Rename { title } => self.title = title,
            Edit::SetSize { size } => {
                let (old, new) = (self.size.pixels(), size.pixels());
                let by = [0, 1].map(|i| (new[i] as f32 - old[i] as f32) / 2.0);
                for clip in &mut self.clips {
                    clip.content.shift(by);
                }
                for layer in self.cover.iter_mut().flat_map(|c| &mut c.layers) {
                    layer.content.shift(by);
                }
                self.size = size;
            }
            Edit::Place { clip, to } => {
                let index = self.editable_clip(&clip)?;
                self.editable_track(&to.track)?;
                check_times(to.start, to.duration)?;
                let clip = &mut self.clips[index];
                (clip.track, clip.start, clip.duration) = (to.track, to.start, to.duration);
                clip.content.set_from(to.from);
                clip.fade = clip.fade.map(|n| n.min(clip.duration));
            }
            Edit::Split { clip, at, second } => {
                let index = self.editable_clip(&clip)?;
                self.check_new_id(&second)?;
                let first = &mut self.clips[index];
                if !first.contains(at) || at == first.start {
                    return Err(EditError::CutOutside(at));
                }
                if let Some(group) = self.groups.iter_mut().find(|g| g.contains(&clip)) {
                    group.push(second.clone());
                }
                let half = first.cut(at, second);
                self.clips.insert(index + 1, half);
            }
            Edit::Add { clip } => {
                self.check_new_id(&clip.id)?;
                self.editable_track(&clip.track)?;
                check_times(clip.start, clip.duration)?;
                self.check_asset(&clip.content)?;
                self.clips.push(clip);
            }
            Edit::Remove { clip } => {
                let index = self.editable_clip(&clip)?;
                self.clips.remove(index);
            }
            Edit::SetContent { clip, content } => {
                let index = self.editable_clip(&clip)?;
                self.check_asset(&content)?;
                self.clips[index].content = content;
            }
            Edit::SetFade { clip, fade } => {
                let index = self.editable_clip(&clip)?;
                self.clips[index].fade = fade.map(|n| n.min(self.clips[index].duration));
            }
            Edit::AddAsset { asset } => {
                if self.asset(&asset.id).is_some() {
                    return Err(EditError::AssetExists(asset.id));
                }
                asset.check()?;
                self.assets.push(asset);
            }
            Edit::RemoveAsset { asset } => {
                if self.asset(&asset).is_none() {
                    return Err(EditError::NoAsset(asset));
                }
                if let Some(clip) = self.uses(&asset).find(|c| self.is_locked(&c.track)) {
                    return Err(EditError::Locked(clip.track.clone()));
                }
                // The words stay, in the app's own font.
                if let Some(font) = self.asset(&asset).and_then(Asset::font).map(str::to_owned) {
                    let layers = self.cover.iter_mut().flat_map(|c| &mut c.layers);
                    let layers = layers.map(|l| &mut l.content);
                    for content in self.clips.iter_mut().map(|c| &mut c.content).chain(layers) {
                        if content.font() == Some(&font) {
                            content.set_font(None);
                        }
                        content.forget_font(&asset);
                    }
                }
                self.clips.retain(|c| !c.content.uses(&asset));
                if let Some(cover) = &mut self.cover {
                    cover.layers.retain(|l| l.content.asset() != Some(&asset));
                }
                self.assets.retain(|a| a.id != asset);
                self.folders.members.remove(&asset);
            }
            Edit::SetTrack { track } => {
                let Some(old) = self.tracks.iter_mut().find(|t| t.id == track.id) else {
                    return Err(EditError::NoTrack(track.id));
                };
                *old = track;
            }
            Edit::AddTrack { track, at } => {
                if self.track_index(&track.id).is_some() {
                    return Err(EditError::TrackExists(track.id));
                }
                self.tracks.insert(at.min(self.tracks.len()), track);
            }
            Edit::RemoveTrack { track } => {
                self.editable_track(&track)?;
                self.tracks.retain(|t| t.id != track);
                self.clips.retain(|c| c.track != track);
            }
            Edit::SetCover(cover) => {
                if let Some(cover) = &cover {
                    cover.check(&self.assets.iter().map(|a| a.id.as_str()).collect())?;
                }
                self.cover = cover;
            }
            Edit::SetPost(post) => self.post = post,
            Edit::SetScene { name, source } => {
                if !is_scene_name(&name) {
                    return Err(DocumentError::SceneName(name).into());
                }
                if let Some(track) = self.locks_scene(&name) {
                    return Err(EditError::Locked(track.into()));
                }
                match source {
                    Some(source) => self.scenes.insert(name, source),
                    None => self.scenes.remove(&name),
                };
            }
        }
        if removing && !self.groups.is_empty() {
            let live: std::collections::HashSet<_> = self.clips.iter().map(|c| &c.id).collect();
            self.groups.retain_mut(|g| {
                g.retain(|id| live.contains(id));
                g.len() >= 2
            });
        }
        self.settle();
        Ok(())
    }

    /// The locked track with a clip that shows a scene.
    pub(crate) fn locks_scene(&self, name: &str) -> Option<&str> {
        let shows = |c: &&Clip| c.content.scene().is_some_and(|(scene, _)| scene == name);
        let mut clips = self.clips.iter().filter(shows);
        let clip = clips.find(|c| self.is_locked(&c.track))?;
        Some(&clip.track)
    }

    fn editable_clip(&self, id: &str) -> Result<usize, EditError> {
        let index = self
            .clips
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| EditError::NoClip(id.into()))?;
        self.editable_track(&self.clips[index].track)?;
        Ok(index)
    }

    fn editable_track(&self, id: &str) -> Result<(), EditError> {
        match self.tracks.iter().find(|t| t.id == id) {
            None => Err(EditError::NoTrack(id.into())),
            Some(track) if track.locked => Err(EditError::Locked(id.into())),
            Some(_) => Ok(()),
        }
    }

    fn check_asset(&self, content: &Content) -> Result<(), EditError> {
        match content.asset().filter(|id| self.asset(id).is_none()) {
            Some(id) => Err(EditError::NoAsset(id.into())),
            None => Ok(()),
        }
    }

    fn check_new_id(&self, id: &str) -> Result<(), EditError> {
        match self.clips.iter().any(|c| c.id == id) {
            true => Err(EditError::ClipExists(id.into())),
            false => Ok(()),
        }
    }
}

impl Clip {
    /// Shortens this clip to end before `at` and returns the rest. The picture stays the same,
    /// except that a fade the cut goes through loses its second part.
    fn cut(&mut self, at: u32, id: String) -> Clip {
        if let Content::Scene {
            source_duration,
            from,
            ..
        } = &mut self.content
        {
            source_duration.get_or_insert_with(|| from.saturating_add(self.duration));
        }
        let length = at - self.start;
        let mut second = Clip {
            id,
            start: at,
            duration: self.duration - length,
            ..self.clone()
        };
        second
            .content
            .set_from(self.content.from().saturating_add(length));
        second.motion[0] = self.offset_at(at);
        second.fade[0] = 0;
        self.motion[1] = self.offset_at(at - 1);
        self.duration = length;
        self.fade[1] = 0;
        self.fade[0] = self.fade[0].min(length);
        second.fade[1] = second.fade[1].min(second.duration);
        second
    }
}

fn check_times(start: u32, duration: u32) -> Result<(), EditError> {
    match duration > 0 && start.checked_add(duration).is_some() {
        true => Ok(()),
        false => Err(EditError::Times),
    }
}

#[cfg(test)]
mod timeline_tests {
    use super::*;
    #[test]
    fn old_and_grouped_documents_round_trip_through_split_and_removal() {
        let old = Project::demo();
        let json = serde_json::to_string(&old).unwrap();
        assert!(!json.contains("groups"));
        let mut p: Project = serde_json::from_str(&json).unwrap();
        p.apply(Edit::Group {
            clips: vec!["title".into(), "subtitle".into()],
            join: true,
        })
        .unwrap();
        p.apply(Edit::Split {
            clip: "title".into(),
            at: 16,
            second: "remainder".into(),
        })
        .unwrap();
        assert_eq!(p.groups[0].len(), 3);
        assert!(p.clip("title").unwrap().fade[0] <= 1);
        let saved = serde_json::to_string(&p).unwrap();
        let mut p: Project = serde_json::from_str(&saved).unwrap();
        p.check().unwrap();
        p.apply(Edit::Remove {
            clip: "title".into(),
        })
        .unwrap();
        assert_eq!(p.groups[0], ["subtitle", "remainder"]);
        p.apply(Edit::RemoveTrack {
            track: "titles".into(),
        })
        .unwrap();
        assert!(p.groups.is_empty());
        p.check().unwrap();
    }
    #[test]
    fn invalid_group_and_locked_reorder_are_atomic() {
        let mut p = Project::demo();
        p.tracks[2].locked = true;
        let before = p.clone();
        assert!(
            p.apply(Edit::Group {
                clips: vec!["title".into(), "subtitle".into()],
                join: true
            })
            .is_err()
        );
        assert!(
            p.apply(Edit::MoveTrack {
                track: "titles".into(),
                to: 0
            })
            .is_err()
        );
        assert_eq!(before, p);
        p.tracks[2].locked = false;
        p.apply(Edit::MoveTrack {
            track: "titles".into(),
            to: 0,
        })
        .unwrap();
        assert_eq!(p.tracks[0].id, "titles");
        assert_eq!(p.clips, before.clips);
        p.groups.push(vec!["title".into(), "title".into()]);
        assert_eq!(p.check(), Err(DocumentError::InvalidGroup));
    }
}
