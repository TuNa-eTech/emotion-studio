use crate::{Clip, Content, Project, Size, Track, VERSION};

impl Project {
    /// A ten second composition used by the prototype: gradients, text and 40 moving shapes.
    pub fn demo() -> Self {
        let track = |id: &str, name: &str| Track {
            id: id.into(),
            name: name.into(),
            ..Track::default()
        };
        let clip = |id: &str, track: &str, start: u32, duration: u32, content: Content| Clip {
            id: id.into(),
            track: track.into(),
            label: id.into(),
            start,
            duration,
            content,
            motion: [[0.0; 2]; 2],
            fade: [12, 12],
        };

        let mut clips = vec![
            Clip {
                motion: [[0.0, 0.0], [700.0, 260.0]],
                fade: [0, 0],
                ..clip(
                    "glow",
                    "background",
                    0,
                    300,
                    Content::Glow {
                        x: 480.0,
                        y: 320.0,
                        radius: 620.0,
                        color: "#6366f1".into(),
                    },
                )
            },
            Clip {
                motion: [[0.0, 0.0], [-600.0, -200.0]],
                ..clip(
                    "glow 2",
                    "background",
                    90,
                    210,
                    Content::Glow {
                        x: 1500.0,
                        y: 820.0,
                        radius: 520.0,
                        color: "#ec4899".into(),
                    },
                )
            },
            Clip {
                motion: [[0.0, 40.0], [0.0, 0.0]],
                ..clip(
                    "title",
                    "titles",
                    15,
                    130,
                    Content::Text {
                        style: Default::default(),
                        font: None,
                        x: 960.0,
                        y: 520.0,
                        size: 150.0,
                        fill: "#ffffff".into(),
                        text: "Emotion Studio".into(),
                    },
                )
            },
            Clip {
                motion: [[0.0, 0.0], [0.0, -40.0]],
                ..clip(
                    "subtitle",
                    "titles",
                    160,
                    130,
                    Content::Text {
                        style: Default::default(),
                        font: None,
                        x: 960.0,
                        y: 560.0,
                        size: 96.0,
                        fill: "#e0e7ff".into(),
                        text: "Rune + fframes".into(),
                    },
                )
            },
            Clip {
                fade: [0, 0],
                ..clip(
                    "counter",
                    "overlay",
                    0,
                    300,
                    Content::FrameCounter {
                        x: 64.0,
                        y: 1020.0,
                        size: 40.0,
                        fill: "#c7d2fe".into(),
                    },
                )
            },
        ];
        clips.extend((0..40).map(|i| {
            let (column, row) = ((i % 10) as f32, (i / 10) as f32);
            Clip {
                label: format!("tile {i}"),
                motion: [[-200.0, 0.0], [200.0, 0.0]],
                ..clip(
                    &format!("tile-{i}"),
                    "shapes",
                    i * 4,
                    140,
                    Content::Rect {
                        x: 120.0 + column * 172.0,
                        y: 90.0 + row * 250.0,
                        width: 120.0,
                        height: 120.0,
                        radius: 24.0,
                        fill: ["#4f46e5", "#7c3aed", "#db2777", "#0ea5e9"][i as usize % 4].into(),
                    },
                )
            }
        }));

        Project {
            groups: vec![],
            version: VERSION,
            title: "Demo".into(),
            size: Size::Landscape,
            fps: 30,
            duration: 300,
            background: "#0b1020".into(),
            tracks: vec![
                track("background", "Background"),
                track("shapes", "Shapes"),
                track("titles", "Titles"),
                track("overlay", "Overlay"),
            ],
            clips,
            assets: Vec::new(),
            folders: Default::default(),
            cover: None,
            post: Default::default(),
            scenes: Default::default(),
        }
    }
}
