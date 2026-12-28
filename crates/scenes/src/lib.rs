//! Compiles the scenes of a project and runs them.
//!
//! A project is a crate that uses fframes. The app does not link it: it compiles the scenes with
//! the rustc it ships ([`build`]) into a program, and asks that program for pictures ([`Reel`]).
//! A scene that hangs or crashes takes only that program with it. On macOS both rustc and the
//! program run in a sandbox, because the code can come from anybody.

mod compile;
mod engine;
mod host;
mod reel;
pub mod wire;

pub use compile::{Error, Mistake, Program, build, build_until, latest, ready, select};
pub use engine::{Engine, LIBRARY, Linker, installed_at};
pub use host::Hosts;
pub use reel::{Layer, Reel, canvas};

pub use compile::rustc;
