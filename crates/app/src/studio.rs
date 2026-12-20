use std::sync::{Arc, mpsc};
use std::time::Duration;

use emotion_project::{Author, Edit, History, Placement, Project};
use emotion_render::{PreviewEngine, PreviewFrame, PreviewStats};
use rune::native_surface::{ByteFrame, ColorInfo, Format};
use rune::prefs::Prefs;
use rune::{Key, KeyEvent, NativeSurface, TextEdit, Tx, Waker};
use rune_kit::timeline::{TimelineDragTransaction, TimelineState};

use crate::layout::{Panel, Panels};
use crate::projects::Projects;
use crate::theme::Theme;
use crate::timeline;

/// How long `--playback-test` plays, in seconds.
const PLAYBACK_TEST: f64 = 8.0;

/// Names the folder the settings are saved in. Same as the bundle id in `Cargo.toml`.
const APP_ID: &str = "io.github.tuna-etech.emotion-studio";
const PANELS: &str = "panels";
const OPEN: &str = "open";
const PINNED: &str = "pinned";
const THEME: &str = "theme";

/// Seconds without an edit before the project is saved.
const SAVE_AFTER: f64 = 0.5;

/// State of the window. The project in `history` is the source of truth; the timeline mirrors it.
pub struct Studio {
    pub history: History,
    pub projects: Projects,
    pub timeline: TimelineState,
    pub picture: NativeSurface,
    pub engine: PreviewEngine,
    /// What the transport bar shows, refreshed a few times a second.
    pub stats: PreviewStats,
    pub error: Option<String>,
    pub panels: Panels,
    pub theme: Theme,
    /// Set by the first `poll`, as only a `Tx` can do it.
    theme_shown: Option<Theme>,
    unsaved: bool,
    /// When to save. `None` right after an edit, which starts the wait again.
    save_at: Option<f64>,
    prefs: Prefs,
    stats_at: f64,
    /// Set by `--playback-test`: when playback started, once it has.
    playback_test: Option<Option<f64>>,
    /// Frames as they get rendered, for headless runs, which have to wait for their picture.
    rendered: mpsc::Receiver<u32>,
}

