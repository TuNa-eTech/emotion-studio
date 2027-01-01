//! What the preview's buttons, menus, drags and keys do.

use std::sync::Arc;

use emotion_project::{Content, Edit, Project, Size, TextStyle};
use rune::{Key, KeyEvent, TextEdit, Tx};

use crate::canvas::Typography;
use crate::layout::Panel;
use crate::post::Tab;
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
            Key::Escape if self.canvas.typography.is_some() => self.canvas.typography = None,
            Key::Escape if self.canvas.palette => self.canvas.palette = false,
            Key::Text(text) if text.eq_ignore_ascii_case("f") => self.toggle_full_screen(tx),
            Key::Text(text) if text.eq_ignore_ascii_case("a") => self.ask(tx),
            _ => return false,
        }
        true
    }

    pub fn toggle_full_screen(&mut self, tx: &mut Tx) {
        self.show_tab(Tab::Video);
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
        let project = self.shown().clone();
        self.canvas.point_at(x, y, self.engine.frame(), &project);
        let selected = self.cover.pick(&mut self.timeline);
        let before = selected.clone();
        self.canvas.press(x, y, add, selected, &project);
        if *selected != before {
            (self.canvas.palette, self.canvas.typography) = (false, None);
        }
        self.keep_asking();
    }

    /// Selects what is at a point and nothing more, for while an agent changes the project.
    pub fn pick_canvas(&mut self, x: f32, y: f32, add: bool) {
        self.press_canvas(x, y, add);
        let selected = self.cover.pick(&mut self.timeline);
        self.canvas.release(selected);
        self.timeline.show_selected(self.history.project());
    }

    pub fn drag_canvas(&mut self, x: f32, y: f32, free: bool, even: bool) {
        if self.canvas.drag.is_none() {
            return;
        }
        let project = self.shown().clone();
        let snaps = self.timeline.switches.snapping && !free;
        self.canvas.drag_to(x, y, snaps, even, &project);
        let edits = self.canvas.edits(self.engine.frame(), &project);
        self.try_edits(edits);
    }

    pub fn release_canvas(&mut self) {
        let edits = self.canvas.edits(self.engine.frame(), self.shown());
        let selected = self.cover.pick(&mut self.timeline);
        let label = self.canvas.release(selected);
        self.timeline.show_selected(self.history.project());
        self.edit_shown(label, edits);
    }

    pub fn cancel_canvas(&mut self) {
        if self.canvas.drag.take().is_some() {
            self.try_edits(Vec::new());
        }
    }

    // The selected element

    /// The content of the only selected element, if it can be edited.
    pub fn selected_content(&self) -> Option<(&str, &Content)> {
        let project = self.shown();
        let found = self.canvas.stretchable(self.picked(), project)?;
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
            self.edit_shown(label, vec![Edit::SetContent { clip, content }]);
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

    // Typography

    /// Opens or closes the panel with how the selected text is set.
    pub fn toggle_typography(&mut self) {
        let content = self.selected_content().map(|(_, content)| content);
        let text = content.filter(|content| content.style().is_some());
        let font = text.and_then(|content| {
            let path = self.projects.files().font(content.font()?).ok()?;
            emotion_render::ProjectFont::read(&path, content.font()?).ok()
        });
        let panel = text.map(|_| Typography {
            draft: None,
            weights: font.as_ref().and_then(|font| font.weights()),
            usual: font.as_ref().map_or(500, |font| font.weight()),
        });
        let closed = self.canvas.typography.is_none();
        self.canvas.typography = panel.filter(|_| closed);
        self.canvas.palette = false;
    }

    /// Changes how the selected text is set. Only the preview shows it until it is `done`.
    pub fn restyle(&mut self, done: bool, change: impl FnOnce(&mut TextStyle)) {
        if self.locked() {
            return;
        }
        let Some((clip, before)) = self.selected_content() else {
            return;
        };
        let (clip, mut content, before) = (clip.to_owned(), before.clone(), before.clone());
        let Some(style) = content.style_mut() else {
            return;
        };
        change(style);
        let draft = (!done).then(|| style.clone());
        if let Some(panel) = &mut self.canvas.typography {
            panel.draft = draft;
        }
        let edits = match content == before {
            true => Vec::new(),
            false => vec![Edit::SetContent { clip, content }],
        };
        match done && !edits.is_empty() {
            true => self.edit_shown("Change typography", edits),
            false => self.try_edits(edits),
        }
    }

    pub fn cancel_restyle(&mut self) {
        if let Some(panel) = &mut self.canvas.typography {
            panel.draft = None;
        }
        self.try_edits(Vec::new());
    }

    /// Breaks the lines of the selected text in a box as wide as it is now, or no more.
    pub fn toggle_wrapping(&mut self) {
        let found = self
            .selected_content()
            .and_then(|(clip, _)| self.canvas.find(clip));
        let Some([_, _, wide, _]) = found else {
            return;
        };
        let most = self.shown().size.pixels()[0] as f32 * 0.9;
        self.restyle(true, |style| {
            style.width = match style.width {
                Some(_) => None,
                None => Some(wide.min(most).round().max(1.0)),
            };
        });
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
        self.write_words(clip, text);
    }

    /// Opens the field for the words of a clip on the stage.
    pub fn write_words(&mut self, clip: String, text: String) {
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
        let scene = self.cover.scene.as_ref();
        let project = scene.unwrap_or(self.history.project());
        let edits = write(project, clip, &edit.text);
        self.try_edits(edits);
    }

    pub fn finish_writing(&mut self) {
        let Some((clip, edit, _)) = self.canvas.writing.take() else {
            return;
        };
        let edits = write(self.shown(), &clip, &edit.text);
        // Words left empty could not be clicked any more: that is a clip to delete.
        match edits.is_empty() || edit.text.trim().is_empty() {
            true => self.try_edits(Vec::new()),
            false => self.edit_shown("Edit text", edits),
        }
    }

    pub fn cancel_writing(&mut self) {
        if self.canvas.writing.take().is_some() {
            self.try_edits(Vec::new());
        }
    }

    // Asking an agent

    /// Opens the field beside the selected elements, or goes to the chat if none of them shows.
    pub fn ask(&mut self, tx: &mut Tx) {
        if self.engine.is_playing() {
            self.pause();
        }
        if self.shows_selected() && self.chat.takes_messages() {
            self.show_tab(Tab::Video);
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
        let frame = self.playhead();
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
        let mut request = self.request(words);
        if !self.capture_dna(&mut request) {
            self.set_open(Panel::Chat, true);
            return;
        }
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
}

/// `project` with edits that are not made yet.
pub fn with(project: &Arc<Project>, edits: Vec<Edit>) -> Arc<Project> {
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
