//! Scenes written in Rust: compiles them beside the window, tells what is wrong with them, and
//! takes in what somebody writes in another program.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock, mpsc};

use emotion_project::{Edit, Files, Project, Scenes};
use rune::Waker;

use crate::studio::Studio;

type Job = (Scenes, PathBuf);
type Built = (Job, Result<(), String>);

pub struct Builder {
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Built>,
    waker: Arc<OnceLock<Waker>>,
    /// The last one asked for.
    wanted: Option<Job>,
    pub working: bool,
    /// The project has scenes and there is no engine to compile them.
    pub needs_engine: bool,
    /// What is wrong with the code. The preview goes on with the code from before.
    pub error: Option<String>,
    /// The files as they were last seen or saved, to tell what another program changed.
    on_disk: Scenes,
}

impl Builder {
    pub fn spawn() -> Self {
        let (jobs, todo) = mpsc::channel::<Job>();
        let (tell, done) = mpsc::channel();
        let waker = Arc::new(OnceLock::<Waker>::new());
        std::thread::Builder::new()
            .name("scenes".into())
            .spawn({
                let waker = waker.clone();
                move || {
                    while let Ok(first) = todo.recv() {
                        // Only the newest counts.
                        let (scenes, cache) = todo.try_iter().last().unwrap_or(first);
                        let built = emotion_scenes::build(&scenes, &cache);
                        let built = built.map(drop).map_err(|error| error.to_string());
                        if tell.send(((scenes, cache), built)).is_err() {
                            return;
                        }
                        if let Some(waker) = waker.get() {
                            waker();
                        }
                    }
                }
            })
            .expect("spawn the scenes thread");
        Self {
            jobs,
            done,
            waker,
            wanted: None,
            working: false,
            needs_engine: false,
            error: None,
            on_disk: Scenes::new(),
        }
    }

    pub fn set_waker(&self, waker: Waker) {
        let _ = self.waker.set(waker);
    }

    /// The app read or writes these files, so finding them is no news.
    pub fn saves(&mut self, scenes: &Scenes) {
        self.on_disk.clone_from(scenes);
    }

    /// Compiles the scenes of a project, unless that is done.
    fn want(&mut self, project: &Project, files: &Files) {
        self.needs_engine = !project.scenes.is_empty() && emotion_scenes::Engine::find().is_none();
        if project.scenes.is_empty() || self.needs_engine {
            (self.wanted, self.working, self.error) = (None, false, None);
            return;
        }
        let job = (project.scenes.clone(), files.cache.clone());
        if self.wanted.as_ref() == Some(&job) {
            return;
        }
        self.wanted = Some(job.clone());
        if emotion_scenes::select(&job.0, &job.1).is_some() {
            (self.working, self.error) = (false, None);
            return;
        }
        self.enqueue(job);
    }

    fn enqueue(&mut self, job: Job) {
        self.error = None;
        self.working = self.jobs.send(job).is_ok();
        if !self.working {
            self.error = Some("The scene compiler stopped.".into());
        }
    }

    /// Takes in what is done. Returns whether it is what was asked for last.
    fn poll(&mut self) -> bool {
        let wanted = self.wanted.as_ref();
        let news = self.done.try_iter().filter(|(job, _)| Some(job) == wanted);
        let Some((_, built)) = news.last() else {
            return false;
        };
        (self.working, self.error) = (false, built.err());
        true
    }
}

impl Studio {
    /// Compiles what the document has now.
    pub fn want_scenes(&mut self) {
        let project = self.history.project().clone();
        self.scenes.want(&project, &self.media.files);
        // A snapshot shows the scenes as they are.
        while rune::is_headless() && self.scenes.working {
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.poll_scenes();
        }
    }

    /// Goes on with what waited for the engine.
    pub fn engine_is_here(&mut self) {
        if self.scenes.needs_engine {
            self.want_scenes();
        }
        self.desks_got_engine();
        if let Some(viewer) = &self.media.viewer
            && viewer.needs_engine
        {
            let id = viewer.id.clone();
            self.open_viewer(&id);
        }
    }

    /// Shows scenes that were compiled. Returns whether something on screen changed.
    pub fn poll_scenes(&mut self) -> bool {
        if !self.scenes.poll() {
            return false;
        }
        if self.scenes.error.is_none() {
            emotion_scenes::select(&self.history.project().scenes, &self.media.files.cache);
            if !self.off_screen {
                self.engine.reload();
                self.pictures
                    .want(self.history.project(), &self.media.files);
            }
            // The saver leaves out the thumbnail of scenes that are not compiled.
            self.projects.draw_thumbnail(&self.projects.open);
        }
        true
    }

    /// Writes the message about a mistake. The person sends it.
    pub fn ask_to_fix_scenes(&mut self) {
        let Some(mistake) = self.scenes.error.clone() else {
            return;
        };
        self.set_open(crate::layout::Panel::Chat, true);
        let composer = &mut self.chat.composer;
        let typed = composer.text.trim();
        let ask = format!("Fix the code in src/scenes. It does not compile:\n\n{mistake}");
        *composer = rune::TextEdit::new(match typed {
            "" => ask,
            typed => format!("{typed}\n\n{ask}"),
        });
        composer.focused = true;
        self.save_chats();
    }

