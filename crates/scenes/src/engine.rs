//! What is needed to compile a project on a computer without Rust. `cargo xtask engine` makes the
//! folder:
//!
//! ```text
//! id          tells one engine from another
//! host        the target of rustc
//! sdk/        fframes and the engine, compiled, and the metadata of their crates
//! toolchain/  rustc, a linker and the standard library
//! stubs/      stand for Apple's SDK, only for macOS
//! ```

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub(crate) const MAC: bool = cfg!(target_os = "macos");

/// Extension of dynamic libraries.
pub const LIBRARY: &str = if MAC { "dylib" } else { "so" };

/// Names the folder instead of looking for it.
const FOLDER: &str = "EMOTION_STUDIO_ENGINE";

#[derive(Clone, Debug, PartialEq)]
pub struct Engine {
    pub root: PathBuf,
    pub id: String,
    /// The target rustc compiles for.
    pub host: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Linker {
    /// The one that comes with rustc, and stubs in place of Apple's SDK.
    Own,
    /// What `cc` finds: on a Mac, Xcode or its Command Line Tools.
    System,
}

static INSTALLED: OnceLock<PathBuf> = OnceLock::new();

/// Tells where the app keeps the engine it downloads, now or later.
pub fn installed_at(folder: PathBuf) {
    let _ = INSTALLED.set(folder);
}

impl Engine {
    pub fn at(root: &Path) -> Option<Self> {
        let root = root.canonicalize().ok()?;
        let read = |file: &str| {
            let text = fs::read_to_string(root.join(file)).ok()?;
            Some(text.trim().to_owned()).filter(|text| !text.is_empty())
        };
        let (id, host) = (read("id")?, read("host")?);
        Some(Self { root, id, host })
    }

    /// The engine of this app: beside the program, as in development, or where the app keeps the
    /// one it downloaded.
    pub fn find() -> Option<&'static Self> {
        static FOUND: OnceLock<Engine> = OnceLock::new();
        if let Some(engine) = FOUND.get() {
            return Some(engine);
        }
        // Looked for again until it is there, as it can be made while the app runs.
        let engine = match std::env::var_os(FOLDER) {
            Some(folder) => Self::at(Path::new(&folder)),
            None => {
                let program = std::env::current_exe().ok()?.canonicalize().ok()?;
                let folders = program.ancestors().skip(1).take(4);
                let near = |folder: &Path| {
                    let names = ["Resources/engine", "engine"];
                    names.iter().find_map(|name| Self::at(&folder.join(name)))
                };
                let near = folders.into_iter().find_map(near);
                near.or_else(|| Self::at(INSTALLED.get()?))
            }
        }?;
        Some(FOUND.get_or_init(|| engine))
    }

    pub fn toolchain(&self) -> PathBuf {
        self.root.join("toolchain")
    }

    pub fn sdk(&self) -> PathBuf {
        self.root.join("sdk")
    }

    pub fn stubs(&self) -> PathBuf {
        self.root.join("stubs")
    }

    pub fn standard_library(&self) -> PathBuf {
        self.target().join("lib")
    }

    pub fn library(&self) -> PathBuf {
        self.sdk().join(format!("libemotion_engine.{LIBRARY}"))
    }

    pub(crate) fn own_linker(&self) -> PathBuf {
        self.target().join("bin/rust-lld")
    }

    fn target(&self) -> PathBuf {
        self.toolchain().join("lib/rustlib").join(&self.host)
    }

    /// Those to try, the one that needs nothing installed first.
    pub(crate) fn linkers(&self) -> &'static [Linker] {
        match self.stubs().is_dir() {
            true => &[Linker::Own, Linker::System],
            false => &[Linker::System],
        }
    }
}
