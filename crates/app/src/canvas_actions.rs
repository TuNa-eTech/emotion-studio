//! What the preview's buttons, menus, drags and keys do, and the export panel's.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use emotion_project::{Content, Edit, Project, Size};
use rune::{FileDialogOptions, Key, KeyEvent, TextEdit, Tx};

use crate::export::{Before, End, file_name, movies};
use crate::layout::Panel;
use crate::request::Message;
use crate::studio::Studio;

/// Font sizes the buttons can reach.
const FONT: std::ops::RangeInclusive<f32> = 8.0..=600.0;

impl Studio {
    /// Keys of the preview. Returns whether the key means something to it.
    pub fn canvas_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let mods = event.mods;
        if mods.cmd || mods.ctrl || mods.alt {
            return false;
        }
        match &event.key {
            Key::Escape if self.canvas.is_full() => self.toggle_full_screen(tx),
            Key::Escape if self.canvas.asking.is_some() => self.canvas.asking = None,
            Key::Escape if self.canvas.palette => self.canvas.palette = false,
            Key::Text(text) if text.eq_ignore_ascii_case("f") => self.toggle_full_screen(tx),
            Key::Text(text) if text.eq_ignore_ascii_case("a") => self.ask(tx),
            _ => return false,
        }
        true
    }

    pub fn toggle_full_screen(&mut self, tx: &mut Tx) {
        tx.set_full_screen(self.canvas.toggle_full());
    }

    pub fn set_size(&mut self, size: Size) {
        if size != self.history.project().size {
            self.edit("Change aspect ratio", [Edit::SetSize { size }]);
        }
    }

    // Dragging

    pub fn press_canvas(&mut self, x: f32, y: f32, add: bool) {
        // What moves cannot be pointed at.
        if self.engine.is_playing() {
            return self.pause();
        }
        let project = self.history.project().clone();
        self.canvas.point_at(x, y, self.engine.frame(), &project);
        let selected = &mut self.timeline.selected;
        let before = selected.clone();
        self.canvas.press(x, y, add, selected, &project);
        if *selected != before {
            self.canvas.palette = false;
        }
        self.keep_asking();
    }

    /// Selects what is at a point and nothing more, for while an agent changes the project.
    pub fn pick_canvas(&mut self, x: f32, y: f32, add: bool) {
        self.press_canvas(x, y, add);
        self.canvas.release(&mut self.timeline.selected);
        self.timeline.show_selected(self.history.project());
    }

    pub fn drag_canvas(&mut self, x: f32, y: f32, free: bool, even: bool) {
        if self.canvas.drag.is_none() {
            return;
        }
        let project = self.history.project().clone();
        let snaps = self.timeline.switches.snapping && !free;
        self.canvas.drag_to(x, y, snaps, even, &project);
        let edits = self.canvas.edits(self.engine.frame(), &project);
        self.try_out(with(&project, edits));
    }

    pub fn release_canvas(&mut self) {
        let edits = self
            .canvas
            .edits(self.engine.frame(), self.history.project());
        let label = self.canvas.release(&mut self.timeline.selected);
        self.timeline.show_selected(self.history.project());
        self.edit(label, edits);
    }

    pub fn cancel_canvas(&mut self) {
        if self.canvas.drag.take().is_some() {
            self.try_out(self.history.project().clone());
        }
    }

    // The selected element

    /// The content of the only selected element, if it can be edited.
    pub fn selected_content(&self) -> Option<(&str, &Content)> {
        let project = self.history.project();
        let found = self.canvas.stretchable(&self.timeline.selected, project)?;
        let clip = project.clip(&found.clip)?;
        Some((&clip.id, &clip.content))
    }

    fn change_content(&mut self, label: &str, change: impl FnOnce(&mut Content)) {
        let Some((clip, before)) = self.selected_content() else {
            return;
        };
        let (clip, mut content) = (clip.to_owned(), before.clone());
        change(&mut content);
        if content != *before {
            self.edit(label, [Edit::SetContent { clip, content }]);
        }
    }

    pub fn grow_font(&mut self, by: f32) {
        self.change_content("Change text size", |content| {
            if let Some(size) = content.font_size() {
                let size = (size + by).round().clamp(*FONT.start(), *FONT.end());
                content.set_font_size(size);
            }
        });
    }

    pub fn set_color(&mut self, color: &str) {
        self.change_content("Change color", |content| content.set_color(color));
    }

    pub fn toggle_palette(&mut self) {
        let open = !self.canvas.palette;
        if let Some((_, content)) = self.selected_content() {
            let Some(color) = content.color().map(str::to_owned) else {
                return;
            };
            (self.canvas.color, self.canvas.palette) = (TextEdit::new(color), open);
        }
    }

    /// Takes the typed colour, if it is one.
    pub fn finish_color(&mut self) {
        match hex(&self.canvas.color.text) {
            Some(color) => {
                self.set_color(&color);
                self.canvas.color = TextEdit::new(color);
            }
            None => {
                let now = self.selected_content();
                let now = now.and_then(|(_, c)| Some(c.color()?.to_owned()));
                self.canvas.color = TextEdit::new(now.unwrap_or_default());
            }
        }
    }

    // Words

    /// Opens the field for the words of the selected element, if it has any.
    pub fn start_writing(&mut self) {
        let Some((clip, content)) = self.selected_content() else {
            return;
        };
        let Some(text) = content.text() else {
            return;
        };
        let (clip, text) = (clip.to_owned(), text.to_owned());
        let mut edit = TextEdit::new(text.clone());
        (edit.anchor, edit.focus) = (0, edit.text.len());
        edit.focused = true;
        self.canvas.palette = false;
        if let Some(asking) = &mut self.canvas.asking {
            asking.focused = false;
        }
        self.canvas.writing = Some((clip, edit, text));
    }

    /// Shows the words in the preview as they are typed.
    pub fn follow_writing(&mut self) {
        let Some((clip, edit, shown)) = &mut self.canvas.writing else {
            return;
        };
        if edit.text == *shown {
            return;
        }
        shown.clone_from(&edit.text);
        let edits = write(self.history.project(), clip, &edit.text);
        let project = with(self.history.project(), edits);
        self.try_out(project);
    }

    pub fn finish_writing(&mut self) {
        let Some((clip, edit, _)) = self.canvas.writing.take() else {
            return;
        };
        let edits = write(self.history.project(), &clip, &edit.text);
        // Words left empty could not be clicked any more: that is a clip to delete.
        match edits.is_empty() || edit.text.trim().is_empty() {
            true => self.try_out(self.history.project().clone()),
            false => self.edit("Edit text", edits),
        }
    }

    pub fn cancel_writing(&mut self) {
        if self.canvas.writing.take().is_some() {
            self.try_out(self.history.project().clone());
        }
    }

    // Asking an agent

    /// Opens the field beside the selected elements, or goes to the chat if none of them shows.
    pub fn ask(&mut self, tx: &mut Tx) {
        if self.engine.is_playing() {
            self.pause();
        }
        if self.shows_selected() && self.chat.takes_messages() {
            self.finish_writing();
            self.canvas.palette = false;
            self.canvas.asking.get_or_insert_default().focused = true;
            return;
        }
        if self.canvas.is_full() {
            self.toggle_full_screen(tx);
        }
        self.set_open(Panel::Chat, true);
        self.chat.composer.focused = true;
    }

    /// Whether any selected element is in the frame. Where it is can be unknown: right after
    /// playing the engine has not said yet.
    fn shows_selected(&self) -> bool {
        let frame = self.engine.frame();
        let mut selected = self.timeline.selected_clips(self.history.project());
        selected.any(|clip| {
            let sound = matches!(clip.content, Content::Audio { .. });
            !sound && (clip.start..clip.end()).contains(&frame)
        })
    }

    /// After a press: the words stay with the field, which goes to what is selected now.
    fn keep_asking(&mut self) {
        let Some(edit) = &mut self.canvas.asking else {
            return;
        };
        edit.focused = true;
        if self.timeline.selected.is_empty() && edit.text.trim().is_empty() {
            self.canvas.asking = None;
        }
    }

    /// Sends what was typed beside the elements. `now` is false to gather it with others.
    pub fn finish_asking(&mut self, now: bool) {
        let typed = self.canvas.asking.as_ref();
        let words = typed.map(|edit| edit.text.trim().to_owned());
        let Some(words) = words.filter(|words| !words.is_empty()) else {
            return;
        };
        let request = self.request(words);
        self.canvas.asking = None;
        match now {
            true => {
                self.set_open(Panel::Chat, true);
                self.send_message(Message(vec![request]));
            }
            false => {
                self.add_waiting(request);
                // That is where they are sent from.
                self.set_open(Panel::Chat, true);
            }
        }
    }

    // Export

    /// Opens or closes the export panel, which takes the place of the media panel.
    pub fn toggle_export(&mut self) {
        match self.exporter.open.take() {
            Some(before) => {
                self.panels.media_open = before.media_open;
                self.panels.prefers_chat = before.prefers_chat;
            }
            None => {
                self.exporter.open = Some(Before {
                    media_open: self.panels.media_open,
                    prefers_chat: self.panels.prefers_chat,
                });
                self.panels.set_open(Panel::Media, true);
            }
        }
    }

    /// Asks where the video goes and starts writing it.
    pub fn choose_export(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Export video".into(),
            directory: self.export_folder(),
            file_name: Some(file_name(&self.history.project().title)),
            confirm_label: Some("Export".into()),
            ..FileDialogOptions::default()
        };
        tx.save_file(
            options.filter("Video MP4", &["mp4"]),
            |s: &mut Studio, answer, _| match answer {
                Ok(Some(file)) => s.export_to(file),
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(%error, "no save dialog");
                    s.exporter.end = Some(End::Failed(error.to_string()));
                }
            },
        );
    }

    /// The folder used last, or the user's movies.
    fn export_folder(&self) -> Option<PathBuf> {
        match &self.exporter.end {
            Some(End::Done { file, .. }) => file.parent().map(Into::into),
            _ => movies(),
        }
    }

    /// Shows a finished video in the Finder, or plays it in the user's own player.
    pub fn show_export(&mut self, file: &Path, reveal: bool, tx: &mut Tx) {
        let shown = match reveal {
            true => tx.reveal_path(file),
            false => tx.open_path(file),
        };
        if let Err(error) = shown {
            tracing::warn!(%error, "the video cannot be shown");
        }
    }

    fn export_to(&mut self, file: PathBuf) {
        let (project, files) = (self.history.project().clone(), self.media.files.clone());
        self.exporter.project = self.projects.open.clone();
        self.exporter.start(project, files, file);
        // A snapshot does not wait for real time to pass.
        while rune::is_headless() && self.exporter.status().is_some() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.exporter.poll();
        }
    }
}

