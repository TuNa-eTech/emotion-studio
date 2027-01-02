use std::sync::{Arc, OnceLock, mpsc};
use std::time::Duration;

use emotion_project::{Author, Clip, Edit, History, Project};
use emotion_render::{ClipBox, PreviewEngine, PreviewFrame, PreviewStats};
use rune::native_surface::{ByteFrame, ColorInfo, Format};
use rune::prefs::Prefs;
use rune::{KeyEvent, NativeSurface, TextEdit, Tx, Waker};

use crate::bench::Bench;
use crate::canvas::{Canvas, Look};
use crate::chat::Chat;
use crate::chat_actions::CHAT;
use crate::export::{Choice, Exporter};
use crate::layout::{Panel, Panels};
use crate::media::Media;
use crate::pages::Pages;
use crate::pictures::Pictures;
use crate::post::{Editor, Tab};
use crate::projects::{NEW, Projects};
use crate::shelf::Shelf;
use crate::speaker;
use crate::theme::Theme;
use crate::timeline::{Switches, Timeline};

/// How long `--playback-test` plays, in seconds.
const PLAYBACK_TEST: f64 = 8.0;
/// Seconds it waits first, so that it does not measure the app starting.
const SETTLE: f64 = 2.0;

/// Names the folder the settings are saved in. Same as the bundle id in `Cargo.toml`.
pub(crate) const APP_ID: &str = "com.etech.emotionstudio";
/// The id before it was renamed. Names the folder to move, and the Keychain item of the first
/// builds, which was never written under the new id.
#[cfg(target_os = "macos")]
pub(crate) const OLD_APP_ID: &str = "io.github.tuna-etech.emotion-studio";
const PANELS: &str = "panels";
const OPEN: &str = "open";
const SHELF: &str = "shelf";
/// Where the pins were kept before there were folders.
const PINNED: &str = "pinned";
const THEME: &str = "theme";
const SWITCHES: &str = "timeline";
const LOOK: &str = "preview";
const EXPORT: &str = "export";

/// Seconds between two looks whether the media files are still there.
const LOOK_EVERY: f64 = 2.0;

/// Seconds without an edit before the project is saved.
const SAVE_AFTER: f64 = 0.5;

/// State of the window. The project in `history` is the source of truth.
pub struct Studio {
    /// The projects that are not on screen, by their id.
    pub desks: std::collections::HashMap<String, crate::desk::Desk>,
    /// What runs now is about one of those, so the window must not show it.
    pub off_screen: bool,
    pub quitting: crate::export::Quitting,
    /// The agent and model chosen last, while the open project goes on with others, and those.
    pub(crate) chosen: Option<[crate::chat::Choice; 2]>,
    pub splash: Option<crate::ui::splash::Splash>,
    pub history: History,
    pub projects: Projects,
    pub pages: Pages,
    pub updates: crate::updates::Updates,
    pub settings: crate::settings::Settings,
    pub ai: crate::ai::Ai,
    pub account: crate::account::Account,
    pub timeline: Timeline,
    pub canvas: Canvas,
    pub exporter: Exporter,
    pub media: Media,
    pub brand: crate::brand::Brand,
    pub dna: crate::dna::Workspace,
    pub dna_chat: crate::dna_chat::Chat,
    pub dna_editor: crate::dna_editor::Editor,
    pub templates: crate::templates::State,
    pub fonts: crate::fonts::State,
    pub chat: Chat,
    pub downloads: crate::models::Downloads,
    /// The selected clip while its volume or a fade is being dragged.
    pub mixing_draft: Option<Clip>,
    pub pictures: Pictures,
    pub scenes: crate::scenes::Builder,
    pub picture: NativeSurface,
    pub engine: PreviewEngine,
    pub monitor: speaker::Monitor,
    pub review: crate::review::Review,
    pub post: crate::post::Editor,
    pub cover: crate::cover::Shown,
    /// What the transport bar shows, refreshed a few times a second.
    pub stats: PreviewStats,
    pub error: Option<String>,
    pub panels: Panels,
    pub theme: Theme,
    /// Set by the first `poll`, as only a `Tx` can do it.
    theme_shown: Option<Theme>,
    pub(crate) unsaved: bool,
    /// When to save. `None` right after an edit, which starts the wait again.
    pub(crate) save_at: Option<f64>,
    prefs: Prefs,
    stats_at: f64,
    /// When the media files were last looked for.
    looked_at: f64,
    /// Set by `--playback-test`: when playback started, once it has.
    playback_test: Option<Option<f64>>,
    /// Set by `--timeline-test`.
    pub bench: Option<Bench>,
    rendered: mpsc::Receiver<Rendered>,
    /// Wakes the window when a frame the user can point at is ready.
    pub waker: Arc<OnceLock<Waker>>,
}

