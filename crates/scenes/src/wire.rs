//! What the app and the program of a project say to each other: a line of JSON each way. The
//! pixels of a picture follow the line that announces them.

use emotion_project::Project;
use serde::{Deserialize, Serialize};

/// Changes with the messages. Both sides come from the same release, but not in development.
pub const VERSION: u32 = 1;

/// The argument that makes a program answer.
pub const SERVE: &str = "serve";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    /// Draws from this project from now on. It has nothing but scenes.
    Open { project: Box<Project>, scale: f64 },
    Frame {
        frame: u32,
        /// From light copies of videos, where there are some.
        light: bool,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    /// The first line of a program.
    Hello(u32),
    Opened,
    /// `width * height * 4` bytes of premultiplied RGBA follow.
    Frame {
        width: u32,
        height: u32,
    },
    Failed(String),
}
