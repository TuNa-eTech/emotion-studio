//! Runs the scenes of a project. A project is a crate whose `main` hands them to [`run`]:
//!
//! ```sh
//! cargo run -- render film.mp4
//! cargo run -- still 75 still.png
//! ```
//!
//! The app compiles the same crate and talks to it over a pipe, see [`emotion_scenes::wire`].

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use emotion_project::{Files, Project, VERSION};
use emotion_render::{Export, Progress, Quality, install_scenes};

pub use emotion_render::{Scene, SceneSet};
pub use fframes;

mod serve;

/// All a scene needs.
pub mod prelude {
    pub use crate::Scene;
    pub use fframes::animation::{self, Easing};
    pub use fframes::{
        Clip, Color, FFramesContext, Frame, Shader, ShaderUniforms, Svgr, Transform, svgr,
    };
}

/// Lists the scenes of a crate. Each is a module with this function:
///
/// ```ignore
/// pub fn draw<'a>(scene: &Scene<'a>, ctx: &FFramesContext<'a, '_>) -> Svgr<'a>
/// ```
#[macro_export]
macro_rules! scenes {
    ($($name:ident),* $(,)?) => {
        /// Every scene of this project.
        pub struct All;

        impl $crate::SceneSet for All {
            fn draw<'a>(
                &self,
                name: &str,
                scene: &$crate::Scene<'a>,
                ctx: &$crate::fframes::FFramesContext<'a, '_>,
            ) -> Option<$crate::fframes::Svgr<'a>> {
                let _ = (scene, ctx);
                match name {
                    $(stringify!($name) => Some($name::draw(scene, ctx)),)*
                    _ => None,
                }
            }
        }
    };
}

const HELP: &str = "\
cargo run -- render <file.mp4>        draws the whole project
cargo run -- still <frame> <file.png> draws one frame";

type Result<T, E = Box<dyn Error>> = std::result::Result<T, E>;

/// The `main` of a project.
///
/// Not generic on purpose: generic code would be compiled into the project's crate, which then
/// needs the native libraries of the renderer to link.
pub fn run(scenes: &'static dyn SceneSet) -> ExitCode {
    install_scenes(scenes);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        [emotion_scenes::wire::SERVE, assets, cache] => serve::serve(Files {
            assets: assets.into(),
            cache: cache.into(),
        }),
        ["render", output] => render(Path::new(output)),
        ["still", frame, output] => still(frame, Path::new(output)),
        _ => Err(HELP.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// The project whose folder this is, or a folder above.
fn open() -> Result<(Arc<Project>, Arc<Files>)> {
    let here = std::env::current_dir()?;
    let folder = here.ancestors().find(|f| f.join("project.json").is_file());
    let folder: PathBuf = folder.ok_or("There is no project.json here.")?.into();
    let mut project: Project = serde_json::from_slice(&fs::read(folder.join("project.json"))?)?;
    if project.version > VERSION {
        return Err("The project was made by a newer version of Emotion Studio.".into());
    }
    project.check()?;
    project.upgrade();
    let files = Files {
        assets: folder.join("assets"),
        cache: folder.join(".cache"),
    };
    Ok((Arc::new(project), Arc::new(files)))
}

fn render(output: &Path) -> Result<()> {
    let (project, files) = open()?;
    let how = Export {
        scale: 1.0,
        quality: Quality::Good,
    };
    emotion_render::export(
        &project,
        &files,
        how,
        output,
        &Arc::new(Progress::default()),
    )?;
    println!("{} frames in {}", project.duration, output.display());
    Ok(())
}

fn still(frame: &str, output: &Path) -> Result<()> {
    let (project, files) = open()?;
    emotion_render::still(project, &files, frame.parse()?, 1.0, output)?;
    Ok(())
}
