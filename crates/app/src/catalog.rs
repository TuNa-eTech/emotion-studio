//! Designs of the Catalog, drawn natively. A thumbnail, a preview and the final insertion all use the same clips.
use emotion_project::{Clip, Content, Edit, Project, Prop, Props, Scenes, Size, Track};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogPreset {
    pub id: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    pub tags: &'static str,
}
pub const GROUPS: [&str; 6] = [
    "All",
    "Titles",
    "Lower Thirds",
    "Backgrounds",
    "Overlays",
    "Motion",
];
pub const PRESETS: [CatalogPreset; 11] = [
    preset("clean", "Clean Title", 1, "heading fade intro"),
    preset("slide", "Slide Title", 1, "heading motion intro"),
    preset("speaker", "Speaker Name", 2, "interview name role"),
    preset("product", "Product Label", 2, "price shop label"),
    preset("glow", "Soft Glow", 3, "light gradient"),
    preset("shapes", "Moving Shapes", 3, "geometric circles"),
    preset("corner", "Corner Badge", 4, "new badge tag"),
    preset("highlight", "Highlight Bar", 4, "key point caption"),
    preset("plasma", "Plasma", 3, "scene rust shader motion colors"),
    preset("burst", "Radial Burst", 5, "scene rust ring bars audio"),
    preset(
        "count_up",
        "Count Up",
        5,
        "scene rust number statistic ring",
    ),
];
/// Scenes written in Rust, by the id of their preset. A project gets a copy to change.
const CODE: [(&str, &str); 3] = [
    ("plasma", include_str!("../scenes/plasma.rs")),
    ("burst", include_str!("../scenes/burst.rs")),
    ("count_up", include_str!("../scenes/count_up.rs")),
];
fn code(scene: &str) -> Option<&'static str> {
    CODE.iter()
        .find(|(name, _)| *name == scene)
        .map(|(_, code)| *code)
}

/// The presets this app can show: scenes need an engine that compiles them, there or to download.
pub fn presets() -> impl Iterator<Item = &'static CatalogPreset> {
    let engine = crate::models::engine::is_available();
    PRESETS.iter().filter(move |p| engine || !p.is_scene())
}

impl CatalogPreset {
    pub fn is_scene(&self) -> bool {
        code(self.id).is_some()
    }
}

/// Edits that give a project the code its new `clips` show. Where the project has other code
/// under that name, the clips get a new one.
pub fn bring_code(p: &Project, clips: &mut [Clip]) -> Vec<Edit> {
    let mut edits = Vec::new();
    for clip in clips {
        let Content::Scene { scene, .. } = &mut clip.content else {
            continue;
        };
        let Some(source) = code(scene) else { continue };
        let names = (1..).map(|n| match n {
            1 => scene.clone(),
            n => format!("{scene}_{n}"),
        });
        let name = names
            .into_iter()
            .find(|name| p.scenes.get(name).is_none_or(|own| **own == *source))
            .expect("there is always another number");
        if !p.scenes.contains_key(&name) {
            edits.push(Edit::SetScene {
                name: name.clone(),
                source: Some(source.into()),
            });
        }
        *scene = name;
    }
    edits
}

