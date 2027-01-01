//! The commands an agent runs on a project: this program under the name `studio`, in the
//! project's folder. They need no window.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use emotion_project::{Content, Files, Post, Project};

/// The name the program goes by when an agent runs it.
pub const NAME: &str = "studio";

const HELP: &str = "\
studio schema          reads project.json fields, editing rules and an example
studio tools list      lists editing tools. Run studio tools run JSON during a chat turn.
studio ai visual       lists Emotion Image Gen and Emotion Video Gen options and the current request references
studio ai image REQUEST JSON   generates an image with Emotion credits. Use studio ai video REQUEST JSON for video.
studio ai observe OPERATION    read status only, including the new Media IDs when imported
studio tools place JSON    place one returned Media ID only when asked
studio ai list         lists available audio tasks. Use studio ai describe TASK for inputs.
studio ai generate JSON   runs speech, dialogue, sound or music now and auto-adds to the timeline. Charges may apply.
studio ai wait PLAN    waits up to 30 seconds for generation results
studio ai propose JSON prepares a draft for review, required for file uploads
studio ai providers    lists supported providers. Use studio ai models or studio ai list --capability TASK for offers.
studio ai voices CONNECTION   lists voices and aliases
studio ai usage        shows project request limits and reservations
studio ai status PLAN  checks a proposal. Use studio ai results PLAN for outputs.
studio fonts           lists the fonts of this project, what is written in them and which letters they lack
studio fonts search WORDS   finds fonts of Google, this computer and the Brand Kit, such as studio fonts search handwriting vietnamese
studio fonts add FAMILY:400,700i   downloads free fonts into the project during a chat turn
studio fonts release CLIP_ID   lets text leave its Brand Kit font for this turn. Only when the person asked for another font there.
studio template facts  lists the parts of this video. Use studio template save, list, show, fill and measure as studio skill video-template says.
studio skill           lists the built-in skills
studio skill video-template  reads how to save a video as a template and make videos from one
studio skill social-post     reads how to make a cover and write a post
studio skill fframes-video   reads the bundled fframes guide
studio skill fframes-video REFERENCE   reads 3d, api, audio, captions or design
studio annotation ID   shows the path of a marked frame from chat\n\
studio check           checks project.json, compiles src/scenes and lists all that is wrong
studio cover           draws the cover as a PNG file and prints its path
studio still FRAME...  draws frames of the video as PNG files and prints their paths
studio still FRAME... --around CLIP
                       draws only the part around a clip, in full size";

/// Most frames drawn at once.
const STILLS: usize = 12;
/// Size of a still against the video. Words stay readable.
const SCALE: f64 = 0.5;
/// The name of a picture of the cover, without its ending.
pub const COVER: &str = "still-cover";
/// The name of the answer about the code of scenes, without its ending.
const CODE: &str = "scene-code";
/// How long to wait for the app to draw a frame.
const PATIENCE: Duration = Duration::from_secs(20);
/// How long to wait for it to compile scenes. The first time takes the longest.
const COMPILES: Duration = Duration::from_secs(90);

/// Puts this program where an agent finds it as `studio`, and returns that folder.
///
/// A copy, because the sandboxes of agents refuse links into the person's home. Outside the
/// project, as an agent may write there, and new for every turn, as some may write here too.
pub fn install() -> std::io::Result<tempfile::TempDir> {
    let folder = command_dir()?;
    let exe = std::env::current_exe()?;
    // A test is no `studio`. Runs that measure agents bring a built one.
    #[cfg(test)]
    let exe = std::env::var_os("EMOTION_MEASURE_HELPERS")
        .map_or(exe, |folder| PathBuf::from(folder).join(NAME));
    std::fs::copy(
        &exe,
        folder
            .path()
            .join(format!("{NAME}{}", std::env::consts::EXE_SUFFIX)),
    )?;
    #[cfg(windows)]
    if let Some(bin) = exe.parent() {
        copy_windows_libraries(bin, folder.path())?;
    }
    Ok(folder)
}

