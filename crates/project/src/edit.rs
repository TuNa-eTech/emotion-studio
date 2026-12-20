//! Every change to a document is an [`Edit`]: the user's and, later, the agent's.

use crate::{Clip, Content, Project, Size, Track};

/// Where a clip moves or is trimmed to.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub track: String,
    pub start: u32,
    pub duration: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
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
    /// Replaces the track with the same id.
    SetTrack {
        track: Track,
    },
    /// Adds a track above all others.
    AddTrack {
        track: Track,
    },
    /// Removes a track and its clips.
    RemoveTrack {
        track: String,
    },
}

/// Why an edit was refused. The document is then unchanged.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum EditError {
    #[error("there is no clip {0:?}")]
    NoClip(String),
    #[error("there is no track {0:?}")]
    NoTrack(String),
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
        match edit {
            Edit::Rename { title } => self.title = title,
            Edit::SetSize { size } => {
                let (old, new) = (self.size.pixels(), size.pixels());
                let by = [0, 1].map(|i| (new[i] as f32 - old[i] as f32) / 2.0);
                for clip in &mut self.clips {
                    clip.content.shift(by);
                }
                self.size = size;
            }
            Edit::Place { clip, to } => {
                let index = self.editable_clip(&clip)?;
                self.editable_track(&to.track)?;
                check_times(to.start, to.duration)?;
                let clip = &mut self.clips[index];
                (clip.track, clip.start, clip.duration) = (to.track, to.start, to.duration);
            }
            Edit::Split { clip, at, second } => {
                let index = self.editable_clip(&clip)?;
                self.check_new_id(&second)?;
                let first = &mut self.clips[index];
                if !first.contains(at) || at == first.start {
                    return Err(EditError::CutOutside(at));
                }
                let half = first.cut(at, second);
                self.clips.insert(index + 1, half);
            }
            Edit::Add { clip } => {
                self.check_new_id(&clip.id)?;
                self.editable_track(&clip.track)?;
                check_times(clip.start, clip.duration)?;
                self.clips.push(clip);
            }
            Edit::Remove { clip } => {
                let index = self.editable_clip(&clip)?;
                self.clips.remove(index);
            }
            Edit::SetContent { clip, content } => {
                let index = self.editable_clip(&clip)?;
                self.clips[index].content = content;
            }
            Edit::SetTrack { track } => {
                let Some(old) = self.tracks.iter_mut().find(|t| t.id == track.id) else {
                    return Err(EditError::NoTrack(track.id));
                };
                *old = track;
            }
            Edit::AddTrack { track } => {
                if self.track_index(&track.id).is_some() {
                    return Err(EditError::TrackExists(track.id));
                }
                self.tracks.push(track);
            }
            Edit::RemoveTrack { track } => {
                self.editable_track(&track)?;
                self.tracks.retain(|t| t.id != track);
                self.clips.retain(|c| c.track != track);
            }
        }
        // The video ends with its last clip. One without clips keeps its length.
        if let Some(end) = self.clips.iter().map(Clip::end).max() {
            self.duration = end;
        }
        Ok(())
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
        let length = at - self.start;
        let mut second = Clip {
            id,
            start: at,
            duration: self.duration - length,
            ..self.clone()
        };
        second.motion[0] = self.offset_at(at);
        second.fade[0] = 0;
        self.motion[1] = self.offset_at(at - 1);
        self.duration = length;
        self.fade[1] = 0;
        second
    }
}

fn check_times(start: u32, duration: u32) -> Result<(), EditError> {
    match duration > 0 && start.checked_add(duration).is_some() {
        true => Ok(()),
        false => Err(EditError::Times),
    }
}
