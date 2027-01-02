//! Commands for the main stage. An annotation owns a frozen view of its source frame.
use crate::annotation::{Annotation, COLORS, Line, Pen, Point, distance, scale, stamp};
use crate::layout::Panel;
use crate::post::Tab;
use crate::request::{Attachment, Pick};
use crate::review::{Change, Gesture, Leave, Mode, Sketch};
use crate::studio::Studio;
use emotion_project::{Edit, Track};
use rune::{Drag, Key, KeyEvent, Phase, TextEdit, Tx};
use std::time::{SystemTime, UNIX_EPOCH};

impl Studio {
    pub fn load_review_draft(&mut self) {
        self.chat.local.reset();
        self.load_drafts();
    }

    /// Goes on with the message and the notes that were not sent.
    pub(crate) fn load_drafts(&mut self) {
        self.refresh_editor_dna();
        self.refresh_brand_project();
        self.chat.unlisted = None;
        self.review.reset();
        let chat = self.chat.chats.now();
        self.chat.attachments.clone_from(&chat.draft);
        self.chat.composer = TextEdit::new(chat.typed.clone());
        let end = chat.typed.len();
        self.chat.composer.focus = end;
        self.chat.composer.anchor = end;
        let folder = self.projects.library().folder(&self.projects.open);
        // An immutable sent card can outlive the editable pin on the stage.
        let sent = chat
            .items
            .iter()
            .filter_map(|item| match item {
                crate::chat::Item::You(message) | crate::chat::Item::Local(message, _) => {
                    Some(&message.0)
                }
                _ => None,
            })
            .flatten();
        let references = sent
            .chain(&chat.waiting)
            .flat_map(|r| &r.attachments)
            .chain(&chat.draft)
            .filter_map(|a| match a {
                Attachment::Mark(n) => Some(n.as_ref()),
                _ => None,
            });
        let mut seen = std::collections::HashSet::new();
        for mark in chat.marks.iter().chain(references) {
            if seen.insert(&mark.id) {
                self.review.photos.load(folder.clone(), &mark.id);
            }
        }
    }
    pub fn save_review_draft(&mut self) {
        self.give_back_queue();
        self.keep_drafts();
    }

