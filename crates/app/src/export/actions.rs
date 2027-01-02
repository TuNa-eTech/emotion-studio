use super::*;
use crate::studio::{Studio, to_surface};
use rune::{FileDialogOptions, QuitResponse, Tx};

/// Whether the app is about to go while agents work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quitting {
    #[default]
    No,
    Asked,
    Sure,
}

impl Studio {
    pub fn show_export(&mut self, file: &Path, reveal: bool, tx: &mut Tx) {
        let shown = if reveal {
            tx.reveal_path(file)
        } else {
            tx.open_path(file)
        };
        if let Err(error) = shown {
            tracing::warn!(%error, "the video cannot be shown");
            if self.exporter.open {
                self.exporter.note = Some(error.to_string())
            }
        }
    }
    pub fn open_export(&mut self, tx: &mut Tx) {
        if self.exporter.open {
            return;
        }
        self.finish_writing();
        if self.engine.is_playing() {
            self.pause()
        }
        self.exporter.return_to = tx.focused().map(str::to_owned);
        self.exporter.open = true;
        if self.exporter.job.is_none() && self.exporter.end.is_none() {
            self.edit_export()
        }
    }

    pub fn edit_export(&mut self) {
        if self.exporter.job.is_some() {
            return;
        }
        let ex = &mut self.exporter;
        ex.end = None;
        ex.request = None;
        ex.note = None;
        let current = &self.projects.open;
        if ex.project != *current || ex.draft.name.text.is_empty() && ex.draft.folder.is_none() {
            let title = file_name(&self.history.project().title);
            ex.project.clone_from(current);
            ex.draft = Draft {
                name: TextEdit::new(stem(&title).to_owned()),
                folder: None,
                range: None,
            };
            ex.manual_folder = false;
        }
        if !ex.manual_folder {
            ex.suggest_folder();
        }
        self.export_picture()
    }

    pub fn close_export(&mut self, tx: &mut Tx) {
        let ex = &mut self.exporter;
        if ex.quitting {
            ex.quitting = false;
            tx.cancel_quit();
        }
        ex.open = false;
        if ex.job.is_none() {
            ex.end = None;
            ex.request = None;
            ex.picture = NativeSurface::new();
        }
        if let Some(key) = ex.return_to.take() {
            tx.focus(key, false)
        }
    }

    pub fn export_picture(&mut self) {
        let doc = self.history.project().clone();
        let files = self.media.files.clone();
        let frames = self.exporter.range(&doc);
        let pos = self.timeline.playhead();
        let visible = |f| doc.visible_at(f).any(|c| c.content.is_drawn());
        let frame = if frames.contains(&pos) && visible(pos) {
            pos
        } else {
            doc.clips
                .iter()
                .filter(|c| c.content.is_drawn() && c.start < frames.end && c.end() > frames.start)
                .map(|c| c.start.max(frames.start))
                .filter(|&f| visible(f))
                .min()
                .unwrap_or(frames.start)
        };
        let picture = NativeSurface::new();
        self.exporter.picture = picture.clone();
        let wake = self.exporter.waker.clone();
        let render = move || {
            if let Ok(image) = emotion_render::FrameRender::new().and_then(|mut worker| {
                worker.with_project(&doc, &files, 0.4, |f| f.render(frame, true))
            }) {
                let _ = picture.push_bytes(to_surface(image), 1);
                if let Some(w) = wake {
                    w()
                }
            }
        };
        if rune::is_headless() {
            render()
        } else {
            std::thread::spawn(render);
        }
    }

    pub fn browse_export(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Save video in".into(),
            directory: self.exporter.draft.folder.clone(),
            confirm_label: Some("Choose".into()),
            ..Default::default()
        };
        tx.open_folder(options, |s: &mut Studio, answer, _| match answer {
            Ok(Some(dir)) => {
                s.exporter.manual_folder = true;
                s.exporter.draft.folder = Some(dir);
                s.exporter.note = None;
            }
            Ok(None) => {}
            Err(e) => s.exporter.note = Some(e.to_string()),
        })
    }

    pub fn export_error(&self) -> Option<&'static str> {
        let doc = self.history.project();
        if doc.clips.is_empty() {
            return Some("Add clips to the timeline before exporting.");
        }
        let draft = &self.exporter.draft;
        if let Some(range) = &draft.range
            && (range.is_empty()
                || range.end > doc.duration
                || self.timeline.region.as_ref() != Some(range))
        {
            return Some("The In/Out range changed. Select a range again.");
        }
        if self.exporter.initial_folder.is_some() && draft.folder.is_none() {
            return Some("Checking destination…");
        }
        if self.exporter.fixed.is_some() && draft.folder.is_none() {
            return Some("Fixed folder unavailable or read-only. Choose another folder.");
        }
        draft.path().err()
    }

    pub fn start_export(&mut self) {
        if self.exporter.job.is_some() || self.export_error().is_some() {
            return;
        }
        if self.exporter.project != self.projects.open {
            return self.edit_export();
        }
        let Ok(path) = self.exporter.draft.path() else {
            return;
        };
        self.exporter.start(
            self.history.project().clone(),
            self.media.files.clone(),
            path,
        );
        self.wait_export()
    }

    pub fn resolve_export(&mut self, replace: bool) {
        let Some(End::Conflict(old)) = self.exporter.end else {
            return;
        };
        self.exporter.launch(if replace {
            Policy::Replace(old)
        } else {
            Policy::Both
        });
        self.wait_export()
    }

    fn wait_export(&mut self) {
        if rune::is_headless() {
            while self.exporter.job.is_some() {
                std::thread::sleep(Duration::from_millis(5));
                self.poll_export();
            }
        }
    }
    pub fn poll_export(&mut self) -> bool {
        let suggested = self.exporter.poll_folder();
        let changed = self.exporter.poll();
        if changed && matches!(self.exporter.end, Some(End::Done { .. })) {
            self.remember("export-folders", &self.exporter.recent.clone());
        }
        self.poll_export_queue() || changed || suggested
    }

    /// Asks before agents or an export are stopped.
    pub fn confirm_quit(&mut self, tx: &mut Tx) -> QuitResponse {
        match self.quitting {
            Quitting::Sure => return QuitResponse::Quit,
            _ if !self.working_in().is_empty() => {
                self.quitting = Quitting::Asked;
                return QuitResponse::Defer;
            }
            _ => self.quitting = Quitting::No,
        }
        if self.exporter.job.is_none() {
            return QuitResponse::Quit;
        }
        if !self.exporter.open {
            self.open_export(tx);
        }
        self.exporter.quitting = true;
        QuitResponse::Defer
    }

    /// Goes on with the work after the question whether to quit.
    pub fn stay(&mut self, tx: &mut Tx) {
        self.quitting = Quitting::No;
        tx.cancel_quit();
    }

    /// Ends the agents and the export with the app. `close` keeps what they did so far.
    pub fn stop_and_quit(&mut self, tx: &mut Tx) {
        self.quitting = Quitting::Sure;
        self.exporter.finish();
        tx.quit();
    }
}
