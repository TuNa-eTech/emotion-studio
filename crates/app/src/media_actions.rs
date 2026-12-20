//! What the media panel, dropped files and the volume panel do.

use std::path::PathBuf;

use emotion_project::{Asset, Clip, Content, Edit, Media, Project, Spot, Track};
use rune::{FileDialogOptions, Tx};

use crate::actions::free_track_name;
use crate::importer::{Done, IMAGES, SOUNDS, Then, VIDEOS};
use crate::media::Held;
use crate::projects::count;
use crate::studio::Studio;
use crate::timeline::Landing;

/// How long a picture stays, in seconds.
const STILL: u32 = 5;

impl Studio {
    // Bringing files in

    pub fn choose_media(&mut self, then: Then, tx: &mut Tx) {
        let all: Vec<&str> = [&VIDEOS[..], &IMAGES[..], &SOUNDS[..]].concat();
        let options = FileDialogOptions {
            title: "Import media".into(),
            confirm_label: Some("Import".into()),
            ..FileDialogOptions::default()
        };
        tx.open_files(
            options.filter("Video, images and audio", &all),
            move |s: &mut Studio, answer, _| match answer {
                Ok(files) => s.import(files.unwrap_or_default(), then.clone()),
                Err(error) => tracing::warn!(%error, "no open dialog"),
            },
        );
    }

    pub fn import(&mut self, files: Vec<PathBuf>, then: Then) {
        if files.is_empty() || self.locked() {
            return;
        }
        self.media.problem = None;
        let fps = self.history.project().fps;
        let project = self.projects.open.clone();
        self.media.importer.import(&project, fps, files, then);
        self.finish_if_headless();
    }

    /// A snapshot shows the files, and what was made from them.
    fn finish_if_headless(&mut self) {
        if rune::is_headless() {
            for _ in 0..2 {
                self.media.importer.flush();
                self.poll_media();
            }
        }
    }

    /// Takes in what the importer finished. Returns whether something on screen changed.
    pub fn poll_media(&mut self) -> bool {
        let done: Vec<Done> = self.media.importer.done().collect();
        let news = !done.is_empty();
        for done in done {
            match done {
                Done::Imported {
                    project,
                    assets,
                    failed,
                    then,
                } => {
                    self.media.importer.waiting -= 1;
                    // The user may have gone to another project meanwhile.
                    if project == self.projects.open {
                        self.take_in(assets, &failed, then);
                    }
                }
                Done::Restored {
                    project,
                    asset,
                    same,
                } => {
                    self.media.importer.waiting -= 1;
                    if project == self.projects.open {
                        self.is_back(&asset, same);
                    }
                }
                Done::Peaks { asset, peaks } => self.media.set_peaks(asset, peaks),
                Done::Light { asset, made } => {
                    if made && self.history.project().uses(&asset).next().is_some() {
                        self.engine.reload();
                        self.wait_if_headless(self.engine.frame());
                    }
                }
            }
        }
        news || self.media.importer.is_copying()
    }

    fn take_in(&mut self, assets: Vec<Asset>, failed: &[(String, String)], then: Then) {
        match failed {
            [] => {}
            [(name, why)] => self
                .media
                .complain(format!("Couldn't import {name}: {why}.")),
            [(name, why), rest @ ..] => self.media.complain(format!(
                "Couldn't import {name} ({why}) and {}.",
                count(rest.len() as u64, "other file")
            )),
        }
        let project = self.history.project();
        let mut new: Vec<Asset> = Vec::new();
        for asset in &assets {
            let known = project.asset(&asset.id).is_some();
            if !known && new.iter().all(|a| a.id != asset.id) {
                new.push(asset.clone());
            }
        }
        for asset in &new {
            let fps = project.fps;
            self.media.importer.prepare(asset, &self.media.files, fps);
        }
        let ids: Vec<String> = assets.into_iter().map(|a| a.id).collect();
        self.media.selected = ids.last().cloned();
        let mut edits: Vec<Edit> = new
            .into_iter()
            .map(|asset| Edit::AddAsset { asset })
            .collect();
        let mut clips = Vec::new();
        let mentions = then == Then::Mention;
        if let Then::Add { track, at } = then {
            // Where a clip goes depends on those before it.
            let mut draft = Project::clone(project);
            for edit in edits.iter().cloned() {
                let _ = draft.apply(edit);
            }
            // Pictures follow each other, and so do sounds, under them. The track is for the kind
            // that comes first.
            let sounds = |id: &String| {
                let asset = draft.asset(id);
                asset.is_some_and(|a| matches!(a.media, Media::Audio { .. }))
            };
            let kinds: Vec<usize> = ids.iter().map(|id| usize::from(sounds(id))).collect();
            let mut next = [at; 2];
            for (id, kind) in ids.iter().zip(&kinds) {
                let track = track.as_deref().filter(|_| *kind == kinds[0]);
                let Some((clip, more)) = adding(&draft, id, track, next[*kind]) else {
                    continue;
                };
                for edit in more.iter().cloned() {
                    let _ = draft.apply(edit);
                }
                next[*kind] = draft.clip(&clip).map_or(at, Clip::end);
                edits.extend(more);
                clips.push(clip);
            }
        }
        if !edits.is_empty() {
            self.edit("Import media", edits);
        }
        if mentions {
            let project = self.history.project();
            let names = ids.iter().filter_map(|id| project.asset(id));
            let names: Vec<_> = names.map(|a| format!("@{} ", a.name)).collect();
            self.chat.composer.insert_user(&names.concat());
            self.chat.composer.focused = true;
        }
        if !clips.is_empty() {
            self.timeline.selected = clips.into_iter().collect();
            self.timeline.show_selected(self.history.project());
        }
    }