impl Studio {
    /// Opens the window on the project used last. Without a place to keep projects there is
    /// nothing to edit, so that error ends the app.
    pub fn new() -> Self {
        // Snapshots must not depend on how this machine's window was left.
        let prefs = if rune::is_headless() {
            Prefs::memory()
        } else {
            Prefs::open(APP_ID)
        };
        let opened = Projects::open(prefs.get(OPEN), prefs.get(PINNED).unwrap_or_default());
        let (mut projects, project) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                eprintln!("Không mở được thư mục dự án: {error}");
                std::process::exit(1);
            }
        };
        if rune::is_headless() {
            projects.saver.flush();
            projects.poll();
        }
        let project = Arc::new(project);
        let picture = NativeSurface::new();
        let (sender, rendered) = mpsc::channel();
        let engine = PreviewEngine::spawn(project.clone(), {
            let picture = picture.clone();
            let mut id = 0;
            let headless = rune::is_headless();
            move |frame| {
                id += 1;
                let number = frame.frame;
                if let Err(error) = picture.push_bytes(to_surface(frame), id) {
                    tracing::warn!(frame = number, %error, "preview frame was not shown");
                }
                if headless {
                    let _ = sender.send(number);
                }
            }
        });
        let studio = Self {
            panels: prefs.get(PANELS).unwrap_or_default(),
            timeline: timeline::from_project(&project),
            history: History::new(project),
            projects,
            theme: prefs.get(THEME).unwrap_or_default(),
            prefs,
            theme_shown: None,
            unsaved: false,
            save_at: None,
            picture,
            engine,
            stats: PreviewStats::default(),
            error: None,
            stats_at: 0.0,
            playback_test: has_flag("--playback-test").then_some(None),
            rendered,
        };
        studio.wait_if_headless(0);
        studio
    }

    pub fn setup(&mut self, waker: Waker) {
        self.picture.set_waker(waker.clone());
        self.projects.saver.set_waker(waker);
        if has_flag("--autoplay") || self.playback_test.is_some() {
            self.engine.play();
        }
    }

    /// Follows playback. The playhead is live, so moving it does not rebuild the view.
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        if self.theme_shown != Some(self.theme) {
            self.theme_shown = Some(self.theme);
            tx.set_color_scheme(self.theme.into());
        }
        if self.unsaved {
            let at = *self.save_at.get_or_insert(now + SAVE_AFTER);
            if now >= at {
                self.save();
            } else {
                tx.wake_at(at);
            }
        }
        let listed = self.projects.poll();
        let playing = self.engine.is_playing();
        if playing {
            self.timeline.set_playhead(i64::from(self.engine.frame()));
            tx.wake_after(Duration::from_millis(8));
        }
        if let Some(started) = &mut self.playback_test
            && now - *started.get_or_insert(now) >= PLAYBACK_TEST
        {
            let PreviewStats {
                played, dropped, ..
            } = self.engine.stats();
            let (_, on_screen) = self.picture.counts();
            println!(
                "{PLAYBACK_TEST} s: {played} frames rendered, {dropped} dropped, {on_screen} draws completed"
            );
            self.playback_test = None;
            tx.quit();
        }
        let error = self.engine.error();
        if error != self.error {
            self.error = error;
            return true;
        }
        if playing && now - self.stats_at >= 0.25 {
            self.stats_at = now;
            self.stats = self.engine.stats();
            return true;
        }
        listed
    }

    pub fn on_key(&mut self, event: &KeyEvent, _: &mut Tx) -> bool {
        match &event.key {
            _ if event.is_command('z') && event.mods.shift => self.redo(),
            _ if event.is_command('z') => self.undo(),
            Key::Text(t) if t == " " => self.toggle(),
            Key::Text(t) if t == "," => self.step(-1),
            Key::Text(t) if t == "." => self.step(1),
            _ => return false,
        }
        true
    }

    pub fn toggle(&mut self) {
        if self.engine.is_playing() {
            self.engine.pause();
            self.stats = self.engine.stats();
            self.timeline.set_playhead(i64::from(self.engine.frame()));
        } else {
            self.engine.play();
        }
    }

    pub fn step(&mut self, by: i64) {
        self.engine.pause();
        self.seek(i64::from(self.engine.frame()) + by);
    }

    pub fn seek(&mut self, frame: i64) {
        let frame = frame.clamp(0, i64::from(self.history.project().duration) - 1) as u32;
        self.timeline.set_playhead(i64::from(frame));
        self.engine.seek(frame);
        self.wait_if_headless(frame);
    }

    /// Folds or opens a panel.
    pub fn set_open(&mut self, panel: Panel, open: bool) {
        self.panels.set_open(panel, open);
        self.save_panels();
    }

    pub fn save_panels(&mut self) {
        self.remember(PANELS, &self.panels.clone());
    }

    /// Undoes a cancelled resize.
    pub fn restore_panels(&mut self) {
        self.panels = self.prefs.get(PANELS).unwrap_or_default();
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.remember(THEME, &theme);
    }

    /// Makes one undoable step of `edits`.
    pub fn edit(&mut self, label: &str, edits: impl IntoIterator<Item = Edit>) {
        match self.history.edit(label, Author::You, edits) {
            Ok(true) => self.changed(),
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(%error, label, "edit refused");
                // The timeline already shows the edit.
                self.mirror();
            }
        }
    }

    pub fn undo(&mut self) {
        if self.timeline.active_preview().is_none() && self.history.undo() {
            self.changed();
            self.mirror();
        }
    }

    pub fn redo(&mut self) {
        if self.timeline.active_preview().is_none() && self.history.redo() {
            self.changed();
            self.mirror();
        }
    }

    /// Shows the new document and plans to save it.
    fn changed(&mut self) {
        self.engine.set_project(self.history.project().clone());
        self.unsaved = true;
        self.save_at = None;
    }

    /// Makes the timeline show the document again.
    fn mirror(&mut self) {
        self.timeline = timeline::refresh(&self.timeline, self.history.project());
    }

    /// Saves now, if there is something to save.
    fn save(&mut self) {
        if std::mem::take(&mut self.unsaved) {
            self.projects.save(self.history.project().clone());
            if rune::is_headless() {
                self.projects.saver.flush();
            }
        }
    }

    /// Runs as the window closes.
    pub fn close(&mut self, _: &mut Tx) {
        self.save();
        self.projects.saver.finish();
    }

    /// Writes a finished clip drag to the project and shows the result.
    pub fn on_transaction(&mut self, transaction: TimelineDragTransaction) {
        let TimelineDragTransaction::Commit { diffs, .. } = transaction else {
            return;
        };
        let mut edits = Vec::new();
        for diff in diffs {
            let (Ok(start), Ok(duration)) = (
                u32::try_from(diff.after_start),
                u32::try_from(diff.after_duration),
            ) else {
                return self.mirror();
            };
            edits.push(Edit::Place {
                clip: diff.clip_id.as_str().into(),
                to: Placement {
                    track: diff.after_track_id.as_str().into(),
                    start,
                    duration,
                },
            });
        }
        self.edit("Di chuyển clip", edits);
    }

    pub fn open_project(&mut self, id: &str) {
        if id == self.projects.open {
            return;
        }
        self.save();
        self.projects.saver.flush();
        if let Some(project) = self.projects.switch(id) {
            self.show(project);
        }
    }

    pub fn new_project(&mut self) {
        if let Some(id) = self.projects.create() {
            self.open_project(&id);
            self.projects.search = TextEdit::default();
            self.start_renaming(&id);
        }
    }

    pub fn duplicate_project(&mut self, id: &str) {
        self.save();
        self.projects.saver.flush();
        self.projects.duplicate(id);
    }

    pub fn trash_project(&mut self, id: &str) {
        // Nothing may write to the folder after it moved.
        self.save();
        self.projects.saver.flush();
        if !self.projects.trash(id) {
            return;
        }
        self.remember_pins();
        if id != self.projects.open {
            return;
        }
        let others: Vec<_> = self.projects.entries.iter().map(|e| e.id.clone()).collect();
        let next = others.iter().find_map(|id| self.projects.switch(id));
        let next = next.or_else(|| {
            let id = self.projects.create()?;
            self.projects.switch(&id)
        });
        if let Some(project) = next {
            self.show(project);
        }
    }

    pub fn toggle_pin(&mut self, id: &str) {
        self.projects.toggle_pin(id);
        self.remember_pins();
    }

    pub fn start_renaming(&mut self, id: &str) {
        let Some(title) = self.projects.title(id) else {
            return;
        };
        let mut edit = TextEdit::new(title);
        (edit.anchor, edit.focus) = (0, edit.text.len());
        edit.focused = true;
        self.projects.renaming = Some((id.into(), edit));
    }

    pub fn finish_renaming(&mut self) {
        let Some((id, edit)) = self.projects.renaming.take() else {
            return;
        };
        let title = edit.text.trim();
        if title.is_empty() || self.projects.title(&id).as_deref() == Some(title) {
            return;
        }
        if id == self.projects.open {
            let title = title.into();
            self.edit("Đổi tên dự án", [Edit::Rename { title }]);
            self.save();
        } else {
            self.projects.rename(&id, title);
        }
    }

    /// Starts over with another document.
    fn show(&mut self, project: Project) {
        let project = Arc::new(project);
        self.engine.pause();
        self.engine.seek(0);
        self.engine.set_project(project.clone());
        self.timeline = timeline::from_project(&project);
        self.history = History::new(project);
        (self.unsaved, self.save_at) = (false, None);
        self.remember(OPEN, &self.projects.open.clone());
        self.wait_if_headless(0);
    }

    fn remember_pins(&mut self) {
        self.remember(PINNED, &self.projects.pinned.clone());
    }

    fn remember<T: serde::Serialize + ?Sized>(&mut self, key: &str, value: &T) {
        if let Err(error) = self.prefs.set(key, value) {
            tracing::warn!(%error, key, "setting not saved");
        }
    }

    fn wait_if_headless(&self, frame: u32) {
        if rune::is_headless() {
            while let Ok(rendered) = self.rendered.recv_timeout(Duration::from_secs(30)) {
                if rendered == frame {
                    break;
                }
            }
        }
    }
}

fn has_flag(flag: &str) -> bool {
    std::env::args().any(|arg| arg == flag)
}

fn to_surface(frame: PreviewFrame) -> ByteFrame {
    ByteFrame {
        width: frame.width,
        height: frame.height,
        format: Format::Bgra,
        color: ColorInfo::default(),
        planes: [frame.bgra, Vec::new()],
    }
}