    /// The same for a project that goes on beside the one on screen, with the messages that
    /// wait for their turn.
    pub(crate) fn keep_drafts(&mut self) {
        if self.review.sketch.is_some() {
            self.commit_mark();
        }
        let chat = self.chat.chats.now_mut();
        if chat.typed != self.chat.composer.text || chat.draft != self.chat.attachments {
            chat.typed.clone_from(&self.chat.composer.text);
            chat.draft.clone_from(&self.chat.attachments);
            self.save_chats();
        }
    }
    pub fn has_note_text(&self) -> bool {
        !self.questions_left()
            && self
                .chat
                .attachments
                .iter()
                .any(|a| matches!(a,Attachment::Mark(n) if !n.text.trim().is_empty()))
    }
    pub fn hold_review(&mut self, after: Leave) -> bool {
        if self.review.sketch.as_ref().is_some_and(|s| {
            !s.note.lines.is_empty() || s.note.has_path() || !s.text.text.trim().is_empty()
        }) {
            self.review.leaving = Some(after);
            return true;
        }
        self.review.sketch = None;
        self.review.gesture = None;
        false
    }
    pub fn leave_review(&mut self, keep: bool) {
        let Some(next) = self.review.leaving.take() else {
            return;
        };
        if keep {
            self.commit_mark();
        }
        self.review.reset();
        match next {
            Leave::Mode(mode) => self.choose_tool(mode),
            Leave::Go(frame) => self.seek(frame),
            Leave::Play => self.toggle(),
            Leave::Shuttle(speed) => self.shuttle(speed),
            Leave::Dismiss => {}
            Leave::Show(mark) => self.show_mark(*mark),
            Leave::Tab(tab) => self.show_tab(tab),
        }
    }
    pub fn choose_tool(&mut self, mode: Mode) {
        if self.hold_review(Leave::Mode(mode)) {
            return;
        }
        if self.engine.is_playing() {
            self.pause();
        }
        self.cancel_canvas();
        self.finish_writing();
        self.canvas.palette = false;
        self.canvas.asking = None;
        self.review.reset();
        self.review.mode = mode;
        self.show_tab(Tab::Video);
        if mode != Mode::Select {
            self.review.hidden = false;
        }
    }
    pub fn review_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.key == Key::Escape {
            if self.review.leaving.take().is_some() {
                return true;
            }
            if self.review.gesture.take().is_some() {
                return true;
            }
            if self.canvas.drag.is_some() {
                self.cancel_canvas();
                return true;
            }
            if self.review.active.take().is_some() || self.review.notice.take().is_some() {
                return true;
            }
            if self.review.sketch.is_some() {
                if !self.hold_review(Leave::Dismiss) {
                    self.review.reset();
                }
                return true;
            }
            if self.review.mode != Mode::Select {
                self.choose_tool(Mode::Select);
                return true;
            }
            if self.canvas.asking.is_some() || self.canvas.palette {
                return false;
            }
            if self.review.focus && !self.canvas.is_full() {
                self.review.focus = false;
                return true;
            }
        }
        if event.is_command('z') && self.review.mode == Mode::Draw {
            self.stroke_history(event.mods.shift);
            return true;
        }
        if self.review.leaving.is_some() {
            return true;
        }
        if self
            .review
            .sketch
            .as_ref()
            .is_some_and(|s| s.editing || s.note.label == "Comment")
        {
            // Text keys belong to the editor. If a button has the focus, never route
            // them to another tool (in particular A would focus the chat composer).
            return tx.focused() != Some("comment-body")
                && matches!(
                    event.key,
                    Key::Text(_) | Key::Enter | Key::Delete | Key::Backspace
                );
        }
        let mods = event.mods;
        if mods.cmd
            || mods.ctrl
            || mods.alt
            || tx.focused().is_some_and(|id| {
                matches!(
                    id,
                    "composer" | "ask-words" | "words" | "comment-body" | "search-media"
                )
            })
        {
            return false;
        }
        if let Key::Text(t) = &event.key {
            match t.to_lowercase().as_str() {
                "v" if self.on_cover() => {}
                "v" if self.review.mode != Mode::Select || tx.focused() == Some("stage") => {
                    self.choose_tool(Mode::Select)
                }
                "c" => self.choose_tool(Mode::Comment),
                "d" => self.choose_tool(Mode::Draw),
                "0" => self.canvas.reset_view(),
                _ => return false,
            }
            return true;
        }
        false
    }
    pub fn show_saved_mark(&mut self, id: &str) {
        if let Some(mark) = self.chat.chats.now().marks.iter().find(|m| m.id == id) {
            self.show_mark(mark.clone());
        }
    }
    pub fn show_mark(&mut self, mark: Annotation) {
        if self.hold_review(Leave::Show(Box::new(mark.clone()))) {
            return;
        }
        self.choose_tool(Mode::Select);
        self.review.hidden = false;
        self.pause();
        if let Some(r) = mark
            .range
            .clone()
            .filter(|r| r.start < r.end && r.end <= self.history.project().duration)
        {
            self.set_region(Some(r));
        }
        self.seek(mark.frame.into());
        self.timeline.follow(false);
        self.canvas.reset_view();
        self.timeline.selected.clear();
        self.review.active = Some(mark);
    }
    pub fn add_mark(&mut self, mark: Annotation) {
        if !self
            .chat
            .attachments
            .iter()
            .any(|a| matches!(a,Attachment::Mark(n) if n.id==mark.id))
        {
            self.chat.attachments.push(Attachment::Mark(Box::new(mark)));
        }
        self.timeline.selected.clear();
        self.review.reset();
        self.set_open(Panel::Chat, true);
        self.chat.composer.focused = true;
        self.save_chats();
    }
    pub fn finish_mark(&mut self, tx: &mut Tx) {
        self.commit_mark();
        if self.canvas.is_full() {
            self.toggle_full_screen(tx);
        }
        tx.focus("composer", false);
        tx.scroll_to_bottom("attachments");
    }
    fn commit_mark(&mut self) {
        if self.review.sketch.as_ref().is_some_and(|s| s.editing) {
            return self.save_revision();
        }
        let Some(sketch) = self.review.sketch.take() else {
            return;
        };
        let mut m = sketch.note;
        m.text = sketch.text.text.trim().to_owned();
        if m.label == "Comment" && m.text.is_empty() && !m.has_path()
            || m.label == "Drawing" && m.lines.is_empty()
        {
            return;
        }
        if let Some(first) = m.lines.first().and_then(|l| l.points.first()) {
            m.at = *first;
        }
        let chat = self.chat.chats.now_mut();
        chat.next_number = m.number.saturating_add(1);
        let folder = self.projects.library().folder(&self.projects.open);
        self.review
            .photos
            .capture(folder, sketch.doc, self.media.files.clone(), &m);
        chat.marks.push(m.clone());
        self.add_mark(m);
        self.review.photos.poll(&mut self.review.notice);
    }
    pub fn revise_mark(&mut self) {
        if let Some(mut mark) = self.review.active.take() {
            if let Some(m) = self.chat.chats.now().marks.iter().find(|m| m.id == mark.id) {
                mark = m.clone();
            }
            let mut text = TextEdit::new(mark.text.clone());
            text.focused = true;
            self.review.sketch = Some(Sketch {
                note: mark,
                doc: self.history.project().clone(),
                text,
                editing: true,
                undo: vec![],
                redo: vec![],
            });
        }
    }
    pub fn save_revision(&mut self) {
        let Some(sketch) = self.review.sketch.take() else {
            return;
        };
        let Some(mark) = self
            .chat
            .chats
            .now_mut()
            .marks
            .iter_mut()
            .find(|m| m.id == sketch.note.id)
        else {
            return;
        };
        mark.text = sketch.text.text.trim().into();
        mark.range = sketch.note.range;
        mark.timeline = sketch.note.timeline;
        for a in &mut self.chat.attachments {
            if let Attachment::Mark(m) = a
                && m.id == mark.id
            {
                **m = mark.clone();
            }
        }
        self.review.active = Some(mark.clone());
        self.save_chats();
    }
    pub fn resolve_mark(&mut self, remove: bool) {
        let Some(mark) = self.review.active.take() else {
            return;
        };
        let marks = &mut self.chat.chats.now_mut().marks;
        if remove {
            marks.retain(|m| m.id != mark.id);
            self.chat
                .attachments
                .retain(|a| !matches!(a,Attachment::Mark(m) if m.id==mark.id));
        } else if let Some(m) = marks.iter_mut().find(|m| m.id == mark.id) {
            m.resolved ^= true;
        }
        self.save_chats();
    }
    pub fn comment_time(&mut self, tx: &mut Tx) {
        if self.review.sketch.is_some() {
            self.review.notice = Some("Finish the current note first".into());
            return;
        }
        self.choose_tool(Mode::Comment);
        if let Some(r) = self.timeline.region.clone() {
            self.seek(r.start.into());
        }
        if self.start_mark([0.5, 0.5], "Timeline") {
            tx.focus("comment-body", false);
        }
    }
    fn start_mark(&mut self, at: Point, kind: &str) -> bool {
        if self.engine.is_playing() {
            self.pause();
            return false;
        }
        let frame = self.engine.frame();
        if kind != "Timeline" && self.review.ready != Some((self.engine.revision(), frame)) {
            self.review.notice = Some("Waiting for the paused frame · try again".into());
            return false;
        }
        let doc = self.history.project().clone();
        let size = doc.size.pixels();
        let px = scale(at, size.map(|n| n as f32));
        let picks = if kind == "Timeline" {
            Vec::new()
        } else if kind == "Selection" {
            self.request(String::new()).picks
        } else {
            self.canvas
                .element_at(px, &doc)
                .and_then(|id| {
                    doc.clip(id)
                        .map(|c| Pick::new(c, self.canvas.find(id), Some(px)))
                })
                .into_iter()
                .collect()
        };
        let id = format!(
            "{:032x}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let note = Annotation {
            version: crate::annotation::version(),
            timeline: (kind == "Timeline").then(|| {
                crate::timeline_refs::Reference::capture(
                    &self.projects.open,
                    &doc,
                    &Default::default(),
                    self.timeline.region.clone(),
                    frame,
                )
            }),
            id,
            number: self.chat.chats.now().next_number.max(1),
            frame,
            fps: doc.fps,
            at,
            size,
            label: if kind == "Timeline" {
                "Comment".into()
            } else {
                kind.to_string()
            },
            lines: vec![],
            picks,
            range: if matches!(kind, "Timeline" | "Drawing") {
                self.timeline.region.clone().filter(|r| r.contains(&frame))
            } else {
                None
            },
            resolved: false,
            text: String::new(),
            stamp: stamp(&doc, frame),
        };
        let mut text = TextEdit::default();
        text.focused = matches!(kind, "Comment" | "Timeline");
        self.review.active = None;
        self.review.notice = None;
        self.review.sketch = Some(Sketch {
            note,
            doc,
            text,
            undo: vec![],
            redo: vec![],
            editing: false,
        });
        true
    }
    pub fn capture_selection(&mut self, tx: &mut Tx) {
        let Some([x, y, w, h]) = self.canvas.around(&self.timeline.selected) else {
            return;
        };
        let [u, v] = self.canvas.fit().size;
        let at = [(x + w * 0.5) / u, (y + h * 0.5) / v].map(|n| n.clamp(0., 1.));
        if self.start_mark(at, "Selection") {
            self.finish_mark(tx);
        }
    }
    pub fn stroke_history(&mut self, redo: bool) {
        if let Some(s) = &mut self.review.sketch {
            s.history(redo);
        }
    }
    fn erase_at(&mut self, p: Point) {
        let Some(s) = &mut self.review.sketch else {
            return;
        };
        let fit = self.canvas.fit();
        let dims = fit.size.map(|n| n * fit.zoom);
        let hit = s.note.lines.iter().rposition(|l| {
            l.path(dims)
                .windows(2)
                .any(|w| distance(scale(p, dims), w[0], w[1]) < 8. + l.width(dims) * 0.5)
        });
        if let Some(i) = hit {
            s.push(Change::Removed(i, s.note.lines[i].clone()));
        }
    }
    pub fn stage_drag(&mut self, drag: &mut Drag, tx: &mut Tx) -> bool {
        let fit = self.canvas.fit();
        let [x, y] = fit.pixel(drag.x, drag.y);
        let [w, h] = fit.size;
        let p = [x / w, y / h].map(|n| n.clamp(0., 1.));
        let mods = drag.press_mods();
        if drag.phase == Phase::Down {
            if self.review.leaving.is_some() {
                return true;
            }
            if self.engine.is_playing() {
                self.pause();
                return true;
            }
            self.review.notice = None;
            self.review.active = None;
            if mods.alt && self.canvas.zoom > 1. {
                self.review.gesture = Some(Gesture::Pan([drag.x, drag.y]));
                return true;
            }
            if self
                .review
                .sketch
                .as_ref()
                .is_some_and(|s| s.editing || s.note.label == "Comment")
            {
                tx.focus("comment-body", false);
                return true;
            }
            tx.focus("stage", false);
            if !(0.0..=w).contains(&x) || !(0.0..=h).contains(&y) {
                if self.review.mode == Mode::Select && !mods.shift && !mods.cmd {
                    self.cover.pick(&mut self.timeline).clear();
                    self.canvas.asking = None;
                    self.canvas.palette = false;
                }
                return true;
            }
            if self.review.mode == Mode::Select {
                if !self
                    .canvas
                    .on_handle(drag.x, drag.y, self.picked(), self.shown())
                    && (mods.shift
                        || self.canvas.element_at([x, y], self.shown()).is_none() && !mods.cmd)
                {
                    self.review.gesture =
                        Some(Gesture::Box([x, y], [x, y], mods.shift || mods.cmd));
                    return true;
                }
                return false;
            }
            if self.review.mode == Mode::Comment {
                if self.start_mark(p, "Comment") {
                    tx.focus("comment-body", false);
                }
                return true;
            }
            if self.review.sketch.as_ref().is_some_and(|s| {
                s.note.frame != self.engine.frame() || s.note.changed(self.history.project())
            }) {
                self.hold_review(Leave::Mode(Mode::Draw));
                return true;
            }
            if self.review.pen == Pen::Erase {
                self.review.gesture = Some(Gesture::Erase);
                self.erase_at(p);
                return true;
            }
            if self.review.sketch.is_none() && !self.start_mark(p, "Drawing") {
                return true;
            }
            self.review.gesture = Some(Gesture::Ink(Line {
                pen: self.review.pen,
                color: COLORS[self.review.color],
                weight: [2., 4., 7.][self.review.weight],
                points: vec![p],
            }));
            return true;
        }
        if drag.phase == Phase::Up && drag.cancelled() {
            return self.review.gesture.take().is_some() || self.review.mode != Mode::Select;
        }
        match &mut self.review.gesture {
            Some(Gesture::Pan(last)) => {
                self.canvas.slide([drag.x - last[0], drag.y - last[1]]);
                *last = [drag.x, drag.y];
            }
            Some(Gesture::Ink(line)) => line.extend(p, fit.size),
            Some(Gesture::Erase) => self.erase_at(p),
            Some(Gesture::Box(_, to, _)) => *to = scale(p, fit.size),
            None => return self.review.mode != Mode::Select || self.review.sketch.is_some(),
        }
        if drag.phase == Phase::Up {
            match self.review.gesture.take() {
                Some(Gesture::Ink(line)) => {
                    if let Some(s) = &mut self.review.sketch {
                        if s.note.lines.len() < 64 {
                            s.push(Change::Added(line));
                        } else {
                            self.review.notice =
                                Some("Add these 64 strokes before drawing more".into());
                        }
                    }
                }
                Some(Gesture::Box([a, b], [u, v], add)) => {
                    if (u - a).hypot(v - b) * fit.zoom < 3. {
                        self.pick_canvas(drag.x, drag.y, add);
                    } else {
                        let doc = self.shown().clone();
                        let selected = self.cover.pick(&mut self.timeline);
                        if !add {
                            selected.clear();
                        }
                        for found in &self.canvas.boxes {
                            let [x, y, w, h] = found.rect;
                            if x <= a.max(u)
                                && y <= b.max(v)
                                && x + w >= a.min(u)
                                && y + h >= b.min(v)
                                && doc
                                    .clip(&found.clip)
                                    .is_some_and(|c| !doc.is_locked(&c.track))
                            {
                                selected.insert(found.clip.clone());
                            }
                        }
                        self.timeline.show_selected(self.history.project());
                    }
                }
                _ => {}
            }
        }
        true
    }

    pub fn arrange_selected(&mut self, action: &str) {
        if self.on_cover() && matches!(action, "front" | "back") {
            return self.stack_layers(action == "front");
        }
        let doc = self.shown();
        let Some([x, y, w, h]) = self.canvas.around(self.picked()) else {
            return;
        };
        let [width, height] = self.canvas.fit().size;
        let mut edits = vec![];
        for id in self.picked() {
            let Some(clip) = doc.clip(id) else {
                continue;
            };
            if doc.is_locked(&clip.track) || self.canvas.find(id).is_none() {
                continue;
            }
            let mut content = clip.content.clone();
            content.shift(match action {
                "horizontal" => [(width - w) / 2. - x, 0.],
                "vertical" => [0., (height - h) / 2. - y],
                "front" | "back" if self.timeline.selected.len() == 1 => {
                    let track = doc.free_ids("track").next().unwrap();
                    let place = if action == "front" {
                        doc.tracks.len()
                    } else {
                        0
                    };
                    edits.push(Edit::AddTrack {
                        track: Track {
                            id: track.clone(),
                            name: clip.label.clone(),
                            ..Default::default()
                        },
                        at: place,
                    });
                    edits.push(Edit::Place {
                        clip: id.clone(),
                        to: emotion_project::Placement {
                            track,
                            start: clip.start,
                            duration: clip.duration,
                            from: clip.content.from(),
                        },
                    });
                    continue;
                }
                _ => continue,
            });
            edits.push(Edit::SetContent {
                clip: id.clone(),
                content,
            });
        }
        if !edits.is_empty() {
            self.edit_shown("Arrange layers", edits);
        }
    }
}