/// For an agent: the code that `clips` show and the project does not have.
pub fn missing_code(p: &Project, clips: &[Clip]) -> String {
    let scenes = clips.iter().filter_map(|clip| clip.content.scene());
    let missing = scenes.filter_map(|(name, _)| {
        let source = code(name).filter(|_| !p.scenes.contains_key(name))?;
        Some(format!(
            "\nWrite this to src/scenes/{name}.rs first:\n```rust\n{source}```"
        ))
    });
    missing.collect()
}
const fn preset(
    id: &'static str,
    title: &'static str,
    group: usize,
    tags: &'static str,
) -> CatalogPreset {
    CatalogPreset {
        id,
        title,
        group: GROUPS[group],
        tags,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variant {
    pub preset: CatalogPreset,
    pub warm: bool,
}
impl Variant {
    pub fn key(self) -> String {
        format!(
            "v1-{}-{}",
            self.preset.id,
            if self.warm { "warm" } else { "cool" }
        )
    }
    pub fn name(self) -> String {
        format!(
            "{} · {}",
            self.preset.title,
            if self.warm { "Coral" } else { "Mint" }
        )
    }
    /// The picture of a scene for as long as there is no engine to draw it.
    pub fn poster(self) -> Option<&'static [u8]> {
        macro_rules! posters {
            ($($id:literal)*) => {
                match (self.preset.id, self.warm) {
                    $(($id, false) => Some(include_bytes!(concat!("../assets/scenes/", $id, "-cool.png"))),
                    ($id, true) => Some(include_bytes!(concat!("../assets/scenes/", $id, "-warm.png"))),)*
                    _ => None,
                }
            };
        }
        posters!("plasma" "burst" "count_up")
    }
    pub fn background(self) -> bool {
        self.preset.group == GROUPS[3]
    }
    pub fn duration(self, fps: u32) -> u32 {
        fps.saturating_mul(if self.background() { 6 } else { 4 })
    }

    pub fn clips(self, size: Size, fps: u32) -> Vec<Clip> {
        let [w, h] = size.pixels().map(|n| n as f32);
        let u = w.min(h) / 1080.;
        let (x, y) = (w / 2., h / 2.);
        let (ink, accent, secondary) = if self.warm {
            ("#341e36", "#ffab85", "#ec4770")
        } else {
            ("#0b2134", "#66efcf", "#3269db")
        };
        let dir = if self.warm { -1. } else { 1. };
        let duration = self.duration(fps);
        let mut result = Vec::new();
        let mut layer = |label: &str, content: Content, dx: f32, dy: f32| {
            let n = result.len();
            let fade = if self.background() {
                0
            } else {
                (fps / 4).max(1)
            };
            result.push(Clip {
                id: format!("clip-{n}"),
                track: format!("track-{n}"),
                label: format!("{} · {label}", self.preset.title),
                start: 0,
                duration,
                content,
                motion: [[dx * dir * u, dy * u], [0., 0.]],
                fade: [fade, fade],
            });
        };
        let rect = |x: f32, y: f32, width: f32, height: f32, r: f32, c: &str| Content::Rect {
            x,
            y,
            width: width * u,
            height: height * u,
            radius: r * u,
            fill: c.into(),
        };
        let text = |x: f32, y: f32, size: f32, c: &str, t: &str| Content::Text {
            style: Default::default(),
            font: None,
            x,
            y,
            size: size * u,
            fill: c.into(),
            text: t.into(),
        };
        let scene = |rect: [f32; 4], props: &[(&str, f64)]| {
            let numbers = props
                .iter()
                .map(|(name, value)| ((*name).to_owned(), Prop::Number(*value)));
            let color = if self.background() { secondary } else { accent };
            let mut props: Props = numbers.collect();
            props.insert("color".into(), color.into());
            Content::Scene {
                scene: self.preset.id.into(),
                x: rect[0],
                y: rect[1],
                width: rect[2],
                height: rect[3],
                source_duration: None,
                from: 0,
                props,
            }
        };
        let middle = [x - 400. * u, y - 400. * u, 800. * u, 800. * u];
        let white = "#ffffff";
        match self.preset.id {
            "clean" => {
                layer(
                    "Rule",
                    rect(x - 70. * u, y + 85. * u, 140., 9., 4., accent),
                    0.,
                    0.,
                );
                layer(
                    "Heading",
                    text(x, y + 24. * u, 112., white, "Your title"),
                    0.,
                    0.,
                );
            }
            "slide" => {
                layer(
                    "Panel",
                    rect(x - 425. * u, y - 95. * u, 850., 190., 16., accent),
                    -80.,
                    0.,
                );
                layer(
                    "Heading",
                    text(x, y + 34. * u, 98., ink, "Next chapter"),
                    -80.,
                    0.,
                );
            }
            "speaker" => {
                let (l, b) = (w * 0.07, h - 280. * u);
                layer("Panel", rect(l, b, 620., 174., 24., ink), -40., 0.);
                layer(
                    "Accent",
                    rect(l + 18. * u, b + 26. * u, 9., 122., 4., accent),
                    -40.,
                    0.,
                );
                layer(
                    "Name",
                    text(l + 320. * u, b + 76. * u, 58., white, "Speaker name"),
                    -40.,
                    0.,
                );
                layer(
                    "Role",
                    text(l + 320. * u, b + 132. * u, 36., accent, "Role / Company"),
                    -40.,
                    0.,
                );
            }
            "product" => {
                let b = h - 236. * u;
                layer(
                    "Panel",
                    rect(x - 390. * u, b, 780., 130., 65., ink),
                    0.,
                    48.,
                );
                layer(
                    "Label",
                    text(x - 100. * u, b + 82. * u, 52., white, "Product name"),
                    0.,
                    48.,
                );
                layer(
                    "Price",
                    text(x + 258. * u, b + 84. * u, 60., accent, "$99"),
                    0.,
                    48.,
                );
            }
            "glow" | "shapes" => {
                layer(
                    "Base",
                    Content::Rect {
                        x: 0.,
                        y: 0.,
                        width: w,
                        height: h,
                        radius: 0.,
                        fill: ink.into(),
                    },
                    0.,
                    0.,
                );
                for (cx, cy, r, c, d) in [
                    (w * 0.18, h * 0.24, 495., secondary, 175.),
                    (w * 0.82, h * 0.8, 370., accent, -190.),
                ] {
                    let shape = if self.preset.id == "glow" {
                        Content::Glow {
                            x: cx,
                            y: cy,
                            radius: r * u,
                            color: c.into(),
                        }
                    } else {
                        rect(cx - r * u, cy - r * u, r * 2., r * 2., r, c)
                    };
                    layer("Light", shape, d, d * 0.45);
                }
            }
            "corner" => {
                let l = w - 300. * u;
                layer("Badge", rect(l, 74. * u, 216., 90., 45., accent), 0., -30.);
                layer(
                    "Label",
                    text(l + 108. * u, 136. * u, 48., ink, "NEW"),
                    0.,
                    -30.,
                );
            }
            "highlight" => {
                layer(
                    "Bar",
                    rect(x - 365. * u, y - 22. * u, 730., 85., 10., accent),
                    -45.,
                    0.,
                );
                layer(
                    "Label",
                    text(x, y + 35. * u, 86., ink, "Key point"),
                    -45.,
                    0.,
                );
            }
            "plasma" => {
                let all = scene([0., 0., w, h], &[("speed", 1.), ("zoom", 5.)]);
                layer("Scene", all, 0., 0.);
            }
            "burst" => {
                let bars = scene(middle, &[("count", 90.), ("speed", 4.)]);
                layer("Scene", bars, 0., 0.);
            }
            "count_up" => {
                let number = scene(middle, &[("to", 100.), ("seconds", 2.)]);
                layer("Scene", number, 0., 0.);
            }
            _ => unreachable!(),
        }
        result
    }
    pub fn preview(self, size: Size, fps: u32) -> Project {
        let clips = self.clips(size, fps);
        let tracks = clips
            .iter()
            .map(|c| Track {
                id: c.track.clone(),
                name: c.label.clone(),
                ..Track::default()
            })
            .collect();
        Project {
            size,
            fps,
            duration: self.duration(fps),
            scenes: self.code(),
            clips,
            tracks,
            background: "#182334".into(),
            ..Project::new(self.name())
        }
    }
    fn code(self) -> Scenes {
        let own = code(self.preset.id).map(|code| (self.preset.id.into(), code.into()));
        own.into_iter().collect()
    }
    pub fn insert(self, p: &Project, start: u32) -> (Vec<Edit>, Vec<String>) {
        let mut clips = self.clips(p.size, p.fps);
        let mut edits = bring_code(p, &mut clips);
        let mut selected = Vec::new();
        let mut tracks = p.free_ids("track");
        let mut ids = p.free_ids("clip");
        let base = if self.background() { 0 } else { p.tracks.len() };
        for (i, mut clip) in clips.into_iter().enumerate() {
            clip.id = ids.next().unwrap();
            clip.track = tracks.next().unwrap();
            clip.start = start;
            selected.push(clip.id.clone());
            edits.push(Edit::AddTrack {
                track: Track {
                    id: clip.track.clone(),
                    name: clip.label.clone(),
                    ..Track::default()
                },
                at: base + i,
            });
            edits.push(Edit::Add { clip });
        }
        (edits, selected)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use emotion_project::{Author, History};
    #[test]
    fn every_variant_uses_editable_layers_and_one_undo() {
        for preset in PRESETS {
            for warm in [false, true] {
                for size in Size::ALL {
                    let v = Variant { preset, warm };
                    let preview = v.preview(size, 25);
                    preview.check().unwrap();
                    let p = Project {
                        size,
                        fps: 25,
                        ..Project::demo()
                    };
                    let (edits, ids) = v.insert(&p, 75);
                    let mut h = History::new(p.clone().into());
                    h.edit("insert", Author::You, edits).unwrap();
                    assert!(h.project().review(&p).is_empty());
                    for (i, id) in ids.iter().enumerate() {
                        let c = h.project().clip(id).unwrap();
                        assert_eq!(c.content, preview.clips[i].content);
                        assert_eq!(c.start, 75);
                    }
                    assert!(h.undo());
                    assert_eq!(**h.project(), p);
                    assert!(h.redo());
                }
            }
        }
    }

    #[test]
    fn a_scene_brings_its_code_once_and_spares_code_with_its_name() {
        let preset = PRESETS.into_iter().find(CatalogPreset::is_scene).unwrap();
        let variant = Variant {
            preset,
            warm: false,
        };
        let mut p = Project::demo();
        let shown = |p: &Project, clip: &str| {
            let (scene, _) = p.clip(clip).unwrap().content.scene().unwrap();
            scene.to_owned()
        };
        let insert = |p: &mut Project| {
            let (edits, clips) = variant.insert(p, 0);
            edits.into_iter().for_each(|edit| p.apply(edit).unwrap());
            shown(p, &clips[0])
        };
        assert_eq!(insert(&mut p), "plasma");
        assert_eq!(insert(&mut p), "plasma");
        assert_eq!(p.scenes.len(), 1);

        // The person changed the code. The next one from the catalog is as it was.
        p.apply(Edit::SetScene {
            name: "plasma".into(),
            source: Some("// mine".into()),
        })
        .unwrap();
        assert_eq!(insert(&mut p), "plasma_2");
        assert_eq!(&*p.scenes["plasma"], "// mine");
        assert_eq!(&*p.scenes["plasma_2"], code("plasma").unwrap());

        let clips = variant.clips(p.size, p.fps);
        assert!(missing_code(&Project::demo(), &clips).contains("pub fn draw"));
        assert_eq!(missing_code(&p, &clips), "");
    }

    #[test]
    fn every_number_of_a_scene_has_a_slider() {
        for preset in PRESETS.into_iter().filter(CatalogPreset::is_scene) {
            let variant = Variant { preset, warm: true };
            let clip = variant.clips(Size::Landscape, 30).remove(0);
            let ranges = crate::scenes::ranges(code(preset.id).unwrap());
            for (name, value) in clip.content.scene().unwrap().1 {
                if let Prop::Number(value) = value {
                    let (_, [least, most]) = ranges.iter().find(|(n, _)| n == name).unwrap();
                    assert!((least..=most).contains(&value), "{} {name}", preset.id);
                }
            }
        }
    }
}

#[cfg(test)]
mod playback_tests {
    use super::*;
    use emotion_project::{Asset, Files, Media};
    use emotion_render::{Export, FrameRender, Quality};
    use std::path::Path;
    use std::sync::Arc;

    // One short reel per aspect ratio. Decode the exported MP4 through the same path as
    // imported footage and compare the middle of every variant against its source preview.
    #[test]
    fn catalog_matches_decoded_export() {
        matches_decoded_export(|preset| !preset.is_scene());
    }

    #[test]
    #[ignore = "needs the engine"]
    fn scenes_match_their_decoded_export_with_the_engine() {
        matches_decoded_export(CatalogPreset::is_scene);
    }

    /// They stand for a scene until it can be drawn, so they must not show an older one.
    #[test]
    #[ignore = "needs the engine"]
    fn posters_are_of_the_scenes_with_the_engine() {
        let tmp = tempfile::tempdir().unwrap();
        let files = Arc::new(crate::viewer::catalog_files(tmp.path()).unwrap());
        assert!(files.assets.is_dir());
        let new = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/posters");
        std::fs::create_dir_all(&new).unwrap();
        let mut unlike = Vec::new();
        for preset in PRESETS.into_iter().filter(CatalogPreset::is_scene) {
            for warm in [false, true] {
                let v = Variant { preset, warm };
                let monitor = Arc::new(v.preview(Size::Landscape, 30));
                let name = format!("{}-{}.png", preset.id, if warm { "warm" } else { "cool" });
                let file = new.join(&name);
                emotion_render::still(monitor.clone(), &files, monitor.duration / 3, 0.15, &file)
                    .unwrap();
                let read = |png: &[u8]| tiny_skia::Pixmap::decode_png(png).unwrap();
                let (now, kept) = (
                    read(&std::fs::read(&file).unwrap()),
                    read(v.poster().unwrap()),
                );
                let pairs = now.data().iter().zip(kept.data());
                let sum: u64 = pairs.map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
                if now.data().len() != kept.data().len() || sum > 3 * now.data().len() as u64 {
                    unlike.push(name);
                }
            }
        }
        assert!(
            unlike.is_empty(),
            "copy {unlike:?} from target/posters to crates/app/assets/scenes"
        );
    }

    fn matches_decoded_export(wanted: fn(&CatalogPreset) -> bool) {
        let _encoder = crate::test_encoder();
        let tmp = tempfile::tempdir().unwrap();
        let files = Arc::new(Files {
            assets: tmp.path().into(),
            cache: tmp.path().join("cache"),
        });
        let mut draw = FrameRender::new().unwrap();
        for size in Size::ALL {
            let mut reel = Project {
                size,
                fps: 5,
                background: "#182334".into(),
                ..Project::new("Catalog")
            };
            let mut start = 0;
            let mut expected = Vec::new();
            for preset in PRESETS.into_iter().filter(wanted) {
                for warm in [false, true] {
                    let v = Variant { preset, warm };
                    let monitor = Arc::new(v.preview(size, reel.fps));
                    let at = monitor.duration / 2;
                    let frame = draw
                        .with_project(&monitor, &files, 0.2, |frames| frames.render(at, true))
                        .unwrap();
                    assert!(
                        frame
                            .bgra
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .any(|p| p[0] > 100 || p[1] > 100 || p[2] > 100),
                        "empty frame {}",
                        v.name()
                    );
                    expected.push((start + at, frame.bgra, v.name()));
                    let (edits, _) = v.insert(&reel, start);
                    for edit in edits {
                        reel.apply(edit).unwrap();
                    }
                    start = reel.duration;
                }
            }
            let name = format!("{size:?}.mp4");
            let output = files.assets.join(&name);
            let how = Export {
                scale: 0.2,
                quality: Quality::Best,
            };
            emotion_render::export(&Arc::new(reel), &files, how, &output, &Arc::default()).unwrap();
            let [width, height] = size.pixels().map(|n| n / 5);
            let a = Asset {
                id: format!("{size:?}"),
                name: name.clone(),
                file: name,
                media: Media::Video {
                    width,
                    height,
                    turn: 0,
                    frames: start,
                    sound: false,
                },
            };
            let mut decoded = Project {
                size,
                fps: 5,
                duration: start,
                ..Project::new("Decode")
            };
            decoded.clips.push(Clip {
                id: "movie".into(),
                track: "track-1".into(),
                label: "movie".into(),
                content: a.content(size.pixels()).unwrap(),
                start: 0,
                duration: start,
                motion: [[0.; 2]; 2],
                fade: [0; 2],
            });
            decoded.assets.push(a);
            draw.with_project(&Arc::new(decoded), &files, 0.2, |frames| {
                for (at, reference, label) in expected {
                    let actual = frames.render(at, true)?.bgra;
                    assert_eq!(actual.len(), reference.len());
                    let error = reference
                        .iter()
                        .zip(&actual)
                        .map(|(a, b)| u64::from(a.abs_diff(*b)))
                        .sum::<u64>() as f64
                        / actual.len() as f64;
                    assert!(
                        error < 7.0,
                        "{size:?}, {label}, frame {at}: mean channel difference {error}"
                    );
                }
                Ok(())
            })
            .unwrap();
        }
    }
}
