//! The commands an agent runs on a project: this program under the name `studio`, in the
//! project's folder. They need no window.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use emotion_project::{Files, Project};

/// The name the program goes by when an agent runs it.
pub const NAME: &str = "studio";

const HELP: &str = "\
studio check           checks project.json and lists all that is wrong with it
studio still FRAME...  draws frames of the video as PNG files and prints their paths";

/// Most frames drawn at once.
const STILLS: usize = 12;
/// Size of a still against the video. Words stay readable.
const SCALE: f64 = 0.5;
/// How long to wait for the app to draw a frame.
const PATIENCE: Duration = Duration::from_secs(20);

/// Puts this program where an agent finds it as `studio`, and returns that folder.
///
/// A copy, because the sandboxes of agents refuse links into the person's home. Outside the
/// project, as an agent may write there, and new for every turn, as some may write here too.
pub fn install() -> std::io::Result<PathBuf> {
    let folder = std::env::temp_dir().join("emotion-agent");
    std::fs::create_dir_all(&folder)?;
    let new = folder.join(format!("{NAME}-{}", std::process::id()));
    std::fs::copy(std::env::current_exe()?, &new)?;
    std::fs::rename(new, folder.join(NAME))?;
    Ok(folder)
}

/// Runs a command if the program was called as one.
pub fn run() -> Option<ExitCode> {
    let mut args = std::env::args();
    let name = PathBuf::from(args.next()?);
    if name.file_name()? != NAME {
        return None;
    }
    let args: Vec<_> = args.collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    Some(match command(&args, Path::new(".")) {
        Ok(answer) => {
            println!("{answer}");
            ExitCode::SUCCESS
        }
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    })
}

fn command(args: &[&str], folder: &Path) -> Result<String, String> {
    match args {
        ["check"] => {
            let project = load(folder)?;
            let (clips, frames) = (project.clips.len(), project.duration);
            let seconds = f64::from(frames) / f64::from(project.fps);
            Ok(format!(
                "project.json is fine: {clips} clips, {frames} frames ({seconds:.2} s)"
            ))
        }
        ["still", frames @ ..] if (1..=STILLS).contains(&frames.len()) => {
            let project = load(folder)?;
            let frames: Vec<u32> = frames
                .iter()
                .map(|f| match f.parse() {
                    Ok(frame) if frame < project.duration => Ok(frame),
                    _ => Err(format!(
                        "{f:?} is not a frame: they go from 0 to {}",
                        project.duration - 1
                    )),
                })
                .collect::<Result<_, _>>()?;
            stills(&Arc::new(project), &frames, folder)
        }
        ["still", ..] => Err(format!("give 1 to {STILLS} frames\n\n{HELP}")),
        _ => Err(HELP.into()),
    }
}

fn load(folder: &Path) -> Result<Project, String> {
    emotion_library::review(folder, None)
        .map_err(|problems| format!("project.json cannot be used:\n{}", list(&problems)))
}

/// One line for each problem.
pub fn list(problems: &[emotion_library::Problem]) -> String {
    let lines = problems.iter().map(|problem| {
        let words = problem.to_string();
        // Everybody knows which file this is about.
        let path = words
            .rfind(" (")
            .filter(|_| words.ends_with("project.json)"));
        format!("- {}", &words[..path.unwrap_or(words.len())])
    });
    lines.collect::<Vec<_>>().join("\n")
}

fn stills(project: &Arc<Project>, frames: &[u32], folder: &Path) -> Result<String, String> {
    let folder = folder.canonicalize().map_err(|e| e.to_string())?;
    let files = Arc::new(Files {
        assets: folder.join("assets"),
        cache: folder.join(".cache"),
    });
    let mut drawn = Vec::new();
    for frame in frames {
        let path = files.cache.join(format!("still-{frame}.png"));
        emotion_render::still(project.clone(), &files, *frame, SCALE, &path)
            .or_else(|error| match ask_app(&path) {
                true => Ok(()),
                false => Err(error),
            })
            .map_err(|e| format!("frame {frame} was not drawn: {e}"))?;
        drawn.push(path.display().to_string());
    }
    Ok(drawn.join("\n"))
}

/// Has the app draw a still: the sandboxes of agents keep programs away from the GPU. Returns
/// whether it did.
fn ask_app(path: &Path) -> bool {
    let wanted = path.with_extension("want");
    // An older picture must not pass for the new one.
    let _ = std::fs::remove_file(path);
    if std::fs::write(&wanted, "").is_err() {
        return false;
    }
    let until = Instant::now() + PATIENCE;
    while wanted.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_file(&wanted);
    path.exists()
}

/// Draws the stills [`ask_app`] asks for, in the app.
pub fn draw_wanted(folder: &Path) {
    let Ok(cache) = std::fs::read_dir(folder.join(".cache")) else {
        return;
    };
    let files = cache.flatten().map(|entry| entry.path());
    for wanted in files.filter(|f| f.extension().is_some_and(|e| e == "want")) {
        let frame = wanted.file_stem().and_then(|name| {
            let frame = name.to_str()?.strip_prefix("still-")?;
            frame.parse::<u32>().ok()
        });
        if let (Some(frame), Ok(project)) = (frame, load(folder)) {
            let files = Arc::new(Files {
                assets: folder.join("assets"),
                cache: folder.join(".cache"),
            });
            let path = wanted.with_extension("png");
            let drawn = emotion_render::still(Arc::new(project), &files, frame, SCALE, &path);
            if let Err(error) = drawn {
                tracing::warn!(%error, frame, "no still for the agent");
            }
        }
        let _ = std::fs::remove_file(wanted);
    }
}

#[cfg(test)]
mod tests {
    use emotion_library::Library;

    use super::*;

    #[test]
    fn an_agent_can_check_and_look_at_a_project() {
        let root = std::env::temp_dir().join(format!("emotion-tools-{}", std::process::id()));
        let library = Library::open(&root).unwrap();
        let id = library.create(&Project::demo()).unwrap();
        let folder = library.folder(&id);

        assert!(command(&["check"], &folder).unwrap().contains("is fine"));
        let drawn = command(&["still", "0", "75"], &folder).unwrap();
        for path in drawn.lines() {
            let png = std::fs::read(path).unwrap();
            assert_eq!(&png[16..24], &[0, 0, 3, 192, 0, 0, 2, 28]);
        }
        let outside = command(&["still", "99999"], &folder).unwrap_err();
        assert!(outside.contains("is not a frame"), "{outside}");

        // In a sandbox without a GPU the app draws.
        let png = folder.join(".cache/still-30.png");
        std::thread::scope(|scope| {
            let asked = scope.spawn(|| ask_app(&png));
            while !asked.is_finished() {
                draw_wanted(&folder);
            }
            assert!(asked.join().unwrap());
        });

        std::fs::write(folder.join("project.json"), "{").unwrap();
        for args in [&["check"][..], &["still", "0"]] {
            let broken = command(args, &folder).unwrap_err();
            assert!(broken.contains("project.json is broken"), "{broken}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