/// What the preview thread tells after a frame, if somebody needs to know.
struct Rendered {
    frame: u32,
    /// Of the engine, see [`PreviewEngine::revision`].
    revision: u64,
    boxes: Option<Vec<ClipBox>>,
    sharp: bool,
}

impl Studio {
    /// Opens the window on the project used last. Without a place to keep projects there is
    /// nothing to edit, so that error ends the app.
    pub fn new() -> Self {
        // Before anything reads or creates the folder of the new id.
        #[cfg(target_os = "macos")]
        if !rune::is_headless() {
            crate::renamed::move_old_folder();
        }
        // Snapshots must not depend on how this machine's window was left.
        let prefs = if rune::is_headless() {
            Prefs::memory()
        } else {
            Prefs::open(APP_ID)
        };
        let models = prefs.path().and_then(|p| p.parent());
        let models = models.map(|dir| dir.join("models"));
        let models = models.or_else(crate::models::engine::fixture_folder);
        if let Some(models) = &models {
            crate::models::engine::use_from(models);
        }
        let shelf = prefs.get(SHELF).unwrap_or_else(|| {
            let mut shelf = Shelf::default();
            shelf.pinned = prefs.get(PINNED).unwrap_or_default();
            shelf
        });
        let opened = Projects::open(prefs.get(OPEN), shelf);
        let (mut projects, project) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                eprintln!("Couldn't open the projects folder: {error}");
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
        let waker = Arc::new(OnceLock::<Waker>::new());
        let look: Look = prefs.get(LOOK).unwrap_or_default();
        let mut media = Media::new(projects.library(), projects.files());
        media.open(projects.files(), &project);
        let files = media.files.clone();
        let monitor = speaker::Monitor::default();
        let volume = monitor.clone();
        let speaker = Box::new(move || speaker::monitored(volume.clone()));
        let scale = look.detail.scale();
        let engine = PreviewEngine::spawn(project.clone(), files, scale, speaker, {
            let (picture, waker) = (picture.clone(), waker.clone());
            let mut id = 0;
            let headless = rune::is_headless();
            move |shown| {
                id += 1;
                let frame = shown.picture.frame;
                if let Err(error) = picture.push_bytes(to_surface(shown.picture), id) {
                    tracing::warn!(frame, %error, "preview frame was not shown");
                }
                // Playback does not need the window to think about every frame.
                if headless || shown.boxes.is_some() {
                    let _ = sender.send(Rendered {
                        frame,
                        revision: shown.revision,
                        boxes: shown.boxes,
                        sharp: shown.sharp,
                    });
                    if let Some(waker) = waker.get() {
                        waker();
                    }
                }
            }
        });
        media.browser.used = prefs.get("catalog-usage").unwrap_or_default();
        let mut studio = Self {
            desks: Default::default(),
            off_screen: false,
            quitting: Default::default(),
            chosen: None,
            splash: None,
            updates: crate::updates::Updates::new(
                prefs.get("automatic-updates").unwrap_or(true),
                prefs
                    .path()
                    .and_then(|p| p.parent())
                    .map(|dir| dir.join("updates")),
            ),
            panels: prefs.get(PANELS).unwrap_or_default(),
            timeline: Timeline::new(project.fps, prefs.get(SWITCHES).unwrap_or_default()),
            canvas: Canvas::new(look),
            exporter: Exporter::new(prefs.get(EXPORT).unwrap_or_default()),
            media,
            downloads: Default::default(),
            brand: Default::default(),
            dna: Default::default(),
            dna_chat: Default::default(),
            dna_editor: Default::default(),
            templates: Default::default(),
            fonts: Default::default(),
            chat: {
                let choice = prefs.get(CHAT);
                let saved = choice.is_some();
                let mut chat = Chat::new(choice.unwrap_or_default(), waker.clone());
                chat.selected_agent = saved;
                chat
            },
            mixing_draft: None,
            pictures: Pictures::spawn(),
            scenes: crate::scenes::Builder::spawn(),
            post: Editor::open(&project.post),
            cover: Default::default(),
            history: History::new(project),
            projects,
            pages: Pages::default(),
            theme: prefs.get(THEME).unwrap_or_default(),
            ai: crate::ai::Ai::new(),
            account: Default::default(),
            settings: crate::settings::Settings {
                section: prefs.get("settings-section").unwrap_or_default(),
                ..Default::default()
            },
            prefs,
            theme_shown: None,
            unsaved: false,
            save_at: None,
            picture,
            engine,
            monitor,
            review: Default::default(),
            stats: PreviewStats::default(),
            error: None,
            stats_at: 0.0,
            looked_at: 0.0,
            playback_test: has_flag("--playback-test").then_some(None),
            bench: None,
            rendered,
            waker,
        };
        studio
            .ai
            .sync_primary(&studio.chat.choice.access, &studio.chat.local.eleven);
        studio.exporter.fixed = studio.prefs.get("export-fixed-folder").unwrap_or_default();
        studio.exporter.recent = studio.prefs.get("export-folders").unwrap_or_default();
        if has_flag("--timeline-test") {
            studio.show(Bench::project());
            studio.bench = Some(Bench::default());
        }
        studio.refresh_dna();
        studio.chat.show(studio.read_chats());
        studio.prepare_skills(studio.chat.choice.agent);
        studio.load_review_draft();
        if let Some(models) = models {
            studio.downloads.keep_in(models);
        }
        studio.scenes.saves(&studio.history.project().scenes);
        studio.want_scenes();
        studio
            .pictures
            .want(studio.history.project(), &studio.media.files);
        if rune::is_headless() {
            studio.media.importer.flush();
            studio.poll_media();
        }
        // show() has already consumed the first sharp frame of the benchmark.
        if studio.bench.is_none() {
            studio.wait_if_headless(0);
        }
        if !rune::is_headless()
            && studio.bench.is_none()
            && studio.playback_test.is_none()
            && !has_flag("--autoplay")
        {
            studio.splash = crate::ui::splash::Splash::load();
        }
        studio
    }