/// `project` with edits that are not made yet.
fn with(project: &Arc<Project>, edits: Vec<Edit>) -> Arc<Project> {
    let mut draft = Project::clone(project);
    for edit in edits {
        if let Err(error) = draft.apply(edit) {
            tracing::warn!(%error, "draft edit refused");
        }
    }
    Arc::new(draft)
}

/// The edit that gives a clip other words. None if they are the same.
fn write(project: &Project, clip: &str, text: &str) -> Vec<Edit> {
    let changed = project
        .clip(clip)
        .filter(|c| c.content.text() != Some(text));
    let edit = changed.map(|found| {
        let mut content = found.content.clone();
        content.set_text(text);
        Edit::SetContent {
            clip: clip.into(),
            content,
        }
    });
    edit.into_iter().collect()
}

/// `#rrggbb` from what the user typed, with or without the `#` and in the short form too.
fn hex(typed: &str) -> Option<String> {
    let digits = typed.trim().trim_start_matches('#').to_lowercase();
    let valid = digits.chars().all(|c| c.is_ascii_hexdigit());
    match digits.len() {
        6 if valid => Some(format!("#{digits}")),
        3 if valid => Some(digits.chars().fold("#".into(), |s, c| format!("{s}{c}{c}"))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_colours_are_read() {
        assert_eq!(hex(" #FF8800 ").as_deref(), Some("#ff8800"));
        assert_eq!(hex("f80").as_deref(), Some("#ff8800"));
        assert_eq!(hex("red"), None);
        assert_eq!(hex("#12345"), None);
    }
}
