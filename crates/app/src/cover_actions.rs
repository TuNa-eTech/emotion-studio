//! What the tab of the cover does. Dragging, words and colours are those of the video's stage.

use std::sync::Arc;

use emotion_project::{Content, Cover, Edit, Layer, Media, Project};
use rune::{Drag, Key, KeyEvent, Phase};

use crate::canvas_actions::with;
use crate::cover::{FRAME, clamped};
use crate::studio::Studio;
use crate::timeline::Selection;

impl Studio {
    // What the stage shows

    pub fn on_cover(&self) -> bool {
        self.cover.scene.is_some()
    }

    /// The document on the stage: the video, or the scene of the cover.
    pub fn shown(&self) -> &Arc<Project> {
        self.cover.scene.as_ref().unwrap_or(self.history.project())
    }

    /// What is selected on the stage.
    pub fn picked(&self) -> &Selection {
        match self.on_cover() {
            true => &self.cover.selected,
            false => &self.timeline.selected,
        }
    }

    /// The frame the video is at, also while the stage shows that of the cover.
    pub fn playhead(&self) -> u32 {
        match self.on_cover() {
            true => clamped(self.timeline.playhead().into(), self.history.project()),
            // The preview shows another project.
            false if self.off_screen => self.timeline.playhead(),
            false => self.engine.frame(),
        }
    }

    /// Shows the stage's document with edits that are not made yet.
    pub fn try_edits(&mut self, edits: Vec<Edit>) {
        if self.off_screen {
            return;
        }
        self.engine.set_project(with(self.shown(), edits));
        self.wait_if_headless(self.engine.frame());
    }

    /// Makes one undoable step of edits to the stage's document.
    pub fn edit_shown(&mut self, label: &str, edits: Vec<Edit>) {
        if !self.on_cover() {
            return self.edit(label, edits);
        }
        if !edits.is_empty() {
            let layers = Layer::of_scene(&with(self.shown(), edits));
            self.edit_cover(label, |cover| cover.layers = layers);
        }
    }

    pub fn open_cover(&mut self) {
        self.canvas.boxes.clear();
        self.show_cover();
    }

    /// Shows the cover as the document has it.
    pub fn show_cover(&mut self) {
        let playhead = self.timeline.playhead();
        self.cover.show(self.history.project(), playhead);
        self.engine.set_project(self.shown().clone());
        self.go_to_cover_frame(self.cover.frame);
    }

    /// Gives the stage back to the video.
    pub fn leave_cover(&mut self) {
        let playhead = self.playhead();
        self.cover = Default::default();
        self.canvas.boxes.clear();
        self.engine.set_project(self.history.project().clone());
        self.engine.seek(playhead);
        self.canvas.set_playhead(playhead, self.history.project());
        self.wait_if_headless(playhead);
    }

    fn go_to_cover_frame(&mut self, frame: u32) {
        self.cover.frame = frame;
        self.canvas.set_playhead(frame, self.history.project());
        if self.engine.frame() != frame {
            self.engine.seek(frame);
        }
        self.wait_if_headless(frame);
    }

    // The frame

    /// Follows a drag on the seek bar. The document changes when it ends.
    pub fn scrub_cover(&mut self, drag: &Drag) {
        if self.chat.is_working() {
            if drag.phase == Phase::Down {
                self.locked();
            }
            return;
        }
        if drag.phase == Phase::Up && drag.cancelled() {
            return self.show_cover();
        }
        let project = self.history.project();
        let frame = clamped(self.canvas.frame_at(drag.x, project), project);
        match drag.phase {
            Phase::Up => self.set_cover_frame(frame),
            _ => self.go_to_cover_frame(frame),
        }
    }

    pub fn step_cover(&mut self, by: i64) {
        if !self.locked() && self.cover.step(by, &mut self.history) {
            self.changed();
        }
    }

    pub fn use_playhead_frame(&mut self) {
        self.set_cover_frame(self.playhead());
    }

    fn set_cover_frame(&mut self, frame: u32) {
        self.edit_cover(FRAME, |cover| cover.frame = frame);
        // Also when that changed nothing.
        self.go_to_cover_frame(frame);
    }

    pub fn toggle_video_text(&mut self) {
        let hidden = self.hides_text();
        let label = match hidden {
            true => "Show the video's text",
            false => "Hide the video's text",
        };
        self.edit_cover(label, |cover| cover.hide_text = !hidden);
    }

    pub fn hides_text(&self) -> bool {
        let cover = self.history.project().cover.as_ref();
        cover.is_some_and(|cover| cover.hide_text)
    }

    pub fn remove_cover(&mut self) {
        self.edit("Remove cover", [Edit::SetCover(None)]);
    }

    // The layers

