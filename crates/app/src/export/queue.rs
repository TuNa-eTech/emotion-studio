//! Several projects exported one after another, through the same job as a single one. So the
//! progress, Cancel and the question on quitting work as they do there.

use super::*;
use crate::studio::Studio;
use rune::{FileDialogOptions, Tx};

enum State {
    Waiting,
    Running,
    Done,
    Failed(String),
    Stopped,
}

struct Item {
    project: String,
    title: String,
    state: State,
}

/// Exports that were asked for together.
#[derive(Default)]
pub struct Queue {
    items: Vec<Item>,
    folder: PathBuf,
}

impl Queue {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn is_running(&self) -> bool {
        let busy = |i: &Item| matches!(i.state, State::Waiting | State::Running);
        self.items.iter().any(busy)
    }

    fn running(&mut self) -> Option<&mut Item> {
        let mut items = self.items.iter_mut();
        items.find(|i| matches!(i.state, State::Running))
    }

    fn count(&self, is: fn(&State) -> bool) -> usize {
        self.items.iter().filter(|i| is(&i.state)).count()
    }

    pub fn words(&self) -> String {
        let done = self.count(|s| matches!(s, State::Done));
        let failed = self.count(|s| matches!(s, State::Failed(_)));
        let all = self.items.len();
        if self.is_running() {
            return format!("Exporting {} of {all}…", (done + failed + 1).min(all));
        }
        let mut words = format!("{done} of {all} exported to {}.", self.folder.display());
        if failed > 0 {
            words += &format!(" {failed} failed.");
        }
        words
    }

    /// How the export of a project went, and whether that is bad.
    pub fn state(&self, project: &str) -> Option<(String, bool)> {
        let item = self.items.iter().find(|i| i.project == project)?;
        Some(match &item.state {
            State::Waiting => ("Waiting to export".into(), false),
            State::Running => ("Exporting…".into(), false),
            State::Done => ("Exported".into(), false),
            State::Failed(why) => (format!("Not exported: {why}"), true),
            State::Stopped => ("Export stopped".into(), false),
        })
    }

    fn stop(&mut self) {
        for item in &mut self.items {
            if matches!(item.state, State::Waiting) {
                item.state = State::Stopped;
            }
        }
    }
}

impl Exporter {
    pub fn enqueue(&mut self, projects: Vec<(String, String)>, folder: PathBuf) {
        if self.queue.is_running() {
            return;
        }
        let item = |(project, title)| Item {
            project,
            title,
            state: State::Waiting,
        };
        self.queue = Queue {
            items: projects.into_iter().map(item).collect(),
            folder,
        };
    }

    /// Takes in how the running one ended and starts the next. `load` reads a project.
    pub(super) fn follow_queue(
        &mut self,
        load: impl Fn(&str) -> Result<(Project, Files), String>,
    ) -> bool {
        if self.job.is_some() || self.queue.is_empty() {
            return false;
        }
        let mut changed = false;
        if let Some(item) = self.queue.running() {
            changed = true;
            item.state = match &self.end {
                Some(End::Done { .. }) => State::Done,
                // Two projects can have one title. Neither replaces a file.
                Some(End::Conflict(_)) => {
                    self.launch(Policy::Both);
                    return true;
                }
                Some(End::Cancelled) | None => {
                    item.state = State::Stopped;
                    self.queue.stop();
                    return true;
                }
                Some(End::Failed(why)) => State::Failed(why.clone()),
            };
        }
        let folder = self.queue.folder.clone();
        let how = self.choice.how();
        for item in &mut self.queue.items {
            if !matches!(item.state, State::Waiting) {
                continue;
            }
            changed = true;
            match load(&item.project) {
                Ok((doc, files)) => {
                    item.state = State::Running;
                    self.request = Some(Request {
                        frames: 0..doc.duration,
                        doc: Arc::new(doc),
                        files: Arc::new(files),
                        file: folder.join(file_name(&item.title)),
                        how,
                        compile: true,
                    });
                    self.launch(Policy::Ask);
                    return true;
                }
                Err(why) => item.state = State::Failed(why),
            }
        }
        changed
    }
}

