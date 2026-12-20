use std::sync::{Arc, mpsc};
use std::time::Duration;

use emotion_project::{Placement, Project};
use emotion_render::{PreviewEngine, PreviewFrame, PreviewStats};
use rune::native_surface::{ByteFrame, ColorInfo, Format};
use rune::prefs::Prefs;
use rune::{Key, KeyEvent, NativeSurface, Tx, Waker};
use rune_kit::timeline::{TimelineDragTransaction, TimelineState};

use crate::layout::{Panel, Panels};
use crate::timeline;

/// How long `--playback-test` plays, in seconds.
const PLAYBACK_TEST: f64 = 8.0;

/// Names the folder the settings are saved in. Same as the bundle id in `Cargo.toml`.
const APP_ID: &str = "io.github.tuna-etech.emotion-studio";
const PANELS: &str = "panels";

/// State of the window. The project is the source of truth; the timeline mirrors it.
pub struct Studio {
    pub project: Arc<Project>,
    pub timeline: TimelineState,
    pub picture: NativeSurface,
    pub engine: PreviewEngine,
    /// What the transport bar shows, refreshed a few times a second.
    pub stats: PreviewStats,
    pub error: Option<String>,
    pub panels: Panels,
    prefs: Prefs,
    stats_at: f64,
    /// Set by `--playback-test`: when playback started, once it has.
    playback_test: Option<Option<f64>>,
    /// Frames as they get rendered, for headless runs, which have to wait for their picture.
    rendered: mpsc::Receiver<u32>,
}

impl Studio {
    pub fn new() -> Self {
        let project = Arc::new(Project::demo());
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
        // Snapshots must not depend on how this machine's window was left.
        let prefs = if rune::is_headless() {
            Prefs::memory()
        } else {
            Prefs::open(APP_ID)
        };
        let studio = Self {
            panels: prefs.get(PANELS).unwrap_or_default(),
            prefs,
            timeline: timeline::from_project(&project),
            project,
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
        self.picture.set_waker(waker);
        if has_flag("--autoplay") || self.playback_test.is_some() {
            self.engine.play();
        }
    }

    /// Follows playback. The playhead is live, so moving it does not rebuild the view.
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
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
        false
    }

    pub fn on_key(&mut self, event: &KeyEvent, _: &mut Tx) -> bool {
        match &event.key {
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
        let frame = frame.clamp(0, i64::from(self.project.duration) - 1) as u32;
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
        if let Err(error) = self.prefs.set(PANELS, &self.panels) {
            tracing::warn!(%error, "panel sizes were not saved");
        }
    }

    /// Undoes a cancelled resize.
    pub fn restore_panels(&mut self) {
        self.panels = self.prefs.get(PANELS).unwrap_or_default();
    }

    /// Writes a finished clip drag to the project and shows the result.
    pub fn on_transaction(&mut self, transaction: TimelineDragTransaction) {
        let TimelineDragTransaction::Commit { diffs, .. } = transaction else {
            return;
        };
        let mut project = Project::clone(&self.project);
        let mut changed = false;
        for diff in diffs {
            let (Ok(start), Ok(duration)) = (
                u32::try_from(diff.after_start),
                u32::try_from(diff.after_duration),
            ) else {
                continue;
            };
            let track = diff.after_track_id.as_str().to_owned();
            changed |= project.place_clip(
                diff.clip_id.as_str(),
                Placement {
                    track,
                    start,
                    duration,
                },
            );
        }
        if changed {
            self.project = Arc::new(project);
            self.engine.set_project(self.project.clone());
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
