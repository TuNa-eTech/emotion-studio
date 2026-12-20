//! Finds projects outside the library and copies them in, on its own threads.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use emotion_library::{Found, Library};
use rune::Waker;

/// How far a project that was found has come.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Copying,
    /// In the library, with this id.
    Here(String),
    Failed(String),
}

enum Done {
    Found(PathBuf, Vec<Found>),
    Copied(PathBuf, Result<String, String>),
}

pub struct Finder {
    /// The folder that was looked through.
    pub folder: Option<PathBuf>,
    pub looking: bool,
    pub found: Vec<Found>,
    states: BTreeMap<PathBuf, State>,
    tell: mpsc::Sender<Done>,
    told: mpsc::Receiver<Done>,
    waker: Option<Waker>,
}

impl Default for Finder {
    fn default() -> Self {
        let (tell, told) = mpsc::channel();
        Self {
            folder: None,
            looking: false,
            found: Vec::new(),
            states: BTreeMap::new(),
            tell,
            told,
            waker: None,
        }
    }
}

impl Finder {
    pub fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    pub fn look(&mut self, library: &Library, folder: PathBuf) {
        (self.folder, self.looking) = (Some(folder.clone()), true);
        self.found.clear();
        let library = library.clone();
        self.run(move |tell| {
            let found = library.find(&folder);
            tell(Done::Found(folder, found));
        });
    }

    /// Copies projects into the library, one after the other.
    pub fn copy(&mut self, library: &Library, projects: Vec<PathBuf>) {
        let waits = |p: &PathBuf| !matches!(self.state(p), Some(State::Copying | State::Here(_)));
        let projects: Vec<_> = projects.into_iter().filter(waits).collect();
        for project in &projects {
            self.states.insert(project.clone(), State::Copying);
        }
        let library = library.clone();
        self.run(move |tell| {
            for project in projects {
                let copied = library.adopt(&project).map_err(|e| e.to_string());
                tell(Done::Copied(project, copied));
            }
        });
    }

    fn run(&self, work: impl FnOnce(&dyn Fn(Done)) + Send + 'static) {
        let (tell, waker) = (self.tell.clone(), self.waker.clone());
        std::thread::spawn(move || {
            work(&|done| {
                let _ = tell.send(done);
                if let Some(waker) = &waker {
                    waker();
                }
            });
        });
    }

    pub fn state(&self, project: &Path) -> Option<&State> {
        self.states.get(project)
    }

    pub fn is_busy(&self) -> bool {
        self.looking || self.states.values().any(|s| *s == State::Copying)
    }

    /// Takes in what is done: whether something changed, and the projects that are new here.
    pub fn poll(&mut self) -> (bool, Vec<String>) {
        let mut new = Vec::new();
        let mut changed = false;
        while let Ok(done) = self.told.try_recv() {
            changed = true;
            match done {
                // The person may have chosen another folder meanwhile.
                Done::Found(folder, found) if self.folder.as_ref() == Some(&folder) => {
                    (self.found, self.looking) = (found, false);
                }
                Done::Found(..) => {}
                Done::Copied(project, copied) => {
                    let state = match copied {
                        Ok(id) => {
                            new.push(id.clone());
                            State::Here(id)
                        }
                        Err(error) => State::Failed(error),
                    };
                    self.states.insert(project, state);
                }
            }
        }
        (changed, new)
    }

    /// Somebody removed a project, so it can be copied again.
    pub fn forget(&mut self, id: &str) {
        self.states
            .retain(|_, state| *state != State::Here(id.into()));
    }
}
