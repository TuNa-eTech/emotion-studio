//! Scenes written in Rust. A clip shows one by its name and hands it values. The code is part of
//! the project, so an undo, a copy and a save take it along with the timeline.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// The code of each scene by its name: `bars` is in `src/scenes/bars.rs`.
pub type Scenes = BTreeMap<String, Arc<str>>;

/// What a clip hands to its scene.
pub type Props = BTreeMap<String, Prop>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Prop {
    Flag(bool),
    Number(f64),
    Text(String),
}

impl From<&str> for Prop {
    fn from(text: &str) -> Self {
        Self::Text(text.into())
    }
}

/// Longest name of a scene.
const NAME: usize = 40;

/// Words a Rust module cannot be called, and `mod`, whose file lists the others.
const RESERVED: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate",
    "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// Whether a scene can have this name: it becomes a file and a Rust module.
pub fn is_scene_name(name: &str) -> bool {
    let first = name.bytes().next().is_some_and(|b| b.is_ascii_lowercase());
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
    first && name.len() <= NAME && name.bytes().all(plain) && !RESERVED.contains(&name)
}

/// The first line of the files this app keeps up to date.
pub const OURS: &str = "Written by Emotion Studio. Remove this line to keep your own changes.";
/// The version the engine is built with. `svgr!` needs it in the project's own manifest.
const FFRAMES: &str = "=1.5.1-rc.2";

/// The manifest of a project.
fn manifest() -> String {
    // A release has a tag with its source. Before that there is only this checkout.
    let engine = match cfg!(debug_assertions) {
        true => format!(
            "path = {:?}",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../engine")
        ),
        false => format!(
            "git = \"https://github.com/TuNa-eTech/emotion-studio\", tag = \"v{}\"",
            env!("CARGO_PKG_VERSION")
        ),
    };
    format!(
        r#"# {OURS}
[package]
name = "film"
version = "0.0.0"
edition = "2024"
publish = false

[dependencies]
fframes = {{ version = "{FFRAMES}", features = ["compile-time-svgtree"] }}
emotion-engine = {{ {engine} }}

[profile.dev]
opt-level = 2

[workspace]
"#
    )
}

/// `src/main.rs` of a project.
fn main_file() -> String {
    format!(
        "// {OURS}
//
// cargo run -- render film.mp4    draws the whole project
// cargo run -- still 75 still.png draws one frame

mod scenes;

fn main() -> std::process::ExitCode {{
    emotion_engine::run(&scenes::All)
}}
"
    )
}

/// `src/scenes/mod.rs`: every file is a module, and those with a `draw` are scenes.
fn list(scenes: &Scenes) -> String {
    let modules: String = scenes.keys().map(|n| format!("pub mod {n};\n")).collect();
    let drawn = scenes
        .iter()
        .filter(|(_, code)| code.contains("pub fn draw"));
    let names: Vec<&str> = drawn.map(|(name, _)| name.as_str()).collect();
    let names = names.join(", ");
    format!("// {OURS}\n{modules}\nemotion_engine::scenes! {{ {names} }}\n")
}