/// The private helper runs outside the install folder. Bring its app-local
/// dependencies without loading arbitrary DLLs found beside the editor.
#[cfg(any(windows, test))]
fn copy_windows_libraries(bin: &Path, destination: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(bin)? {
        let entry = entry?;
        let name = entry.file_name();
        let lower = name.to_string_lossy().to_ascii_lowercase();
        let runtime = matches!(
            lower.as_str(),
            "msvcp140.dll" | "vcruntime140.dll" | "vcruntime140_1.dll"
        );
        let ffmpeg = lower
            .strip_suffix(".dll")
            .and_then(|stem| stem.rsplit_once('-'))
            .is_some_and(|(library, version)| {
                matches!(
                    library,
                    "avcodec"
                        | "avdevice"
                        | "avfilter"
                        | "avformat"
                        | "avutil"
                        | "swresample"
                        | "swscale"
                        | "postproc"
                ) && !version.is_empty()
                    && version.bytes().all(|b| b.is_ascii_digit())
            });
        if (runtime || ffmpeg) && entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), destination.join(name))?;
        }
    }
    Ok(())
}

pub(crate) fn command_dir() -> std::io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("emotion-agent-");
    #[cfg(unix)]
    let folder = {
        // Keep AF_UNIX paths short even when TMPDIR is long on macOS.
        use std::os::unix::fs::PermissionsExt;
        let folder = builder.tempdir_in("/tmp")?;
        std::fs::set_permissions(folder.path(), std::fs::Permissions::from_mode(0o700))?;
        folder
    };
    #[cfg(windows)]
    let folder = builder.tempdir()?;
    Ok(folder)
}

/// Runs a command if the program was called as one.
pub fn run() -> Option<ExitCode> {
    let mut args = std::env::args();
    let name = PathBuf::from(args.next()?);
    #[cfg(windows)]
    let is_studio = name.file_stem()?.eq_ignore_ascii_case(NAME);
    #[cfg(unix)]
    let is_studio = name.file_name()? == NAME;
    if !is_studio {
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
        ["help" | "--help"] => Ok(HELP.into()),
        ["schema"] => Ok(emotion_library::skills::PROJECT_FORMAT.into()),
        ["tools", ..] => crate::agent_tools::command(args, folder),
        ["fonts", rest @ ..] => crate::fonts::command(rest, folder),
        ["template", rest @ ..] => crate::templates::agent::command(rest, folder),
        ["ai"] | ["ai", "help" | "--help"] => Ok(HELP.into()),
        ["ai", rest @ ..] => crate::ai::bridge::command(rest, folder),
        ["skill"] => Ok(
            "studio skill fframes-video\nstudio skill social-post\nstudio skill video-template"
                .into(),
        ),
        ["skill", "video-template"] => Ok(emotion_library::skills::VIDEO_TEMPLATE.into()),
        ["skill", "social-post"] => Ok(emotion_library::skills::SOCIAL_POST.into()),
        ["skill", "fframes-video"] => Ok(emotion_library::skills::FFRAMES_VIDEO.into()),
        ["skill", _] => Err("Unknown skill. Use studio skill to list them.".into()),
        ["skill", "fframes-video", topic] => emotion_library::skills::FFRAMES_REFERENCES
            .iter()
            .find(|(name, _)| name == topic)
            .map(|(_, body)| (*body).to_owned())
            .ok_or_else(|| {
                "Unknown fframes reference. Choose 3d, api, audio, captions or design.".into()
            }),
        ["annotation", id] => {
            let file = crate::annotation::reference(folder, id)
                .filter(|p| {
                    std::fs::metadata(p)
                        .is_ok_and(|m| m.is_file() && (24..=8_000_000).contains(&m.len()))
                })
                .ok_or("No saved image for this annotation")?;
            Ok(file.display().to_string())
        }
        ["check"] => {
            let project = load(folder)?;
            let (clips, frames) = (project.clips.len(), project.duration);
            let seconds = f64::from(frames) / f64::from(project.fps);
            let code = check_code(&project, folder)?;
            let notes = crate::fonts::notes(&project, &files(folder));
            let fonts: String = notes.iter().map(|note| format!("\n- {note}")).collect();
            let fonts = match fonts.is_empty() {
                true => fonts,
                false => format!("\nFonts:{fonts}"),
            };
            Ok(format!(
                "project.json is fine: {clips} clips, {frames} frames ({seconds:.2} s){code}{fonts}{}",
                used(&project.post)
            ))
        }
        ["cover"] => {
            let project = load(folder)?;
            if project.cover.is_none() {
                return Err("There is no cover. Set `cover` in project.json first.".into());
            }
            let files = files(&folder.canonicalize().map_err(|e| e.to_string())?);
            let path = files.cache.join(format!("{COVER}.png"));
            draw_or_ask(&path, |path| draw_cover(&project, &files, path))
                .map_err(|e| format!("the cover was not drawn: {e}"))?;
            Ok(path.display().to_string())
        }
        ["still", frames @ .., "--around", clip] if (1..=STILLS).contains(&frames.len()) => {
            let project = load(folder)?;
            let found = project
                .clip(clip)
                .ok_or(format!("there is no clip {clip:?}"))?;
            if matches!(found.content, Content::Audio { .. }) {
                return Err(format!("{clip:?} is a sound: there is nothing to see"));
            }
            // The id becomes part of a file's name.
            if !is_plain(clip) {
                return Err(format!(
                    "{clip:?} cannot be drawn alone: draw the whole frame"
                ));
            }
            let frames = numbers(frames, &project)?;
            let shows = found.start..found.end();
            if let Some(frame) = frames.iter().find(|frame| !shows.contains(frame)) {
                return Err(format!(
                    "{clip:?} does not show in frame {frame}, only from {} to {}",
                    shows.start,
                    shows.end - 1
                ));
            }
            stills(&Arc::new(project), &frames, Some(clip), folder)
        }
        ["still", frames @ ..] if (1..=STILLS).contains(&frames.len()) => {
            let project = load(folder)?;
            let frames = numbers(frames, &project)?;
            stills(&Arc::new(project), &frames, None, folder)
        }
        ["still", ..] => Err(format!("give 1 to {STILLS} frames\n\n{HELP}")),
        _ => Err(HELP.into()),
    }
}