    // Using them

    /// Puts an asset on the timeline, on a track or where there is room, and selects its clip.
    pub fn add_media(&mut self, asset: &str, track: Option<&str>, at: u32) {
        if self.locked() {
            return;
        }
        if let Some((clip, edits)) = adding(self.history.project(), asset, track, at) {
            self.edit("Add to timeline", edits);
            self.timeline.selected = [clip].into();
            self.timeline.show_selected(self.history.project());
        }
    }

    pub fn add_media_at_playhead(&mut self, asset: &str) {
        self.add_media(asset, None, self.timeline.playhead());
    }

    pub fn remove_media(&mut self, asset: &str) {
        let asset = asset.to_owned();
        self.edit("Delete media", [Edit::RemoveAsset { asset }]);
    }

    /// Asks for the file of an asset that is gone.
    pub fn find_media(&mut self, asset: &str, tx: &mut Tx) {
        let Some(asset) = self.history.project().asset(asset).cloned() else {
            return;
        };
        let options = FileDialogOptions {
            title: format!("Locate {}", asset.name),
            confirm_label: Some("Choose".into()),
            ..FileDialogOptions::default()
        };
        tx.open_file(options, move |s: &mut Studio, answer, _| {
            if let Ok(Some(file)) = answer {
                s.put_back(&asset, file);
            }
        });
    }

    /// Only the same file can take the place of one that is gone: the clips rely on its length.
    fn put_back(&mut self, asset: &Asset, file: PathBuf) {
        self.media.problem = None;
        let project = &self.projects.open;
        self.media.importer.restore(project, asset, file);
        self.finish_if_headless();
    }

    fn is_back(&mut self, asset: &Asset, same: Result<bool, String>) {
        match same {
            Err(error) => {
                return self
                    .media
                    .complain(format!("Couldn't read the file: {error}."));
            }
            Ok(false) => {
                return self.media.complain(format!(
                    "This isn't the same file as the missing {}, so it can't replace it.",
                    asset.name
                ));
            }
            Ok(true) => {}
        }
        let project = self.history.project().clone();
        let importer = &self.media.importer;
        importer.prepare(asset, &self.media.files, project.fps);
        self.media.look_for(&project);
        self.pictures.forget(&asset.id);
        self.pictures.want(&project, &self.media.files);
        self.engine.reload();
    }

    // Dragging one

    pub fn drag_media(&mut self, asset: &str, at: [f32; 2], free: bool) {
        let project = self.history.project();
        let Some(found) = project.asset(asset) else {
            return;
        };
        let (length, content) = (length(found, project), found.content(project.size.pixels()));
        self.media.landing = self
            .timeline
            .land(at, length, free, Some(&content), project);
        self.media.held = Some(Held {
            asset: asset.into(),
            at,
        });
    }

    /// Lets go of it: over the timeline it becomes a clip, and over the preview too, at the
    /// playhead. Returns whether it did.
    pub fn drop_media(&mut self) -> bool {
        let Some(held) = self.media.held.take() else {
            return false;
        };
        if let Some(landing) = self.media.landing.take() {
            self.add_media(&held.asset, on(&landing), landing.start);
            return true;
        }
        let over = self.canvas.is_over(held.at);
        if over {
            self.add_media_at_playhead(&held.asset);
        }
        over
    }

    pub fn cancel_media(&mut self) {
        (self.media.held, self.media.landing) = (None, None);
    }

    /// Follows files dragged in from another app. They are not read before they are dropped, so
    /// only the place is known.
    pub fn files_over(&mut self, at: [f32; 2], free: bool) {
        let project = self.history.project();
        self.media.landing = self.timeline.land(at, 0, free, None, project);
    }

