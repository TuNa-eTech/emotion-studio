//! Reads a document that an agent edited as a file.

use std::fs;
use std::path::{Path, PathBuf};

use emotion_project::{Project, ReviewError};
use serde_json::Value;

use crate::{CACHE, DOCUMENT, Result, at, read};

#[derive(Debug, thiserror::Error)]
pub enum Problem {
    #[error(transparent)]
    Unreadable(#[from] crate::Error),
    #[error(transparent)]
    Wrong(#[from] ReviewError),
    /// A misspelt field would otherwise be dropped without a word.
    #[error("{0} is not a field of the document")]
    Unknown(String),
}

/// Where [`keep_before`] puts the document.
fn before(folder: &Path) -> PathBuf {
    folder.join(CACHE).join("before.json")
}

/// Writes down what a project looked like before an agent edits it, for [`review`] in another
/// process.
pub fn keep_before(folder: &Path, project: &Project) -> Result<()> {
    let path = before(folder);
    let json = serde_json::to_vec(project).expect("a document is plain data");
    let cache = folder.join(CACHE);
    if cache.is_symlink() || path.is_symlink() {
        return Err(at(&path)(std::io::ErrorKind::InvalidInput.into()));
    }
    fs::create_dir_all(&cache).map_err(at(&cache))?;
    let mut temp = tempfile::NamedTempFile::new_in(&cache).map_err(at(&cache))?;
    std::io::Write::write_all(&mut temp, &json).map_err(at(&path))?;
    temp.persist(&path).map_err(|e| at(&path)(e.error))?;
    Ok(())
}

/// The document in `folder`, if it may follow the one from [`keep_before`], or `known` where the
/// caller still has that. Else all that is wrong with it.
pub fn review(
    folder: &Path,
    known: Option<&Project>,
) -> std::result::Result<Project, Vec<Problem>> {
    let one = |error: crate::Error| vec![error.into()];
    let path = folder.join(DOCUMENT);
    let mut project = read(&path).map_err(one)?;
    let json = fs::read(&path).map_err(at(&path)).map_err(one)?;
    let mut problems = unknown(&json, &project);
    let wrong = match known {
        Some(known) => project.review(known),
        // Without a document from before, only the document itself can be wrong.
        None => project.review(&match read(&before(folder)) {
            // The code from before is only known to the app.
            Ok(before) => Project {
                scenes: project.scenes.clone(),
                ..before
            },
            Err(_) => project.clone(),
        }),
    };
    problems.extend(wrong.into_iter().map(Problem::from));
    if !problems.is_empty() {
        return Err(problems);
    }
    project.settle();
    Ok(project)
}

/// Fields in `json` that reading it as a project dropped.
fn unknown(json: &[u8], project: &Project) -> Vec<Problem> {
    let (Ok(file), Ok(known)) = (
        serde_json::from_slice::<Value>(json),
        serde_json::to_value(project),
    ) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    compare(&file, &known, "", &mut found);
    found.into_iter().map(Problem::Unknown).collect()
}

fn compare(file: &Value, known: &Value, place: &str, found: &mut Vec<String>) {
    match (file, known) {
        (Value::Object(file), Value::Object(known)) => {
            for (key, value) in file {
                let place = match place {
                    "" => key.clone(),
                    _ => format!("{place}.{key}"),
                };
                match known.get(key) {
                    Some(known) => compare(value, known, &place, found),
                    None => found.push(place),
                }
            }
        }
        (Value::Array(file), Value::Array(known)) => {
            for (index, (value, known)) in file.iter().zip(known).enumerate() {
                compare(value, known, &format!("{place}[{index}]"), found);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (tempfile::TempDir, Project) {
        let folder = tempfile::tempdir().unwrap();
        let project = Project::demo();
        keep_before(folder.path(), &project).unwrap();
        (folder, project)
    }

    fn write(folder: &Path, json: &str) -> Vec<String> {
        fs::write(folder.join(DOCUMENT), json).unwrap();
        match review(folder, None) {
            Ok(_) => Vec::new(),
            Err(problems) => problems.iter().map(ToString::to_string).collect(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn saving_the_agent_baseline_rejects_redirected_files() {
        let (root, doc) = folder();
        let path = before(root.path());
        let other = root.path().join("other");
        fs::write(&other, "untouched").unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&other, path).unwrap();
        assert!(keep_before(root.path(), &doc).is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "untouched");
    }
    #[test]
    fn a_good_document_is_taken_with_its_length_set_right() {
        let (folder, mut project) = folder();
        let last = project.duration;
        project.duration = 1;
        assert!(write(folder.path(), &serde_json::to_string(&project).unwrap()).is_empty());
        assert_eq!(review(folder.path(), None).unwrap().duration, last);
    }

    #[test]
    fn mistakes_are_told_with_their_place() {
        let (folder, project) = folder();
        assert!(write(folder.path(), "{ \"version\": 2,")[0].contains("project.json is broken"));

        let mut json = serde_json::to_value(&project).unwrap();
        json["post"]["hashtags"] = "#rust".into();
        json["cover"] = serde_json::json!({ "frame": 45, "layer": [] });
        assert_eq!(
            write(folder.path(), &json.to_string()),
            [
                "cover.layer is not a field of the document",
                "post.hashtags is not a field of the document"
            ]
        );

        let mut json = serde_json::to_value(&project).unwrap();
        json["clips"][1]["colour"] = "#ffffff".into();
        json["fps"] = 60.into();
        assert_eq!(
            write(folder.path(), &json.to_string()),
            [
                "clips[1].colour is not a field of the document",
                "fps cannot be changed"
            ]
        );
    }
}