    pub fn setup(&mut self, waker: Waker) {
        self.picture.set_waker(waker.clone());
        self.pictures.set_waker(waker.clone());
        self.scenes.set_waker(waker.clone());
        self.exporter.set_waker(waker.clone());
        self.media.importer.set_waker(waker.clone());
        let _ = self.media.posters.waker.set(waker.clone());
        self.pages.finder.set_waker(waker.clone());
        let _ = self.waker.set(waker.clone());
        if !rune::is_headless()
            && self.bench.is_none()
            && self.prefs.is_persistent()
            && let Some(dir) = self.prefs.path().and_then(|p| p.parent())
        {
            if !cfg!(debug_assertions) && self.playback_test.is_none() && !has_flag("--autoplay") {
                self.updates.startup();
            }
            self.downloads.startup(
                &mut self.chat.choice.access,
                dir.join("models"),
                waker.clone(),
            );
        }
        if self.bench.is_none() {
            if self.playback_test.is_none() {
                self.downloads.set_up_engine(waker.clone());
            }
            self.restore_account(waker.clone());
        }
        self.projects.saver.set_waker(waker);
        if has_flag("--autoplay") {
            self.engine.play();
        }
    }

    /// Follows playback. The playhead is live, so moving it does not rebuild the view.
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        self.poll_settings(tx);
        if self
            .chat
            .local
            .eleven
            .audio
            .as_ref()
            .is_some_and(|p| p.playing())
        {
            tx.wake_after(Duration::from_millis(150));
        }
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
        if self.bench.is_some() {
            return Bench::step(self, tx);
        }
        let mut redraw = self.projects.poll();
        redraw |= self.poll_dna_chat();
        redraw |= self.poll_brand_chat();
        redraw |= self.poll_brand_sources();
        redraw |= self.poll_dna(tx);
        redraw |= self.poll_templates();
        if let Some(splash) = &self.splash {
            if let Some(next) = splash.advance(now) {
                tx.wake_at(next);
            } else {
                self.splash = None;
                redraw = true;
            }
        }
        redraw |= self.poll_scenes();
        redraw |= self.poll_fonts() | self.poll_picker(tx);
        redraw |= self.pictures.poll();
        redraw |= self.media.posters.poll();
        redraw |= self.review.photos.poll(&mut self.review.notice);
        redraw |= self.post.poll(now);
        redraw |= self.chat.replies.poll(now);
        if self.review.photos.waiting > 0 {
            tx.wake_after(Duration::from_millis(45));
        }
        self.poll_viewer();
        if self.media.viewer.is_some() {
            tx.wake_after(Duration::from_millis(50));
            redraw = true;
        }
        if self.panels.media_open && self.pages.now == crate::pages::Page::Editor {
            match self.media.browser.tick(
                self.projects.library(),
                &self.projects.open,
                self.history.project(),
                tx,
            ) {
                Ok(news) => redraw |= news,
                Err(e) => {
                    self.media.complain(e);
                    redraw = true;
                }
            }
        }
        redraw |= self.take_rendered();
        redraw |= self.poll_export();
        redraw |= self.poll_cover();
        redraw |= self.settings.disk.poll();
        redraw |= self.poll_media();
        redraw |= self.poll_finder();
        redraw |= self.poll_downloads(tx);
        redraw |= self.poll_chat();
        if self.chat.emotion.recovery_pending() {
            tx.wake_after(Duration::from_secs(10));
        }
        redraw |= self.poll_ai(tx);
        if self.chat.local.agent_export
            && !self.chat.is_working()
            && !self.is_importing()
            && self.chat.local.agent_jobs.is_empty()
            && self.chat.local.job.is_none()
            && self.ai.auto_place.is_empty()
            && self.exporter.status().is_none()
        {
            self.chat.local.agent_export = false;
            if self.projects.verify_trust_folder() {
                self.open_export(tx);
                redraw = true;
            }
        }
        redraw |= self.poll_account(now, tx);
        redraw |= self.poll_managed(now, tx);
        let (news, wake) = self.poll_desks(now);
        redraw |= news;
        if let Some(at) = wake {
            tx.wake_at(at);
        }
        redraw |= self.poll_updates(now, tx);
        crate::ui::poll_models(self, tx);
        if self.chat.is_working() {
            tx.wake_after(Duration::from_secs(1));
        }
        if now - self.looked_at >= LOOK_EVERY {
            self.looked_at = now;
            self.follow_scene_files();
            if self.media.look_for(self.history.project()) {
                self.media.browser.invalidate();
                redraw = true;
            }
        }
        if self.exporter.status().is_some() || self.media.importer.is_copying() {
            tx.wake_after(Duration::from_millis(100));
        }
        self.follow_writing();
        let playing = self.engine.is_playing();
        if playing {
            self.show_playhead(self.engine.frame());
            // A page turning under a drag would carry the clips along.
            if self.timeline.drag.is_none() && !self.timeline.browsing.get() {
                redraw |= self.timeline.follow(self.engine.rate() < 0.0);
            }
            tx.wake_after(Duration::from_millis(8));
        }
        if let Some(started) = &mut self.playback_test
            && let at = now - *started.get_or_insert(now) - SETTLE
            && at < PLAYBACK_TEST
        {
            if at >= 0.0 && !playing {
                self.engine.play();
            }
            tx.wake_after(Duration::from_millis(8));
        } else if self.playback_test.is_some() {
            let PreviewStats {
                played,
                dropped,
                behind,
                ..
            } = self.engine.stats();
            let (_, on_screen) = self.picture.counts();
            println!(
                "{PLAYBACK_TEST} s: {played} frames rendered, {dropped} dropped, {on_screen} draws completed"
            );
            if !behind.is_zero() {
                println!(
                    "picture at most {:.1} ms behind the sound",
                    behind.as_secs_f64() * 1000.0
                );
            }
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
        redraw
    }