fn numbers(frames: &[&str], project: &Project) -> Result<Vec<u32>, String> {
    let number = |f: &&str| match f.parse() {
        Ok(frame) if frame < project.duration => Ok(frame),
        _ => Err(format!(
            "{f:?} is not a frame: they go from 0 to {}",
            project.duration - 1
        )),
    };
    frames.iter().map(number).collect()
}

/// Whether a clip's id can be in the name of a file.
fn is_plain(id: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    (1..=80).contains(&id.len()) && id.chars().all(plain)
}

pub(crate) fn load(folder: &Path) -> Result<Project, String> {
    crate::watch::review(folder, None)
        .map_err(|problems| format!("project.json cannot be used:\n{}", list(&problems)))
}

/// How much of what the networks take a post uses. Agents are bad at counting letters.
fn used(post: &Post) -> String {
    if *post == Post::default() {
        return String::new();
    }
    let limits = post.limits().map(|limit| {
        let over = match limit.over() {
            0 => String::new(),
            over => format!(", {over} too many"),
        };
        format!("\n- {}: {} of {}{over}", limit.name, limit.used, limit.most)
    });
    format!("\nCharacters in the post:{}", limits.concat())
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

/// The name of a still without its ending, which [`parse_name`] reads.
fn name(frame: u32, around: Option<&str>) -> String {
    match around {
        Some(clip) => format!("still-{frame}-{clip}"),
        None => format!("still-{frame}"),
    }
}

/// The frame of a still, and the clip it is drawn around.
pub fn parse_name(name: &str) -> Option<(u32, Option<&str>)> {
    let name = name.strip_prefix("still-")?;
    let (frame, clip) = match name.split_once('-') {
        Some((frame, clip)) => (frame, Some(clip)),
        None => (name, None),
    };
    let frame = frame.parse().ok()?;
    clip.is_none_or(is_plain).then_some((frame, clip))
}

pub(crate) fn draw(
    project: &Arc<Project>,
    files: &Arc<Files>,
    frame: u32,
    around: Option<&str>,
    path: &Path,
) -> Result<(), String> {
    let drawn = match around {
        Some(clip) => emotion_render::close_up(project, files, frame, clip, path),
        None => emotion_render::still(project.clone(), files, frame, SCALE, path).map(|()| true),
    };
    match drawn {
        Ok(true) => Ok(()),
        Ok(false) => Err("the clip is outside the picture or hidden".into()),
        Err(error) => Err(error.to_string()),
    }
}

fn stills(
    project: &Arc<Project>,
    frames: &[u32],
    around: Option<&str>,
    folder: &Path,
) -> Result<String, String> {
    let files = files(&folder.canonicalize().map_err(|e| e.to_string())?);
    let mut drawn = Vec::new();
    for frame in frames {
        let path = files.cache.join(format!("{}.png", name(*frame, around)));
        draw_or_ask(&path, |path| draw(project, &files, *frame, around, path))
            .map_err(|e| format!("frame {frame} was not drawn: {e}"))?;
        drawn.push(path.display().to_string());
    }
    Ok(drawn.join("\n"))
}

pub(crate) fn files(folder: &Path) -> Arc<Files> {
    Arc::new(Files {
        assets: folder.join("assets"),
        cache: folder.join(".cache"),
    })
}

pub(crate) fn draw_cover(project: &Project, files: &Arc<Files>, path: &Path) -> Result<(), String> {
    let frame = project.cover_frame().ok_or("there is no cover")?;
    draw(&Arc::new(project.cover_scene()), files, frame, None, path)
}

/// Compiles the scenes, here or in the app: the sandboxes of agents can keep this program from it.
fn check_code(project: &Project, folder: &Path) -> Result<String, String> {
    if project.scenes.is_empty() {
        return Ok(String::new());
    }
    let wrong = |mistake: String| format!("The scenes do not compile:\n{mistake}");
    let files = files(&folder.canonicalize().map_err(|e| e.to_string())?);
    match emotion_scenes::build(&project.scenes, &files.cache) {
        Ok(_) => return Ok("\nThe scenes compile.".into()),
        Err(error @ emotion_scenes::Error::Code(_)) => return Err(wrong(error.to_string())),
        Err(_) => {}
    }
    let answer = files.cache.join(format!("{CODE}.txt"));
    match ask_app(&answer, COMPILES) {
        // The app says so when it had no engine to try them.
        Ok(()) => match std::fs::read_to_string(&answer) {
            Ok(why) if !why.is_empty() => Ok(format!("\nThe scenes were not compiled. {why}")),
            _ => Ok("\nThe scenes compile.".into()),
        },
        Err(Some(why)) => Err(wrong(why)),
        Err(None) => Ok("\nThe scenes were not compiled, as Emotion Studio did not answer.".into()),
    }
}

fn draw_or_ask(path: &Path, draw: impl Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    draw(path).or_else(|error| ask_app(path, PATIENCE).map_err(|why| why.unwrap_or(error)))
}

/// Has the app make a file: the sandboxes of agents keep programs away from the GPU. An error has
/// the reason, if the app told one.
fn ask_app(path: &Path, patience: Duration) -> Result<(), Option<String>> {
    let (wanted, why) = (path.with_extension("want"), path.with_extension("why"));
    // An older answer must not pass for the new one.
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(&why);
    if std::fs::write(&wanted, "").is_err() {
        return Err(None);
    }
    let until = Instant::now() + patience;
    while wanted.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_file(&wanted);
    if path.exists() {
        return Ok(());
    }
    let told = std::fs::read_to_string(&why).ok();
    let _ = std::fs::remove_file(&why);
    Err(told)
}

// A request comes from an agent-writable cache. Publish a new file
// atomically instead of following an existing destination link in Studio.
fn publish_preview(
    path: &Path,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let cache = path.parent().ok_or("Missing preview folder")?;
    let identity = crate::file_access::directory_id(cache).map_err(|e| e.to_string())?;
    let suffix = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let temp = tempfile::Builder::new()
        .suffix(&format!(".{suffix}"))
        .tempfile_in(cache)
        .map_err(|e| e.to_string())?;
    write(temp.path())?;
    if crate::file_access::directory_id(cache).ok() != Some(identity) {
        return Err("Preview folder changed".into());
    }
    temp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

/// Makes what [`ask_app`] asks for, in the app.
pub fn draw_wanted(folder: &Path) {
    let dir = folder.join(".cache");
    if crate::file_access::directory_id(&dir).is_err() {
        return;
    }
    let Ok(cache) = std::fs::read_dir(dir) else {
        return;
    };
    let cache = cache.flatten().map(|entry| entry.path());
    for wanted in cache.filter(|f| f.extension().is_some_and(|e| e == "want")) {
        let asked = wanted.file_stem().and_then(|name| name.to_str());
        if let (Some(name), Ok(project)) = (asked, load(folder)) {
            let files = files(folder);
            let path = wanted.with_extension("png");
            let drawn = match parse_name(name) {
                Some((frame, around)) => publish_preview(&path, |out| {
                    draw(&Arc::new(project), &files, frame, around, out)
                }),
                None if name == COVER => {
                    publish_preview(&path, |out| draw_cover(&project, &files, out))
                }
                None if name == CODE => {
                    let missing = emotion_scenes::Error::NoEngine;
                    let answer = match emotion_scenes::build(&project.scenes, &files.cache) {
                        Ok(_) => Ok(String::new()),
                        Err(emotion_scenes::Error::NoEngine) => Ok(missing.to_string()),
                        Err(error) => Err(error.to_string()),
                    };
                    answer.and_then(|answer| {
                        publish_preview(&wanted.with_extension("txt"), |out| {
                            std::fs::write(out, answer).map_err(|e| e.to_string())
                        })
                    })
                }
                None => Ok(()),
            };
            if let Err(error) = drawn {
                tracing::warn!(%error, name, "no still for the agent");
                let _ = publish_preview(&wanted.with_extension("why"), |out| {
                    std::fs::write(out, error).map_err(|e| e.to_string())
                });
            }
        }
        let _ = std::fs::remove_file(wanted);
    }
}

#[cfg(test)]
mod tests {
    use emotion_library::Library;

    use super::*;

    #[cfg(unix)]
    #[test]
    fn preview_requests_cannot_write_through_a_link_to_another_project() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let lib = Library::open(temp.path()).unwrap();
        let first = lib.create(&Project::demo()).unwrap();
        let second = lib.create(&Project::demo()).unwrap();
        let folder = lib.folder(&first);
        let cache = folder.join(".cache");
        let other = lib.folder(&second).join("draft");
        std::fs::write(&other, "private").unwrap();
        symlink(&other, cache.join(format!("{CODE}.txt"))).unwrap();
        std::fs::write(cache.join(format!("{CODE}.want")), "").unwrap();
        draw_wanted(&folder);
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "private");

        let source = temp.path().join("linked");
        std::fs::create_dir(&source).unwrap();
        symlink(&cache, source.join(".cache")).unwrap();
        let request = cache.join(format!("{CODE}.want"));
        std::fs::write(&request, "").unwrap();
        draw_wanted(&source);
        assert!(request.is_file());
    }

    #[test]
    fn studio_helper_carries_only_bundled_windows_runtimes() {
        let app = tempfile::tempdir().unwrap();
        let helper = tempfile::tempdir().unwrap();
        let expected = [
            "MSVCP140.dll",
            "vcruntime140.DLL",
            "VCRUNTIME140_1.dll",
            "avcodec-63.dll",
            "SWRESAMPLE-7.DLL",
        ];
        let ignored = [
            "msvcp140d.dll",
            "vcruntime140_12.dll",
            "vcruntime140.dll.bak",
            "avcodec-.dll",
            "avcodec-fake.dll",
            "plugin-3.dll",
        ];
        for name in expected.into_iter().chain(ignored) {
            std::fs::write(app.path().join(name), name).unwrap();
        }
        std::fs::create_dir(app.path().join("avfilter-12.dll")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("plugin-3.dll", app.path().join("swscale-9.dll")).unwrap();

        copy_windows_libraries(app.path(), helper.path()).unwrap();
        for name in expected {
            assert_eq!(
                std::fs::read_to_string(helper.path().join(name)).unwrap(),
                name
            );
        }
        assert_eq!(helper.path().read_dir().unwrap().count(), expected.len());
    }

    #[test]
    fn agent_can_discover_the_document_format_without_a_project() {
        let empty = tempfile::tempdir().unwrap();
        let help = command(&["help"], empty.path()).unwrap();
        for name in [
            "schema",
            "tools list",
            "ai list",
            "annotation",
            "still",
            "cover",
            "check",
            "skill",
        ] {
            let command = format!("studio {name}");
            assert!(help.contains(&command), "{command}");
            assert!(
                emotion_library::skills::RULES.contains(&command),
                "{command}"
            );
        }
        assert!(
            command(&["schema"], empty.path())
                .unwrap()
                .contains("```json")
        );
        assert_eq!(empty.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn fframes_works_without_project_files_or_cli_skill_discovery() {
        use emotion_library::skills::{FFRAMES_VIDEO, RULES};
        let empty = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| command(args, empty.path());
        for line in run(&["skill"]).unwrap().lines() {
            assert!(RULES.contains(line), "{line}");
            let args: Vec<_> = line.split(' ').skip(1).collect();
            let name = args[1];
            assert!(run(&args).unwrap().contains(&format!("name: {name}\n")));
        }
        assert!(RULES.contains("studio skill fframes-video`"));
        assert_eq!(run(&["skill", "fframes-video"]).unwrap(), FFRAMES_VIDEO);
        for &(topic, body) in emotion_library::skills::FFRAMES_REFERENCES {
            assert_eq!(run(&["skill", "fframes-video", topic]).unwrap(), body);
        }
        assert!(run(&["skill", "fframes-video", "../../project.json"]).is_err());
        for topic in ["unknown", "../project.json", "emotion-audio", "audio", ""] {
            assert!(run(&["skill", topic]).is_err());
        }
        assert_eq!(empty.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn an_agent_can_look_at_the_cover_and_sees_how_long_the_post_is() {
        let root = tempfile::tempdir().unwrap();
        let library = Library::open(root.path()).unwrap();
        let mut project = Project::demo();
        let id = library.create(&project).unwrap();
        let folder = library.folder(&id);
        assert!(!command(&["check"], &folder).unwrap().contains('\n'));
        let none = command(&["cover"], &folder).unwrap_err();
        assert!(none.contains("no cover"), "{none}");

        project.cover = Some(emotion_project::Cover::default());
        project.post.title = "é".repeat(101);
        library.save(&id, &project).unwrap();
        let told = command(&["check"], &folder).unwrap();
        assert!(
            told.contains("- YouTube title: 101 of 100, 1 too many\n"),
            "{told}"
        );
        assert!(told.ends_with("- TikTok, Instagram: 101 of 2200"), "{told}");

        let path = command(&["cover"], &folder).unwrap();
        assert!(path.ends_with(".cache/still-cover.png"), "{path}");
        let png = PathBuf::from(path);
        assert_eq!(&std::fs::read(&png).unwrap()[1..4], b"PNG");
        // In a sandbox without a GPU the app draws.
        std::thread::scope(|scope| {
            let asked = scope.spawn(|| ask_app(&png, PATIENCE));
            while !asked.is_finished() {
                draw_wanted(&folder);
            }
            assert_eq!(asked.join().unwrap(), Ok(()));
        });
    }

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

        // Around a clip it is as large as in the video, and shows only that part.
        let close = command(&["still", "75", "--around", "title"], &folder).unwrap();
        assert!(close.ends_with("still-75-title.png"), "{close}");
        let png = std::fs::read(&close).unwrap();
        let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
        assert!((600..1920).contains(&side(16)) && (180..540).contains(&side(20)));
        for (clip, frame, why) in [
            ("nobody", "75", "there is no clip"),
            ("title", "299", "does not show in frame 299"),
            ("title", "x", "is not a frame"),
        ] {
            let refused = command(&["still", frame, "--around", clip], &folder).unwrap_err();
            assert!(refused.contains(why), "{refused}");
        }
        assert_eq!(parse_name("still-75-clip-3"), Some((75, Some("clip-3"))));
        assert_eq!(parse_name("still-75-../../x"), None);

        // In a sandbox without a GPU the app draws.
        for name in ["still-30", "still-30-title"] {
            let png = folder.join(format!(".cache/{name}.png"));
            std::thread::scope(|scope| {
                let asked = scope.spawn(|| ask_app(&png, PATIENCE));
                while !asked.is_finished() {
                    draw_wanted(&folder);
                }
                assert_eq!(asked.join().unwrap(), Ok(()));
            });
        }

        std::fs::write(folder.join("project.json"), "{").unwrap();
        for args in [&["check"][..], &["still", "0"]] {
            let broken = command(args, &folder).unwrap_err();
            assert!(broken.contains("project.json is broken"), "{broken}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "needs the engine"]
    fn an_agent_hears_of_mistakes_with_the_engine() {
        let root = tempfile::tempdir().unwrap();
        let library = Library::open(root.path()).unwrap();
        let mut project = Project::demo();
        let scene = "use emotion_engine::prelude::*;\n\npub fn draw<'a>(_: &Scene<'a>, _: \
                     &FFramesContext<'a, '_>) -> Svgr<'a> {\n    svgr!(<g></g>)\n}\n";
        project.scenes.insert("empty".into(), scene.into());
        let id = library.create(&project).unwrap();
        let folder = library.folder(&id);
        let checked = command(&["check"], &folder).unwrap();
        assert!(checked.contains("The scenes compile."), "{checked}");

        let broken = scene.replace("svgr!(<g></g>)", "nothing");
        std::fs::write(folder.join("src/scenes/empty.rs"), broken).unwrap();
        let mistake = command(&["check"], &folder).unwrap_err();
        assert!(mistake.contains("src/scenes/empty.rs"), "{mistake}");
        assert!(mistake.contains("nothing"), "{mistake}");
        // The same through the app, as in a sandbox that keeps rustc from running.
        let answer = folder.join(format!(".cache/{CODE}.txt"));
        std::thread::scope(|scope| {
            let asked = scope.spawn(|| ask_app(&answer, COMPILES));
            while !asked.is_finished() {
                draw_wanted(&folder);
            }
            let told = asked.join().unwrap().unwrap_err().unwrap();
            assert!(mistake.ends_with(&told), "{told}");
        });
    }

    #[test]
    #[ignore = "needs the engine"]
    fn the_scene_agents_learn_from_compiles_with_the_engine() {
        let format = emotion_library::skills::PROJECT_FORMAT;
        let example = |language: &str, from: usize| {
            let start = format!("```{language}\n");
            let start = from + format[from..].find(&start).unwrap() + start.len();
            &format[start..start + format[start..].find("```").unwrap()]
        };
        let about = format.find("## Scenes").unwrap();
        let mut project = Project::demo();
        let code = example("rust", about);
        project.scenes.insert("bars".into(), code.into());
        let clip = &mut project.clips[0];
        clip.content = serde_json::from_str(example("json", about)).unwrap();
        clip.fade = [0; 2];
        let root = tempfile::tempdir().unwrap();
        let library = Library::open(root.path()).unwrap();
        let folder = library.folder(&library.create(&project).unwrap());
        let png = command(&["still", "60"], &folder).unwrap();
        assert!(Path::new(&png).is_file());
        assert_eq!(crate::scenes::ranges(code), [("count".into(), [3.0, 40.0])]);
    }
}