impl Studio {
    /// Asks for a folder and exports every project the form made.
    pub fn export_templates(&mut self, tx: &mut Tx) {
        let Some(form) = &self.templates.form else {
            return;
        };
        let made: Vec<(String, String)> = form
            .rows
            .iter()
            .filter_map(|row| match &row.stage {
                crate::templates::form::Stage::Made(id) => Some(id.clone()),
                _ => None,
            })
            .filter_map(|id| Some((id.clone(), self.projects.title(&id)?)))
            .collect();
        let options = FileDialogOptions {
            title: "Save the videos in".into(),
            directory: self.exporter.recent.first().cloned().or_else(movies),
            confirm_label: Some("Export".into()),
            ..FileDialogOptions::default()
        };
        tx.open_folder(options, move |s: &mut Studio, answer, _| match answer {
            Ok(Some(folder)) => s.exporter.enqueue(made.clone(), folder),
            Ok(None) => {}
            Err(error) => {
                s.templates.error = Some(format!("Couldn't open the file dialog: {error}."));
            }
        });
    }

    pub fn stop_export_queue(&mut self) {
        self.exporter.queue.stop();
        if self.exporter.queue.running().is_some() {
            self.exporter.cancel();
        }
    }

    pub(super) fn poll_export_queue(&mut self) -> bool {
        if !self.exporter.queue.is_running() || self.exporter.job.is_some() {
            return false;
        }
        // The open one may have edits that are not on the disk yet.
        self.save();
        self.projects.saver.flush();
        let library = self.projects.library().clone();
        // An agent may be halfway through writing the file of a project.
        let waiting = self.working_in();
        let waiting = waiting.into_iter().map(str::to_owned);
        let documents: std::collections::HashMap<_, _> = waiting
            .filter_map(|id| Some((id.clone(), self.document(&id)?.clone())))
            .collect();
        self.exporter.follow_queue(|id| {
            let doc = match documents.get(id) {
                Some(doc) => Project::clone(doc),
                None => library.load(id).map_err(|e| e.to_string())?,
            };
            Ok((doc, library.files(id)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finish(exporter: &mut Exporter, load: impl Fn(&str) -> Result<(Project, Files), String>) {
        for _ in 0..4000 {
            exporter.follow_queue(&load);
            if !exporter.queue.is_running() {
                return;
            }
            exporter.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the queue does not end");
    }

    fn short(title: &str) -> Project {
        Project {
            title: title.into(),
            duration: 3,
            ..Project::demo()
        }
    }

    #[test]
    fn a_queue_exports_each_project_and_one_failure_stops_no_other() {
        let _encoder = crate::test_encoder();
        let folder = tempfile::tempdir().unwrap();
        let mut exporter = Exporter::new(Choice {
            resolution: 480,
            quality: Level::Draft,
        });
        let names = [("a", "Same"), ("broken", "Broken"), ("b", "Same")];
        let names = names.map(|(id, title)| (id.to_owned(), title.to_owned()));
        exporter.enqueue(names.into(), folder.path().into());
        finish(&mut exporter, |id| match id {
            "broken" => Err("cannot be read".into()),
            _ => Ok((short("Same"), Files::default())),
        });
        assert!(folder.path().join("Same.mp4").is_file());
        assert!(folder.path().join("Same 2.mp4").is_file());
        assert!(exporter.queue.state("broken").unwrap().1);
        assert!(exporter.queue.words().starts_with("2 of 3 exported"));
    }

    #[test]
    fn cancelling_one_export_stops_the_rest_of_the_queue() {
        let mut exporter = Exporter::new(Choice::default());
        let all = [("a", "A"), ("b", "B")].map(|(a, b)| (a.to_owned(), b.to_owned()));
        exporter.enqueue(all.into(), PathBuf::new());
        exporter.queue.items[0].state = State::Running;
        exporter.end = Some(End::Cancelled);
        exporter.follow_queue(|_| panic!("nothing may start"));
        assert!(!exporter.queue.is_running());
    }
}