    pub fn on_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.key == rune::Key::Escape && self.splash.take().is_some() {
            return true;
        }
        // Selected words are copied before clips. Rune does so with the keys nobody takes.
        if tx.text_selection().is_some()
            && !event.mods.shift
            && (event.is_command('c') || event.is_command('a'))
        {
            return false;
        }
        if self.exporter.open {
            return false;
        }
        if self.pages.now == crate::pages::Page::Settings {
            return self.settings_key(event, tx);
        }
        if self.media_key(event, tx) {
            return true;
        }
        if let Some(done) = self.page_key(event, tx) {
            return done;
        }
        if tx.focused().is_some_and(|id| {
            matches!(
                id,
                "composer"
                    | "dna-context"
                    | "ask-words"
                    | "words"
                    | "comment-body"
                    | "search-media"
                    | "rename-track"
                    // What the kit calls the inside of every field it draws.
                    | "input"
            ) || id.starts_with("media-item-")
                || id == "media-list"
        }) && event.key != rune::Key::Escape
        {
            return false;
        }
        if self.timeline.drag.is_some()
            || self.timeline.ruler_drag.is_some()
            || self.timeline.reordering.is_some()
        {
            if event.key == rune::Key::Escape {
                self.timeline.cancel_drag();
                if let Some(d) = self.timeline.ruler_drag.take() {
                    self.set_region(d.before);
                }
                if self.timeline.reordering.take().is_some() {
                    self.try_out(self.history.project().clone());
                }
            }
            return true;
        }
        if self.review_key(event, tx) || self.canvas_key(event, tx) || self.cover_key(event) {
            return true;
        }
        match event.is_command('z') {
            true if event.mods.shift => self.redo(),
            true => self.undo(),
            false => return self.timeline_key(event),
        }
        true
    }

    pub fn toggle(&mut self) {
        if self.hold_review(crate::review::Leave::Play) {
            return;
        }
        self.review.active = None;
        if self.engine.is_playing() {
            self.pause();
        } else {
            self.show_tab(Tab::Video);
            self.timeline.browsing.set(false);
            self.engine.play_at(self.review.rate());
        }
    }

    pub fn pause(&mut self) {
        self.engine.pause();
        self.stats = self.engine.stats();
        self.show_playhead(self.playhead());
    }

    pub fn step(&mut self, by: i64) {
        self.engine.pause();
        self.seek(i64::from(self.playhead()) + by);
        self.timeline.follow(by < 0);
    }

    pub fn seek(&mut self, frame: i64) {
        if frame != i64::from(self.playhead()) && self.hold_review(crate::review::Leave::Go(frame))
        {
            return;
        }
        self.review.active = None;
        if self.on_cover() {
            self.show_tab(Tab::Video);
        }
        let frame = frame.clamp(0, i64::from(self.history.project().duration) - 1) as u32;
        self.show_playhead(frame);
        let moves = frame != self.engine.frame();
        self.engine.seek(frame);
        if moves {
            self.wait_if_headless(frame);
        }
    }

    /// Moves the playhead on the timeline and on the seek bar.
    pub(crate) fn show_playhead(&mut self, frame: u32) {
        self.timeline.set_playhead(frame);
        // The cover has the seek bar for its own frame.
        if !self.on_cover() {
            self.canvas.set_playhead(frame, self.history.project());
        }
    }

    /// Shows `project` in the preview only, as a change would make it.
    pub fn try_out(&mut self, project: Arc<Project>) {
        let project = match self.on_cover() {
            true => Arc::new(project.cover_scene()),
            false => project,
        };
        self.engine.set_project(project);
        self.wait_if_headless(self.engine.frame());
    }

    /// Takes in where the clips are. Returns whether that is news.
    fn take_rendered(&mut self) -> bool {
        let current = (self.engine.revision(), self.engine.frame());
        let boxes = self
            .rendered
            .try_iter()
            .filter_map(|r| {
                if (r.revision, r.frame) != current {
                    return None;
                }
                if r.sharp {
                    self.review.ready = Some(current);
                }
                r.boxes
            })
            .last();
        let news = boxes.is_some_and(|boxes| {
            let news = boxes != self.canvas.boxes;
            self.canvas.boxes = boxes;
            news
        });
        // Nobody sees the boxes while nothing is selected.
        news && !self.picked().is_empty()
    }

    /// Folds or opens a panel.
    pub fn set_open(&mut self, panel: Panel, open: bool) {
        if self.review.focus && panel == Panel::Chat && !open {
            self.review.focus = false;
        }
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
        if self.locked() {
            return;
        }
        let before = self.history.project().clone();
        match self.history.edit(label, Author::You, edits) {
            Ok(true) => {
                self.changed();
                self.dna_learn(&before);
            }
            Ok(false) => {}
            Err(error) => {
                self.review.notice = Some(format!("{label} · {error}"));
                tracing::warn!(%error, label, "edit refused");
            }
        }
    }

    pub fn undo(&mut self) {
        if self.is_idle() && self.history.undo() {
            self.changed();
        }
    }

    pub fn redo(&mut self) {
        if self.is_idle() && self.history.redo() {
            self.changed();
        }
    }

    /// Whether nothing is half done that a change would pull away.
    pub fn is_idle(&self) -> bool {
        self.timeline.drag.is_none() && self.canvas.drag.is_none() && !self.chat.is_working()
    }

    /// Shows the new document and plans to save it.
    pub fn changed(&mut self) {
        self.show_document();
        self.save_soon();
    }

    /// Saves once nothing changed for a moment.
    pub fn save_soon(&mut self) {
        self.unsaved = true;
        self.save_at = None;
    }

    /// Shows the document as it is now.
    pub fn show_document(&mut self) {
        self.mixing_draft = None;
        let project = self.history.project();
        self.post.show(&project.post);
        if self.off_screen {
            return self.follow_document();
        }
        if !self.on_cover() {
            self.engine.set_project(project.clone());
        }
        self.want_scenes();
        let project = self.history.project();
        self.media.look_for(project);
        self.pictures.want(project, &self.media.files);
        if self
            .media
            .browser
            .directory
            .as_ref()
            .is_some_and(|d| !project.folders.contains(d))
        {
            self.media.browser.directory = None;
        }
        self.media
            .browser
            .folder_rects
            .retain(|path, _| project.folders.contains(path));
        self.media.browser.invalidate();
        self.media.browser.confirm.clear();
        if self.media.browser.source == crate::browser::MediaSource::Project {
            self.media
                .browser
                .selected
                .retain(|id| project.asset(id).is_some());
        }
        self.timeline.changed(project);
        let end = project.duration;
        if let Some(r) = self.timeline.region.clone().filter(|r| r.end > end) {
            self.set_region((r.start < end).then_some(r.start..end));
        }
        // The video may have become shorter.
        self.show_playhead(self.playhead());
        match self.on_cover() {
            true => self.show_cover(),
            false => self.wait_if_headless(self.engine.frame()),
        }
    }

    /// The document of a project that is not on screen changed.
    fn follow_document(&mut self) {
        self.want_scenes();
        let project = self.history.project().clone();
        self.media.look_for(&project);
        self.timeline.changed(&project);
        let end = project.duration;
        let region = self.timeline.region.take().filter(|r| r.start < end);
        self.timeline.region = region.map(|r| r.start..r.end.min(end));
        self.show_playhead(self.playhead());
    }

    /// Saves now, if there is something to save.
    pub fn save(&mut self) {
        if self.unsaved {
            // What another program wrote since must not be written over.
            self.follow_scene_files();
        }
        if std::mem::take(&mut self.unsaved) {
            self.scenes.saves(&self.history.project().scenes);
            self.projects.save(self.history.project().clone());
            if rune::is_headless() {
                self.projects.saver.flush();
            }
        }
    }

    /// Runs as the window closes.
    pub fn close(&mut self, _: &mut Tx) {
        self.updates.shutdown();
        self.save_review_draft();
        self.close_dna_chat();
        self.stop_desks();
        self.close_chat();
        self.exporter.finish();
        self.media.importer.finish();
        self.poll_media();
        self.save();
        self.close_desks();
        self.projects.saver.finish();
    }

    pub fn save_switches(&mut self) {
        self.remember::<Switches>(SWITCHES, &self.timeline.switches.clone());
    }

    pub fn set_look(&mut self, change: impl FnOnce(&mut Look)) {
        let before = self.canvas.look.detail;
        change(&mut self.canvas.look);
        let look = self.canvas.look;
        if look.detail != before {
            self.engine.set_scale(look.detail.scale());
            self.wait_if_headless(self.engine.frame());
        }
        self.remember(LOOK, &look);
    }

    pub fn set_choice(&mut self, change: impl FnOnce(&mut Choice)) {
        change(&mut self.exporter.choice);
        let choice = self.exporter.choice;
        self.remember(EXPORT, &choice);
    }

    pub fn open_project(&mut self, id: &str) {
        if id == self.projects.open {
            return;
        }
        self.get_up();
        self.sit_down(id, true);
    }

    pub fn new_project(&mut self) {
        if let Some(id) = self.projects.create(NEW) {
            self.visit(&id);
            self.pages.archived = false;
            // Its name is typed in its row.
            self.set_open(Panel::Sidebar, true);
            self.start_renaming(&id);
        }
    }

    pub fn duplicate_project(&mut self, id: &str) {
        if self.is_taken(id) {
            return;
        }
        self.save();
        self.projects.saver.flush();
        self.projects.duplicate(id);
    }

    pub fn trash_project(&mut self, id: &str) {
        // Nothing may write to the folder after it moved.
        let open = id == self.projects.open;
        if self.is_taken(id) {
            return;
        }
        self.media.importer.stop(id);
        let key = crate::projects::trust_key(self.projects.library(), id);
        self.save();
        self.projects.saver.flush();
        if !self.projects.trash(id) {
            if open {
                self.media.prepare(self.history.project());
            }
            return;
        }
        self.pages.finder.forget(id);
        self.remember_shelf();
        if let Some(key) = key {
            self.ai.hold(&key);
        }
        self.desks.remove(id);
        if !open {
            return;
        }
        // The archive is the last place to look for another one.
        let mut others: Vec<_> = self.projects.entries.iter().map(|e| e.id.clone()).collect();
        others.sort_by_key(|id| self.projects.shelf.is_archived(id));
        if !others.iter().any(|id| self.sit_down(id, false))
            && let Some(id) = self.projects.create(NEW)
        {
            self.sit_down(&id, false);
        }
    }

    pub fn start_renaming(&mut self, id: &str) {
        let folder = self.projects.shelf.folder(id).map(|f| f.name.clone());
        let Some(title) = folder.or_else(|| self.projects.title(id)) else {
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
        if self.projects.shelf.folder(&id).is_some() {
            if !title.is_empty() {
                self.arrange(|shelf| shelf.rename_folder(&id, title));
            }
            return;
        }
        if title.is_empty() || self.projects.title(&id).as_deref() == Some(title) {
            return;
        }
        if id == self.projects.open {
            let title = title.into();
            self.edit("Rename project", [Edit::Rename { title }]);
            self.save();
        } else if !self.is_taken(&id) {
            let edit = Edit::Rename {
                title: title.into(),
            };
            let renamed = self.with_desk(&id, |s| {
                s.edit("Rename project", [edit]);
                s.save();
            });
            if renamed.is_none() {
                self.projects.rename(&id, title);
            }
        }
    }

    /// Opens this project again the next time.
    pub(crate) fn remember_open(&mut self) {
        let open = self.projects.open.clone();
        self.projects.shelf.opened(&open, crate::shelf::now());
        self.remember(OPEN, &open);
        self.remember_shelf();
    }

    pub(crate) fn catalog_usage(&self) -> std::collections::HashMap<String, u32> {
        self.prefs.get("catalog-usage").unwrap_or_default()
    }

    pub fn remember_shelf(&mut self) {
        self.remember(SHELF, &self.projects.shelf.clone());
    }

    // A copied chat may display its history but must not resume another
    // folder's CLI session. Keep the association on this device only.
    fn cli_session_key(&self, agent: emotion_agent::Agent, id: &str) -> Option<String> {
        let folder = self.projects.trust_key.as_deref()?;
        if agent == emotion_agent::Agent::Emotion || id.is_empty() {
            return None;
        }
        let fingerprint =
            emotion_ai_core::digest(format!("{folder}:{}:{id}", agent.id()).as_bytes());
        Some(format!("chat-session-{fingerprint}"))
    }

    pub(crate) fn remember_cli_session(&mut self, agent: emotion_agent::Agent, id: &str) {
        if let Some(key) = self.cli_session_key(agent, id)
            && self.prefs.get::<bool>(&key) != Some(true)
        {
            self.remember(&key, &true);
        }
    }

    pub(crate) fn owns_cli_session(&self, agent: emotion_agent::Agent, id: &str) -> bool {
        self.cli_session_key(agent, id)
            .is_some_and(|key| self.prefs.get::<bool>(&key) == Some(true))
    }

    pub fn project_trusted(&self) -> bool {
        self.settings
            .always_allow(&self.prefs, self.projects.trust_key.as_deref())
    }

    pub fn toggle_always_allow(&mut self) {
        self.set_project_trusted(!self.project_trusted());
    }

    pub fn set_project_trusted(&mut self, trusted: bool) {
        if trusted && !self.projects.verify_trust_folder() {
            return;
        }
        let Some(key) = &self.projects.trust_key else {
            return;
        };
        self.settings.save(&mut self.prefs, key, &trusted);
        if self.settings.failed.contains_key(key) {
            self.local_error(
                "Always allow changed for this session only. Retry saving in Settings.",
            );
        }
        if !trusted {
            self.give_back_queue();
        }
    }

    pub fn remember<T: serde::Serialize + ?Sized>(&mut self, key: &str, value: &T) {
        self.settings.save(&mut self.prefs, key, value)
    }
    pub fn retry_preferences(&mut self) {
        self.settings.retry(&mut self.prefs)
    }

    pub fn wait_if_headless(&mut self, frame: u32) {
        let revision = self.engine.revision();
        // Playback has moved on by the time its frames are here.
        while rune::is_headless()
            && !self.off_screen
            && !self.engine.is_playing()
            && let Ok(rendered) = self.rendered.recv_timeout(Duration::from_secs(30))
        {
            self.canvas.boxes = rendered.boxes.unwrap_or_default();
            if rendered.sharp {
                self.review.ready = Some((rendered.revision, rendered.frame));
            }
            if rendered.sharp && (rendered.frame, rendered.revision) == (frame, revision) {
                break;
            }
        }
    }
}

fn has_flag(flag: &str) -> bool {
    std::env::args().any(|arg| arg == flag)
}

pub(crate) fn to_surface(frame: PreviewFrame) -> ByteFrame {
    ByteFrame {
        width: frame.width,
        height: frame.height,
        format: Format::Bgra,
        color: ColorInfo::default(),
        planes: [frame.bgra, Vec::new()],
    }
}