/// The files that make a crate of a folder with `src/scenes`, with their paths in it.
pub fn crate_files(scenes: &Scenes) -> [(&'static str, String); 3] {
    [
        ("Cargo.toml", manifest()),
        ("src/main.rs", main_file()),
        ("src/scenes/mod.rs", list(scenes)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clip, Content, Edit, EditError, Project};

    fn scene(props: Props) -> Content {
        Content::Scene {
            scene: "bars".into(),
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
            source_duration: None,
            from: 0,
            props,
        }
    }

    fn film() -> Project {
        let mut project = Project::new("Film");
        let source = Some("// bars".into());
        project
            .apply(Edit::SetScene {
                name: "bars".into(),
                source,
            })
            .unwrap();
        let clip = Clip {
            id: "clip-1".into(),
            track: "track-1".into(),
            label: "Bars".into(),
            start: 0,
            duration: 100,
            content: scene([("speed".into(), Prop::Number(2.0))].into()),
            motion: [[0.0; 2]; 2],
            fade: [0; 2],
        };
        project.apply(Edit::Add { clip }).unwrap();
        project
    }

    /// A project that names another fframes than the engine has does not compile.
    #[test]
    fn projects_use_the_fframes_of_the_app() {
        let workspace = include_str!("../../../Cargo.toml");
        let line = workspace.lines().find(|l| l.starts_with("fframes = "));
        assert!(manifest().contains(line.unwrap()));
    }

    #[test]
    fn a_file_without_a_draw_is_shared_code() {
        let scenes = [("bars", "pub fn draw() {}"), ("shapes", "pub fn dot() {}")];
        let scenes = scenes.map(|(name, code)| (name.into(), code.into()));
        let list = list(&scenes.into());
        assert!(list.contains("pub mod bars;\npub mod shapes;\n"));
        assert!(list.contains("scenes! { bars }"));
    }

    #[test]
    fn a_name_is_a_file_and_a_module() {
        for name in ["bars", "bars_2", "a"] {
            assert!(is_scene_name(name), "{name}");
        }
        for name in [
            "", "2bars", "Bars", "a-b", "../a", "mod", "match", "é", "_a",
        ] {
            assert!(!is_scene_name(name), "{name}");
        }
        let edit = Edit::SetScene {
            name: "../main".into(),
            source: Some("".into()),
        };
        let refused = film().apply(edit).unwrap_err();
        assert!(matches!(refused, EditError::Document(_)));
    }

    #[test]
    fn the_code_is_not_in_the_document_but_the_values_are() {
        let project = film();
        let json = serde_json::to_string(&project).unwrap();
        assert!(!json.contains("// bars"));
        let read: Project = serde_json::from_str(&json).unwrap();
        assert_eq!(read.clips, project.clips);
        let props = r##"{"on":true,"speed":2,"color":"#fff"}"##;
        let props: Props = serde_json::from_str(props).unwrap();
        assert_eq!(props["on"], Prop::Flag(true));
        assert_eq!(props["speed"], Prop::Number(2.0));
        assert_eq!(props["color"], "#fff".into());
    }

    #[test]
    fn the_second_half_of_a_cut_scene_goes_on_where_the_first_ends() {
        let mut project = film();
        project
            .apply(Edit::Split {
                clip: "clip-1".into(),
                at: 40,
                second: "clip-2".into(),
            })
            .unwrap();
        assert_eq!(project.clip("clip-1").unwrap().content.from(), 0);
        assert_eq!(project.clip("clip-2").unwrap().content.from(), 40);
    }

    #[test]
    fn version_six_scenes_gain_a_time_base_only_on_split() {
        let mut doc = serde_json::to_value(film()).unwrap();
        doc["version"] = 6.into();
        assert!(
            doc["clips"][0]["content"]["Scene"]
                .get("source_duration")
                .is_none()
        );
        let mut project: Project = serde_json::from_value(doc).unwrap();
        project.check().unwrap();
        project.version = crate::VERSION;
        for (clip, at, second) in [("clip-1", 40, "clip-2"), ("clip-2", 70, "clip-3")] {
            project
                .apply(Edit::Split {
                    clip: clip.into(),
                    at,
                    second: second.into(),
                })
                .unwrap();
        }
        let saved = serde_json::to_vec(&project).unwrap();
        let restored: Project = serde_json::from_slice(&saved).unwrap();
        assert!(restored.clips.iter().all(|c| matches!(
            c.content,
            Content::Scene {
                source_duration: Some(100),
                ..
            }
        )));
    }

    #[test]
    fn a_scene_keeps_the_media_it_names() {
        let mut project = film();
        project.assets.push(crate::Asset {
            id: "sea".into(),
            name: "sea.png".into(),
            file: "sea.png".into(),
            media: crate::Media::Image {
                width: 2,
                height: 2,
            },
        });
        assert_eq!(project.used_assets().count(), 0);
        let props = [("photo", "sea"), ("words", "at sea")];
        let props = props.map(|(name, text)| (name.into(), text.into()));
        project.clips[0].content = scene(props.into());
        assert_eq!(project.uses("sea").count(), 1);
        assert_eq!(project.used_assets().collect::<Vec<_>>(), ["sea"]);
    }

    #[test]
    fn every_locked_track_keeps_shared_code() {
        let mut p = film();
        p.tracks[0].locked = true;
        p.tracks.push(crate::Track {
            id: "other".into(),
            ..p.tracks[0].clone()
        });
        p.clips.push(Clip {
            id: "second".into(),
            track: "other".into(),
            ..p.clips[0].clone()
        });
        for first in [0, 1] {
            let mut changed = p.clone();
            changed.tracks[first].locked = false;
            changed.scenes.insert("bars".into(), "// changed".into());
            assert_eq!(
                changed.review(&p),
                [crate::ReviewError::Locked(p.tracks[1 - first].id.clone())]
            );
        }
    }

    #[test]
    fn a_locked_track_keeps_its_scene() {
        let mut project = film();
        project.tracks[0].locked = true;
        let before = project.clone();
        let change = |source: Option<&str>| Edit::SetScene {
            name: "bars".into(),
            source: source.map(Arc::from),
        };
        for edit in [change(Some("// new")), change(None)] {
            assert!(matches!(project.apply(edit), Err(EditError::Locked(_))));
        }
        assert_eq!(project, before);
        project.scenes.insert("bars".into(), "// new".into());
        assert_eq!(project.review(&before).len(), 1);
    }
}