    /// Makes an undoable step of what another program wrote into `src/scenes`.
    pub fn follow_scene_files(&mut self) {
        // The files of an agent come with its document, a drag must not lose its ground, and a
        // save changes the files right now.
        if !self.is_idle() || self.mixing_draft.is_some() || self.projects.saving > 0 {
            return;
        }
        let folder = self.projects.library().folder(&self.projects.open);
        let Ok(now) = emotion_library::scenes(&folder) else {
            return;
        };
        let before = std::mem::replace(&mut self.scenes.on_disk, now.clone());
        let project = self.history.project().clone();
        let edits = changes(&before, &now, &project.scenes);
        if !edits.is_empty() {
            self.edit("Edit scene code", edits);
        }
    }
}

/// What another program changed, without what the app itself wrote.
fn changes(before: &Scenes, now: &Scenes, ours: &Scenes) -> Vec<Edit> {
    let names: std::collections::BTreeSet<_> = before.keys().chain(now.keys()).collect();
    let changed = names
        .into_iter()
        .filter(|name| before.get(*name) != now.get(*name) && ours.get(*name) != now.get(*name));
    changed
        .map(|name| Edit::SetScene {
            name: name.clone(),
            source: now.get(name).cloned(),
        })
        .collect()
}

/// The numbers a scene lets the person set, with their least and most: lines such as
/// `//! speed: 0..4` at its top.
pub fn ranges(source: &str) -> Vec<(String, [f64; 2])> {
    let range = |line: &str| {
        let (name, rest) = line.split_once(':')?;
        let (least, rest) = rest.split_once("..")?;
        let most = rest.split_whitespace().next()?.trim_end_matches(',');
        let (least, most): (f64, f64) = (least.trim().parse().ok()?, most.parse().ok()?);
        let fits = least.is_finite() && most.is_finite() && least < most;
        fits.then(|| (name.trim().to_owned(), [least, most]))
    };
    comments(source).filter_map(range).collect()
}

/// The props for which the person picks a font: lines such as `//! title_font: font`.
pub fn font_props(source: &str) -> Vec<String> {
    let prop = |line: &str| {
        let (name, kind) = line.split_once(':')?;
        (kind.split([',', ' ']).find(|w| !w.is_empty()) == Some("font"))
            .then(|| name.trim().to_owned())
    };
    comments(source).filter_map(prop).collect()
}

fn comments(source: &str) -> impl Iterator<Item = &str> {
    source.lines().map_while(|line| line.strip_prefix("//!"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scenes(list: &[(&str, &str)]) -> Scenes {
        let list = list.iter();
        list.map(|(name, code)| ((*name).into(), (*code).into()))
            .collect()
    }

    #[test]
    fn a_turn_waits_for_its_own_compile() {
        let mut builder = Builder::spawn();
        let (submit, pending) = mpsc::channel();
        let (finish, done) = mpsc::channel();
        builder.jobs = submit;
        builder.done = done;
        for (previous, result) in [
            (Some("old".to_string()), Ok(())),
            (None, Err("new".to_string())),
        ] {
            builder.error = previous;
            let job = (scenes(&[("a", "final")]), PathBuf::from("cache"));
            builder.wanted = Some(job.clone());
            builder.enqueue(job);
            finish
                .send((
                    (scenes(&[("a", "draft")]), PathBuf::from("cache")),
                    Err("stale".into()),
                ))
                .unwrap();
            assert!(!builder.poll());
            assert!(builder.working && builder.error.is_none());
            finish
                .send((pending.recv().unwrap(), result.clone()))
                .unwrap();
            assert!(builder.poll());
            assert!(!builder.working);
            assert_eq!(builder.error, result.err());
        }
    }

    #[test]
    fn only_what_another_program_wrote_is_a_change() {
        let before = scenes(&[("a", "1"), ("b", "1"), ("c", "1")]);
        // The app saved `a`, somebody else wrote `b` and removed `c`.
        let now = scenes(&[("a", "2"), ("b", "3")]);
        let ours = scenes(&[("a", "2"), ("b", "1"), ("c", "1"), ("d", "new")]);
        let edits = changes(&before, &now, &ours);
        let set = |name: &str, source: Option<&str>| Edit::SetScene {
            name: name.into(),
            source: source.map(Into::into),
        };
        assert_eq!(edits, [set("b", Some("3")), set("c", None)]);
        assert!(changes(&now, &now, &ours).is_empty());
    }

    #[test]
    fn a_scene_says_what_can_be_set() {
        let source = "//! Bars.\n//!\n//! speed: 0..4\n//! size: 0.5..2.5, of the frame\n\
                      //! wrong: 4..1\n//! at 3:00 .. later\nuse x;\n//! late: 0..1\n";
        assert_eq!(
            ranges(source),
            [("speed".into(), [0.0, 4.0]), ("size".into(), [0.5, 2.5])]
        );
        let source = "//! title_font: font\n//! number_font:font, for the digits\n\
                      //! Uses: fonts\n//! speed: 0..4\n\n//! late: font\n";
        assert_eq!(font_props(source), ["title_font", "number_font"]);
    }
}