    pub fn drop_files(&mut self, files: &[PathBuf], at: Option<[f32; 2]>, free: bool) {
        let project = self.history.project();
        let landing = at.and_then(|at| self.timeline.land(at, 0, free, None, project));
        (self.media.landing, self.media.dropping) = (None, false);
        let then = match landing {
            Some(landing) => Then::Add {
                track: on(&landing).map(str::to_owned),
                at: landing.start,
            },
            None if at.is_some_and(|at| self.canvas.is_over(at)) => Then::Add {
                track: None,
                at: self.timeline.playhead(),
            },
            None => Then::Nothing,
        };
        self.import(files.to_vec(), then);
    }

    // Volume and fades

    /// The only selected clip.
    pub fn selected_clip(&self) -> Option<&Clip> {
        let id = self.timeline.selected.first()?;
        let one = self.timeline.selected.len() == 1;
        self.history.project().clip(id).filter(|_| one)
    }

    pub fn cancel_mix(&mut self) {
        if self.mixing_draft.take().is_some() {
            self.try_out(self.history.project().clone());
        }
    }

    /// Changes the volume or the fades of the selected clip. Until `done` it is only tried out.
    pub fn mix(&mut self, done: bool, change: impl FnOnce(&mut Clip)) {
        let project = self.history.project().clone();
        let Some(clip) = self.selected_clip() else {
            return;
        };
        let mut changed = clip.clone();
        change(&mut changed);
        let id = || clip.id.clone();
        let edits = [
            Edit::SetContent {
                clip: id(),
                content: changed.content,
            },
            Edit::SetFade {
                clip: id(),
                fade: changed.fade,
            },
        ];
        if done {
            if self.mixing_draft.take().is_some() && changed_nothing(&project, &edits) {
                return self.try_out(project);
            }
            return self.edit("Adjust volume and fades", edits);
        }
        let mut draft = Project::clone(&project);
        if edits.into_iter().all(|edit| draft.apply(edit).is_ok()) {
            self.mixing_draft = draft.clip(&changed.id).cloned();
            self.try_out(std::sync::Arc::new(draft));
        }
    }
}

fn changed_nothing(project: &Project, edits: &[Edit]) -> bool {
    let mut draft = Project::clone(project);
    let made = edits.iter().all(|e| draft.apply(e.clone()).is_ok());
    !made || draft == *project
}

/// The track something lands on. `None` is a new one, or wherever there is room.
fn on(landing: &Landing) -> Option<&str> {
    match &landing.spot {
        Spot::On(track) => Some(track.as_str()),
        Spot::New(_) => None,
    }
}

fn length(asset: &Asset, project: &Project) -> u32 {
    let still = STILL * project.fps;
    asset.media.frames().unwrap_or(still).max(1)
}

/// The id of a new clip with an asset, and the edits that make it.
fn adding(
    project: &Project,
    asset: &str,
    track: Option<&str>,
    at: u32,
) -> Option<(String, Vec<Edit>)> {
    let asset = project.asset(asset)?;
    let content: Content = asset.content(project.size.pixels());
    let duration = length(asset, project);
    let spot = match track {
        Some(track) => Spot::On(track.into()),
        None => project.spot(&content, at..at.saturating_add(duration)),
    };
    let mut edits = Vec::new();
    let track = match spot {
        Spot::On(track) => track,
        Spot::New(at) => {
            let id = project.free_ids("track").next()?;
            let track = Track {
                id: id.clone(),
                name: free_track_name(project),
                ..Track::default()
            };
            edits.push(Edit::AddTrack { track, at });
            id
        }
    };
    let id = project.free_ids("clip").next()?;
    let name = std::path::Path::new(&asset.name).file_stem();
    edits.push(Edit::Add {
        clip: Clip {
            id: id.clone(),
            track,
            label: name.unwrap_or_default().to_string_lossy().into_owned(),
            start: at,
            duration,
            content,
            motion: [[0.0; 2]; 2],
            fade: [0, 0],
        },
    });
    Some((id, edits))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_asset_becomes_a_clip_of_its_length() {
        let mut project = Project::new("x");
        let asset = |id: &str, media| Asset {
            id: id.into(),
            name: format!("{id}.part.mp4"),
            file: format!("{id}.mp4"),
            media,
        };
        project.assets = vec![
            asset("song", Media::Audio { frames: 900 }),
            asset(
                "photo",
                Media::Image {
                    width: 100,
                    height: 100,
                },
            ),
        ];
        for (id, frames) in [("song", 900), ("photo", 150)] {
            let (clip, edits) = adding(&project, id, None, 30).unwrap();
            for edit in edits {
                project.apply(edit).unwrap();
            }
            let clip = project.clip(&clip).unwrap();
            assert_eq!((clip.start, clip.duration), (30, frames));
            assert_eq!(clip.label, format!("{id}.part"));
        }
        // Over each other, not in each other's way.
        assert_ne!(project.clips[0].track, project.clips[1].track);
        assert!(adding(&project, "gone", None, 0).is_none());
    }
}
