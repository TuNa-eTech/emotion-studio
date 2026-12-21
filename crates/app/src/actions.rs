//! What the timeline's buttons, menus and keys do.

use emotion_project::{Clip, Edit, Project, Track};
use rune::{Key, KeyEvent, TextEdit};

use crate::studio::Studio;
use crate::timeline::{Switches, Tool};

/// The fastest J and L go.
const FASTEST: f64 = 8.0;

impl Studio {
    /// Keys of the timeline and the transport. Returns whether the key means something.
    pub fn timeline_key(&mut self, event: &KeyEvent) -> bool {
        let mods = event.mods;
        if event.is_command('a') && !mods.shift {
            let clips = self.history.project().clips.iter();
            self.timeline.selected = clips.map(|c| c.id.clone()).collect();
            return true;
        }
        if event.is_command('d') && !mods.shift {
            self.duplicate_selected();
            return true;
        }
        if mods.cmd || mods.ctrl || mods.alt {
            return false;
        }
        let far = if mods.shift { 10 } else { 1 };
        match &event.key {
            Key::Left => self.step(-far),
            Key::Right => self.step(far),
            Key::Home => self.seek(0),
            Key::End => self.seek(i64::MAX),
            Key::Backspace | Key::Delete => self.delete_selected(self.timeline.switches.ripple),
            Key::Escape => {
                self.timeline.selected.clear();
                self.timeline.tool = Tool::Select;
            }
            // Caps Lock must not turn the shortcuts off.
            Key::Text(text) => match text.to_lowercase().as_str() {
                " " => self.toggle(),
                "," => self.step(-1),
                "." => self.step(1),
                "j" => self.shuttle(-1.0),
                "k" => self.pause(),
                "l" => self.shuttle(1.0),
                "i" => self.mark_in(),
                "o" => self.mark_out(),
                "s" => self.split_at_playhead(),
                "v" => self.timeline.tool = Tool::Select,
                "b" => self.timeline.tool = Tool::Cut,
                "n" => self.switch(|s| s.snapping ^= true),
                "z" => self.timeline.zoom_to_selection(self.history.project()),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    // Playback

    /// J and L: plays in a direction, and twice as fast with every press.
    pub fn shuttle(&mut self, direction: f64) {
        if self.hold_review(crate::review::Leave::Shuttle(direction)) {
            return;
        }
        self.review.active = None;
        let now = self.engine.rate() * direction;
        let faster = if now > 0.0 { now * 2.0 } else { 1.0 };
        self.engine.play_at(faster.min(FASTEST) * direction);
    }

    /// Starts the looped part at the playhead.
    pub fn mark_in(&mut self) {
        let start = self.timeline.playhead();
        let end = self.timeline.region.as_ref().map(|r| r.end);
        let last = self.history.project().duration;
        self.set_region(Some(start..end.filter(|end| *end > start).unwrap_or(last)));
    }

    /// Ends the looped part with the frame at the playhead.
    pub fn mark_out(&mut self) {
        let end = self.timeline.playhead() + 1;
        let start = self.timeline.region.as_ref().map(|r| r.start);
        self.set_region(Some(start.filter(|start| *start < end).unwrap_or(0)..end));
    }

    pub fn set_region(&mut self, region: Option<std::ops::Range<u32>>) {
        self.engine.set_region(region.clone());
        self.timeline.region = region;
    }

    // Clips

    /// Cuts the selected clips under the playhead, or all clips there when none is selected.
    pub fn split_at_playhead(&mut self) {
        let project = self.history.project();
        let selected = &self.timeline.selected;
        let clips = project
            .clips
            .iter()
            .filter(|c| selected.is_empty() || selected.contains(&c.id))
            .map(|c| c.id.clone());
        self.split(clips.collect(), self.timeline.playhead());
    }

    /// Cuts those of `clips` that can be cut at a frame.
    pub fn split(&mut self, clips: Vec<String>, at: u32) {
        let project = self.history.project().clone();
        let can_cut = |id: &String| {
            let clip = project.clip(id);
            clip.is_some_and(|c| c.start < at && at < c.end() && !project.is_locked(&c.track))
        };
        let edits = clips
            .into_iter()
            .filter(can_cut)
            .zip(project.free_ids("clip"))
            .map(|(clip, second)| Edit::Split { clip, at, second });
        self.edit("Split clip", edits.collect::<Vec<_>>());
    }

    /// The selected clips that may be edited.
    fn editable(&self) -> Vec<Clip> {
        let project = self.history.project();
        let clips = self.timeline.selected_clips(project);
        clips
            .filter(|c| !project.is_locked(&c.track))
            .cloned()
            .collect()
    }

    pub fn delete_selected(&mut self, ripple: bool) {
        let clips = self.editable().into_iter().map(|c| c.id).collect();
        let edits = self.history.project().removing(&clips, ripple);
        self.edit("Delete clip", edits);
    }

    /// Copies the selected clips to right behind them and selects the copies.
    pub fn duplicate_selected(&mut self) {
        if self.locked() {
            return;
        }
        let clips = self.editable();
        let start = clips.iter().map(|c| c.start).min().unwrap_or(0);
        let end = clips.iter().map(Clip::end).max().unwrap_or(0);
        let copies: Vec<Clip> = clips
            .into_iter()
            .zip(self.history.project().free_ids("clip"))
            .map(|(clip, id)| Clip {
                id,
                start: clip.start + (end - start),
                ..clip
            })
            .collect();
        if copies.is_empty() {
            return;
        }
        let ids = copies.iter().map(|c| c.id.clone()).collect();
        self.edit(
            "Duplicate clip",
            copies.into_iter().map(|clip| Edit::Add { clip }),
        );
        self.timeline.selected = ids;
    }

    /// Closes the gap of a track at a frame.
    pub fn close_gap(&mut self, track: &str, frame: u32) {
        if let Some(edits) = self.history.project().closing_gap(track, frame) {
            self.edit("Close gap", edits);
        }
    }

    // Tracks

    pub fn add_track(&mut self) {
        let project = self.history.project();
        let Some(id) = project.free_ids("track").next() else {
            return;
        };
        let track = Track {
            id,
            name: free_track_name(project),
            ..Track::default()
        };
        self.edit(
            "Add track",
            [Edit::AddTrack {
                track,
                at: usize::MAX,
            }],
        );
    }

    pub fn remove_track(&mut self, id: &str) {
        self.edit("Delete track", [Edit::RemoveTrack { track: id.into() }]);
    }

    /// Changes a track with `change`.
    pub fn set_track(&mut self, id: &str, label: &str, change: impl FnOnce(&mut Track)) {
        let tracks = &self.history.project().tracks;
        let Some(mut track) = tracks.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        let before = track.clone();
        change(&mut track);
        if track != before {
            self.edit(label, [Edit::SetTrack { track }]);
        }
    }

    pub fn start_renaming_track(&mut self, id: &str) {
        let tracks = &self.history.project().tracks;
        if let Some(track) = tracks.iter().find(|t| t.id == id) {
            let mut edit = TextEdit::new(track.name.clone());
            (edit.anchor, edit.focus) = (0, edit.text.len());
            edit.focused = true;
            self.timeline.renaming = Some((id.into(), edit));
        }
    }

    pub fn finish_renaming_track(&mut self) {
        let Some((id, edit)) = self.timeline.renaming.take() else {
            return;
        };
        let name = edit.text.trim();
        if !name.is_empty() {
            self.set_track(&id, "Rename track", |t| t.name = name.into());
        }
    }

    // Switches

    pub fn switch(&mut self, change: impl FnOnce(&mut Switches)) {
        change(&mut self.timeline.switches);
        self.save_switches();
    }
}

/// `Track 1`, `Track 2`... whichever no track has yet.
pub fn free_track_name(project: &Project) -> String {
    let taken = |name: &String| project.tracks.iter().any(|t| t.name == *name);
    let names = (project.tracks.len() + 1..).map(|n| format!("Track {n}"));
    names
        .into_iter()
        .find(|name| !taken(name))
        .unwrap_or_default()
}