    /// The cover, or a new one with the frame that shows.
    pub fn cover_now(&self) -> Cover {
        let project = self.history.project();
        match self.on_cover() {
            true => self.cover.cover(project),
            false => project.cover.clone().unwrap_or(Cover {
                frame: self.playhead(),
                ..Cover::default()
            }),
        }
    }

    fn edit_cover(&mut self, label: &str, change: impl FnOnce(&mut Cover)) {
        let mut cover = self.cover_now();
        change(&mut cover);
        self.edit(label, [Edit::SetCover(Some(cover))]);
    }

    /// Puts something on top and selects it.
    fn add_layer(&mut self, label: &str, content: Content) -> Option<String> {
        if self.locked() {
            return None;
        }
        self.finish_writing();
        let mut layer = String::new();
        self.edit_cover(label, |cover| layer = Layer::clip(&cover.add(content)));
        self.shown().clip(&layer)?;
        self.canvas.palette = false;
        *self.cover.pick(&mut self.timeline) = [layer.clone()].into();
        Some(layer)
    }

    /// Adds a line of text, ready to be typed over.
    pub fn add_cover_text(&mut self) {
        let [width, height] = self.history.project().size.pixels().map(|n| n as f32);
        let words = "Cover title";
        let content = Content::Text {
            style: Default::default(),
            x: width / 2.0,
            y: height / 2.0,
            size: (width / 12.0).round(),
            fill: "#ffffff".into(),
            text: words.into(),
            font: None,
        };
        if let Some(layer) = self.add_layer("Add text to the cover", content) {
            self.write_words(layer, words.into());
        }
    }

    pub fn add_cover_box(&mut self) {
        let [width, height] = self.history.project().size.pixels().map(|n| n as f32);
        let [across, down] = [(width * 0.6).round(), (height * 0.2).round()];
        let content = Content::Rect {
            x: (width - across) / 2.0,
            y: (height - down) / 2.0,
            width: across,
            height: down,
            radius: 24.0,
            fill: "#0b1020".into(),
        };
        self.add_layer("Add a rectangle to the cover", content);
    }

    pub fn add_cover_glow(&mut self) {
        let [width, height] = self.history.project().size.pixels().map(|n| n as f32);
        let content = Content::Glow {
            x: width / 2.0,
            y: height / 2.0,
            radius: (width.min(height) * 0.4).round(),
            color: "#4f46e5".into(),
        };
        self.add_layer("Add a glow to the cover", content);
    }

    pub fn delete_layers(&mut self) {
        self.canvas.writing = None;
        let gone = self.cover.selected.clone();
        self.edit_cover("Delete from the cover", |cover| {
            cover.layers.retain(|l| !gone.contains(&Layer::clip(&l.id)));
        });
    }

    pub fn duplicate_layers(&mut self) {
        let from = self.cover.selected.clone();
        let mut copies = Selection::new();
        self.edit_cover("Duplicate on the cover", |cover| {
            let is = |l: &&Layer| from.contains(&Layer::clip(&l.id));
            let layers: Vec<Layer> = cover.layers.iter().filter(is).cloned().collect();
            for mut layer in layers {
                // Beside the first one, so that both are to be seen.
                layer.content.shift([40.0, 40.0]);
                copies.insert(Layer::clip(&cover.add(layer.content)));
            }
        });
        copies.retain(|id| self.shown().clip(id).is_some());
        if !copies.is_empty() {
            self.cover.selected = copies;
        }
    }

    /// Moves the selected layers above or below all others.
    pub fn stack_layers(&mut self, front: bool) {
        let picked = self.cover.selected.clone();
        self.edit_cover("Arrange layers", |cover| {
            // Stable, so that the others and the picked ones keep their order.
            cover
                .layers
                .sort_by_key(|l| picked.contains(&Layer::clip(&l.id)) == front);
        });
    }

    /// Keys that mean something else than on the timeline while the cover shows.
    pub fn cover_key(&mut self, event: &KeyEvent) -> bool {
        if !self.on_cover() {
            return false;
        }
        let mods = event.mods;
        // A clip selected on the timeline since then is what the keys are for.
        let layers = !self.cover.selected.is_empty() && self.timeline.selected.is_empty();
        if event.is_command('d') && !mods.shift && layers {
            self.duplicate_layers();
            return true;
        }
        if mods.cmd || mods.ctrl || mods.alt {
            return false;
        }
        let far = if mods.shift { 10 } else { 1 };
        match &event.key {
            Key::Backspace | Key::Delete if layers => self.delete_layers(),
            Key::Escape if layers => self.cover.selected.clear(),
            Key::Left => self.step_cover(-far),
            Key::Right => self.step_cover(far),
            Key::Text(text) if text == "," => self.step_cover(-1),
            Key::Text(text) if text == "." => self.step_cover(1),
            _ => return false,
        }
        true
    }
}

pub fn is_picture(asset: &&emotion_project::Asset) -> bool {
    matches!(asset.media, Media::Image { .. })
}
