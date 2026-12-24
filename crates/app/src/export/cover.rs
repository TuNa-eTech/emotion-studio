//! Saves the cover as a picture. Drawing it takes a moment, so a thread does it.
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

use emotion_project::{Files, Project};
use emotion_render::Error;
use rune::{FileDialogOptions, FileDialogResult, Tx, Waker};

use super::{destination, file_name, stem};
use crate::studio::Studio;

/// JPEG comes first: sites limit the size of a cover, and a photo as a PNG is much larger.
const FORMATS: [(&str, &[&str]); 2] = [("JPEG", &["jpg", "jpeg"]), ("PNG", &["png"])];
/// More than any cover needs.
const LARGEST: u64 = 16 * 1024 * 1024;

type Saved = Result<PathBuf, String>;

/// The cover that is being saved, if one is.
#[derive(Default)]
pub struct CoverSaver {
    job: Option<(mpsc::Receiver<Saved>, JoinHandle<()>)>,
}

impl CoverSaver {
    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    fn start(&mut self, waker: Option<Waker>, save: impl FnOnce() -> Saved + Send + 'static) {
        let (report, result) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let _ = report.send(save());
            if let Some(wake) = waker {
                wake();
            }
        });
        self.job = Some((result, worker));
    }

    fn poll(&mut self) -> Option<Saved> {
        let (result, _) = self.job.as_ref()?;
        let saved = match result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(_) => Err("Drawing it stopped unexpectedly.".into()),
            Ok(saved) => saved,
        };
        self.job = None;
        Some(saved)
    }

    /// Waits for the picture, so that closing the app does not lose it.
    pub fn finish(&mut self) {
        if let Some((_, worker)) = self.job.take() {
            let _ = worker.join();
        }
    }
}

impl Studio {
    /// Asks where the cover goes and saves it as it is then.
    pub fn save_cover(&mut self, tx: &mut Tx) {
        self.finish_writing();
        let project = self.history.project().clone();
        if project.cover.is_none() || self.exporter.cover.is_busy() {
            return;
        }
        let filter = |(name, endings): (&str, &[&str])| {
            let endings = endings.iter().map(|e| (*e).to_owned()).collect();
            (name.to_owned(), endings)
        };
        let fixed = self.exporter.fixed.clone();
        let options = FileDialogOptions {
            title: "Save cover".into(),
            directory: fixed.or_else(|| self.exporter.recent.first().cloned()),
            file_name: Some(cover_name(&project.title)),
            filters: FORMATS.map(filter).to_vec(),
            confirm_label: Some("Save".into()),
            ..Default::default()
        };
        let files = self.media.files.clone();
        tx.save_file(
            options,
            move |s: &mut Studio, answer: FileDialogResult, _| match answer {
                Ok(Some(file)) => s.write_cover(project, files, file),
                Ok(None) => {}
                Err(error) => s.review.notice = Some(error.to_string()),
            },
        );
    }

    fn write_cover(&mut self, project: Arc<Project>, files: Arc<Files>, file: PathBuf) {
        if self.exporter.cover.is_busy() {
            return;
        }
        let waker = self.exporter.waker.clone();
        self.exporter.cover.start(waker, move || {
            save(&files, &file, |to| {
                emotion_render::cover(&project, &files, to).map_err(|error| match error {
                    Error::MissingRequiredMedia(name) => format!("{name} is missing."),
                    error => error.to_string(),
                })
            })
        });
        while rune::is_headless() && !self.poll_cover() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    pub fn poll_cover(&mut self) -> bool {
        let Some(saved) = self.exporter.cover.poll() else {
            return false;
        };
        self.review.notice = Some(match saved {
            Ok(file) => {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                format!("Cover saved as {name}")
            }
            Err(problem) => format!("Cover not saved. {problem}"),
        });
        true
    }
}

fn cover_name(title: &str) -> String {
    format!("{} cover.jpg", stem(&file_name(title)))
}

/// Draws beside the file and only then puts the picture in its place. The dialog has asked before
/// taking the name of a file that is there.
fn save(
    files: &Files,
    file: &Path,
    draw: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<PathBuf, String> {
    let mut to = destination::folder(files, file)?.join(file.file_name().ok_or("It has no name.")?);
    let ending = to.extension().map(|e| e.to_ascii_lowercase());
    let known = |e: &str| ending.as_ref().is_some_and(|ending| ending == e);
    let mut replaced = None;
    match FORMATS.iter().any(|(_, all)| all.iter().any(|e| known(e))) {
        true => replaced = destination::existing(&to)?,
        // Nobody was asked about the name this makes, so it must be free.
        false => to.as_mut_os_string().push(".jpg"),
    }
    let dir = to.parent().ok_or("Choose a folder.")?;
    destination::check_space(dir, LARGEST)?;
    let staging = tempfile::Builder::new()
        .prefix(".emotion-")
        .tempdir_in(dir)
        .map_err(|_| "The folder cannot be written to.")?;
    let staged = staging
        .path()
        .join("cover")
        .with_extension(to.extension().unwrap_or_default());
    draw(&staged)?;
    destination::publish(&staged, &to, replaced)?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_cover_is_named_after_its_video() {
        assert_eq!(cover_name("Tết 2027"), "Tết 2027 cover.jpg");
        assert_eq!(cover_name("a/b"), "a-b cover.jpg");
        assert_eq!(cover_name(" "), "Video cover.jpg");
    }

    #[test]
    fn a_cover_replaces_a_file_only_once_it_is_drawn() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let files = Files::default();
        let file = root.join("Tết.PNG");
        let draw = |to: &Path| {
            assert_eq!(to.extension().unwrap(), "PNG");
            assert_ne!(to.parent(), file.parent());
            fs::write(to, "new").map_err(|e| e.to_string())
        };
        assert_eq!(save(&files, &file, draw).unwrap(), file);
        fs::write(&file, "older").unwrap();
        assert!(save(&files, &file, |_| Err("no".into())).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"older");
        assert_eq!(save(&files, &file, draw).unwrap(), file);
        assert_eq!(fs::read(&file).unwrap(), b"new");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    }

    #[test]
    fn a_name_without_an_ending_gets_one_but_takes_no_other_files_place() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let write = |to: &Path| fs::write(to, "new").map_err(|e| e.to_string());
        let file = root.join("v1.2");
        let made = root.join("v1.2.jpg");
        assert_eq!(save(&Files::default(), &file, write).unwrap(), made);
        fs::write(&made, "mine").unwrap();
        assert!(save(&Files::default(), &file, write).is_err());
        assert_eq!(fs::read(&made).unwrap(), b"mine");
    }

    #[test]
    fn a_cover_stays_out_of_the_projects_own_folder() {
        let dir = tempfile::tempdir().unwrap();
        let assets = dir.path().join("assets");
        fs::create_dir(&assets).unwrap();
        let files = Files {
            assets: assets.clone(),
            cache: dir.path().join(".cache"),
        };
        for file in [dir.path().join("a.png"), assets.join("a.png")] {
            assert!(save(&files, &file, |_| panic!("drawn")).is_err());
        }
    }
}
