//! Projects with scenes written in Rust, from the folder the library makes to the picture. They
//! compile code, so they need the engine: `cargo xtask engine`, then
//! `cargo test -p emotion-render --test scenes -- --ignored`.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use emotion_library::Library;
use emotion_project::{
    Asset, Clip, Content, Edit, Files, Media, Project, Prop, Props, Track, is_scene_name,
};
use emotion_render::{Export, FrameRender, PreviewFrame, Progress, ProjectFont, Quality};

const IMPORTS: &str = "use emotion_engine::prelude::*;\n
pub fn draw<'a>(scene: &Scene<'a>, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {\n";

/// The left half in a color, half of it see-through.
const HALF: &str = r##"
    let _ = ctx;
    println!("this goes nowhere");
    let color = scene.text("color", "#ff0000");
    svgr!(<rect width={scene.width / 2.0} height={scene.height} fill={color} opacity="0.5" />)
}"##;

/// As wide as its frame is late.
const CLOCK: &str = r##"
    let _ = ctx;
    let width = scene.width * scene.frame.index as f32 / scene.duration as f32;
    svgr!(<rect width={width} height={scene.height} fill="#00ff00" />)
}"##;

const PICTURE: &str = r##"
    match scene.image(ctx, "photo") {
        Some(photo) => svgr!(<image href={photo} width="1920" height="1080" preserveAspectRatio="none" />),
        None => svgr!(<rect width="1920" height="1080" fill="#ff00ff" />),
    }
}"##;

const SHADER: &str = r##"
    let _ = ctx;
    let glow = Shader::shadertoy("void mainImage(out vec4 c, in vec2 p) { c = vec4(p.x / iResolution.x, 0.0, 1.0, 1.0); }");
    let layer = glow.draw(&scene.frame, ShaderUniforms::new());
    svgr!(<image href={layer.href()} width="1920" height="1080" />)
}"##;

/// White letters on black, in the family named by the prop `family` or else the font in `font`.
const LETTERS: &str = r##"
    let _ = ctx;
    let family = match scene.text("family", "") {
        "" => scene.font("font"),
        family => family.to_owned(),
    };
    svgr!(
        <g>
            <rect width={scene.width} height={scene.height} fill="#000000" />
            <text x="100" y="700" font-size="600" font-family={family} font-weight="700"
                  fill="#ffffff">{"AgAg"}</text>
        </g>
    )
}"##;

struct Film {
    _dir: tempfile::TempDir,
    library: Library,
    id: String,
    project: Project,
}

impl Film {
    fn new(scenes: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let mut project = Project::new("Film");
        project.background = "#0000ff".into();
        project.tracks = vec![Track {
            id: "scenes".into(),
            ..Track::default()
        }];
        for (name, body) in scenes {
            assert!(is_scene_name(name));
            set(&mut project, name, body);
        }
        let id = library.create(&project).unwrap();
        Self {
            _dir: dir,
            library,
            id,
            project,
        }
    }

    /// Adds a clip that shows a scene in a box, for 100 frames.
    fn show(&mut self, scene: &str, rect: [f32; 4], props: Props) {
        let start = self.project.duration;
        let [x, y, width, height] = rect;
        let clip = Clip {
            id: format!("clip-{start}"),
            track: "scenes".into(),
            label: scene.into(),
            start: self.project.clips.len() as u32 * 100,
            duration: 100,
            content: Content::Scene {
                scene: scene.into(),
                x,
                y,
                width,
                height,
                source_duration: None,
                from: 0,
                props,
            },
            motion: [[0.0; 2]; 2],
            fade: [0; 2],
        };
        self.project.apply(Edit::Add { clip }).unwrap();
        self.library.save(&self.id, &self.project).unwrap();
    }

    fn files(&self) -> Arc<Files> {
        Arc::new(self.library.files(&self.id))
    }

    fn frame(&self, render: &mut FrameRender, frame: u32) -> Result<PreviewFrame, String> {
        let project = Arc::new(self.project.clone());
        let drawn = render.with_project(&project, &self.files(), 0.25, |f| f.render(frame, true));
        drawn.map_err(|error| error.to_string())
    }
}

fn set(project: &mut Project, name: &str, body: &str) {
    let edit = Edit::SetScene {
        name: name.into(),
        source: Some(format!("{IMPORTS}{body}").into()),
    };
    project.apply(edit).unwrap();
}

const WHOLE: [f32; 4] = [0.0, 0.0, 1920.0, 1080.0];

/// Red, green and blue at a place given as parts of the width and the height.
fn at(picture: &PreviewFrame, x: f32, y: f32) -> [u8; 3] {
    let column = (picture.width as f32 * x) as u32;
    let row = (picture.height as f32 * y) as u32;
    let start = ((row * picture.width + column) * 4) as usize;
    let [b, g, r] = picture.bgra[start..start + 3].try_into().unwrap();
    [r, g, b]
}

fn near(found: [u8; 3], wanted: [u8; 3]) -> bool {
    found.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 3)
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the engine"]
fn compiler_cannot_read_an_unrelated_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let unrelated = dir.path().join("unrelated.txt");
    std::fs::write(&unrelated, "fixture").unwrap();
    let body = format!("    let _ = (scene,ctx,include_str!({unrelated:?})); svgr!(<g></g>)\n}}");
    let film = Film::new(&[("sandbox", &body)]);
    let error = emotion_scenes::build(&film.project.scenes, &film.files().cache).unwrap_err();
    assert!(error.to_string().contains("unrelated.txt"), "{error}");
}

#[test]
#[ignore = "needs the engine"]
fn a_scene_is_a_layer_of_the_picture() {
    let mut film = Film::new(&[("half", HALF), ("clock", CLOCK)]);
    film.show("half", WHOLE, Props::new());
    film.show("clock", WHOLE, Props::new());
    // In the lower right quarter, in another color.
    let props = [("color".to_owned(), Prop::from("#00ff00"))];
    film.show("half", [960.0, 540.0, 960.0, 540.0], props.into());
    let mut render = FrameRender::new().unwrap();

    let first = film.frame(&mut render, 0).unwrap();
    assert!(
        near(at(&first, 0.25, 0.5), [128, 0, 128]),
        "{:?}",
        at(&first, 0.25, 0.5)
    );
    assert_eq!(at(&first, 0.75, 0.5), [0, 0, 255]);

    // Frames of a scene count from the start of its clip.
    let clock = film.frame(&mut render, 150).unwrap();
    assert_eq!(at(&clock, 0.48, 0.5), [0, 255, 0]);
    assert_eq!(at(&clock, 0.52, 0.5), [0, 0, 255]);

    let quarter = film.frame(&mut render, 200).unwrap();
    assert_eq!(at(&quarter, 0.25, 0.75), [0, 0, 255]);
    assert_eq!(at(&quarter, 0.6, 0.25), [0, 0, 255]);
    assert!(near(at(&quarter, 0.6, 0.75), [0, 128, 128]));
    assert_eq!(at(&quarter, 0.9, 0.75), [0, 0, 255]);
}

#[test]
#[ignore = "needs the engine"]
fn a_scene_keeps_its_shape_in_every_box() {
    let circle = r##"
    let _ = ctx;
    let radius = scene.width.min(scene.height) / 2.0;
    svgr!(<circle cx={scene.width / 2.0} cy={scene.height / 2.0} r={radius} fill="#ff0000" />)
}"##;
    let mut film = Film::new(&[("circle", circle)]);
    film.show("circle", [200.0, 100.0, 800.0, 800.0], Props::new());
    film.show("circle", [200.0, 100.0, 1600.0, 400.0], Props::new());
    let mut render = FrameRender::new().unwrap();
    let mut red = |frame: u32, x: f32, y: f32| {
        let picture = film.frame(&mut render, frame).unwrap();
        at(&picture, x / 1920.0, y / 1080.0) == [255, 0, 0]
    };
    // It touches the middles of the sides of a square, and none of its corners.
    for (x, y) in [
        (220.0, 500.0),
        (980.0, 500.0),
        (600.0, 120.0),
        (600.0, 880.0),
    ] {
        assert!(red(0, x, y), "{x} {y}");
    }
    assert!(!red(0, 250.0, 150.0) && !red(0, 1020.0, 500.0));
    // A wide box has room beside it.
    assert!(red(100, 820.0, 300.0) && red(100, 1180.0, 300.0) && red(100, 1000.0, 120.0));
    assert!(!red(100, 780.0, 300.0) && !red(100, 1220.0, 300.0));
}

#[test]
#[ignore = "needs the engine"]
fn a_cut_scene_goes_on_and_the_timeline_shows_its_middle() {
    let mut film = Film::new(&[("clock", CLOCK)]);
    film.show("clock", WHOLE, Props::new());
    let mut render = FrameRender::new().unwrap();
    let clip = film.project.clips[0].clone();
    emotion_scenes::build(&film.project.scenes, &film.files().cache).unwrap();
    let pictures = emotion_render::timeline_pictures(
        film.project.size,
        "#0000ff",
        72,
        &[clip.clone(), clip.clone()],
        &[],
        &film.files(),
        30,
        &film.project.scenes,
    );
    let middle = &pictures.unwrap()[1];
    let pixel = |x: u32| &middle.rgba[((36 * middle.width + x) * 4) as usize..][..3];
    assert_eq!((pixel(60), pixel(68)), (&[0, 255, 0][..], &[0, 0, 255][..]));

    let before = film.frame(&mut render, 39).unwrap();
    let split = Edit::Split {
        clip: clip.id,
        at: 40,
        second: "second".into(),
    };
    film.project.apply(split).unwrap();
    assert_eq!(
        at(&film.frame(&mut render, 39).unwrap(), 0.6, 0.5),
        at(&before, 0.6, 0.5)
    );
    let later = film.frame(&mut render, 80).unwrap();
    assert_eq!(at(&later, 0.78, 0.5), [0, 255, 0]);
    assert_eq!(at(&later, 0.82, 0.5), [0, 0, 255]);
}

#[test]
#[ignore = "needs the engine"]
fn a_scene_draws_media_and_shaders() {
    let mut film = Film::new(&[("picture", PICTURE), ("shader", SHADER)]);
    let source = film.library.root().join("sea.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 100, 50, 255]))
        .save(&source)
        .unwrap();
    let file = film.library.import(&film.id, &source).unwrap().file;
    let asset = Asset {
        id: "sea".into(),
        name: "sea.png".into(),
        file,
        media: Media::Image {
            width: 4,
            height: 4,
        },
    };
    film.project.apply(Edit::AddAsset { asset }).unwrap();
    film.show(
        "picture",
        WHOLE,
        [("photo".to_owned(), "sea".into())].into(),
    );
    film.show("shader", WHOLE, Props::new());
    let mut render = FrameRender::new().unwrap();
    let photo = film.frame(&mut render, 5).unwrap();
    assert!(near(at(&photo, 0.5, 0.5), [200, 100, 50]));
    let shader = film.frame(&mut render, 105).unwrap();
    assert!(at(&shader, 0.1, 0.5)[0] < 60 && at(&shader, 0.9, 0.5)[0] > 200);
    assert_eq!(at(&shader, 0.5, 0.5)[2], 255);
}

#[test]
#[ignore = "needs the engine"]
fn a_scene_writes_in_the_fonts_of_the_project() {
    let mut film = Film::new(&[("letters", LETTERS)]);
    // Inter Bold, next to the Medium that the app brings along.
    let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/media_tests/inter-bold.woff2");
    let bold = ProjectFont::all(&web).unwrap().remove(0);
    let id = &bold.hash()[..16];
    let file = Files::font_name(bold.hash()).unwrap();
    let assets = film.files().assets.clone();
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(assets.join(&file), bold.bytes()).unwrap();
    let family = |name: &str| Props::from([("family".to_owned(), Prop::from(name))]);
    film.show("letters", WHOLE, family("Inter"));
    film.show("letters", WHOLE, family("No Such Font"));
    film.show("letters", WHOLE, [("font".to_owned(), id.into())].into());

    let mut render = FrameRender::new().unwrap();
    let mut ink = |film: &Film, frame| {
        let picture = film.frame(&mut render, frame).unwrap();
        let pixels = picture.bgra.as_chunks::<4>().0.iter();
        pixels.filter(|pixel| pixel[0] > 128).count()
    };
    let inter = ink(&film, 5);
    assert!(inter > 1000, "{inter}");
    // Words stay in the picture when nobody has their font.
    assert_eq!(ink(&film, 105), inter);
    assert_eq!(ink(&film, 205), inter);

    let asset = Asset {
        id: id.into(),
        name: bold.name(),
        file,
        media: Media::Font,
    };
    film.project.apply(Edit::AddAsset { asset }).unwrap();
    // By its weight, and by the prop.
    let heavy = ink(&film, 5);
    assert!(heavy > inter + inter / 20, "{heavy} {inter}");
    assert_eq!(ink(&film, 205), heavy);

    // Without the font the scene stays.
    film.project
        .apply(Edit::RemoveAsset { asset: id.into() })
        .unwrap();
    assert_eq!(film.project.clips.len(), 3);
    assert_eq!(ink(&film, 205), inter);
}

#[test]
#[ignore = "needs the engine"]
fn a_mistake_is_told_and_the_preview_goes_on_with_the_code_from_before() {
    let mut film = Film::new(&[("half", HALF)]);
    film.show("half", WHOLE, Props::new());
    let mut live = FrameRender::live().unwrap();
    // Nothing is compiled yet: only a box that says so.
    let before = film.frame(&mut live, 0).unwrap();
    assert!(near(at(&before, 0.9, 0.9), [0x1f, 0x29, 0x37]));

    let cache = film.files().cache.clone();
    emotion_scenes::build(&film.project.scenes, &cache).unwrap();
    let good = film.frame(&mut live, 0).unwrap();
    assert!(near(at(&good, 0.25, 0.5), [128, 0, 128]));

    // Undo returns to the red program from cache. The last compile was green.
    set(
        &mut film.project,
        "half",
        &HALF.replace("#ff0000", "#00ff00"),
    );
    emotion_scenes::build(&film.project.scenes, &cache).unwrap();
    assert!(near(
        at(&film.frame(&mut live, 0).unwrap(), 0.25, 0.5),
        [0, 128, 128]
    ));
    set(&mut film.project, "half", HALF);
    assert!(near(
        at(&film.frame(&mut live, 0).unwrap(), 0.25, 0.5),
        [128, 0, 128]
    ));
    set(&mut film.project, "half", "\n    scene.nothing()\n}");
    let error = emotion_scenes::build(&film.project.scenes, &cache).unwrap_err();
    let text = error.to_string();
    assert!(
        text.starts_with("src/scenes/half.rs:5: no method named `nothing`"),
        "{text}"
    );
    let same = film.frame(&mut live, 0).unwrap();
    assert!(near(at(&same, 0.25, 0.5), [128, 0, 128]));
    // What is kept must not show older code.
    let refused = film
        .frame(&mut FrameRender::new().unwrap(), 0)
        .err()
        .unwrap();
    assert!(refused.contains("src/scenes/half.rs:5"), "{refused}");
    film.project.scenes.clear();
    assert!(near(
        at(&film.frame(&mut live, 0).unwrap(), 0.25, 0.9),
        [0x45, 0x0a, 0x0a]
    ));
}

#[test]
#[ignore = "needs the engine"]
fn a_scene_that_fails_spares_the_rest() {
    let film = |body: &str| {
        let mut film = Film::new(&[("bad", body)]);
        film.show("bad", [0.0, 0.0, 960.0, 1080.0], Props::new());
        emotion_scenes::build(&film.project.scenes, &film.files().cache).unwrap();
        film
    };
    // Only one frame panics.
    let one = film(
        "
    let _ = ctx;
    assert!(scene.frame.index != 3, \"three is too many\");
    svgr!(<rect width=\"1920\" height=\"1080\" fill=\"#00ff00\" />)
}",
    );
    let mut live = FrameRender::live().unwrap();
    assert_eq!(
        at(&one.frame(&mut live, 2).unwrap(), 0.25, 0.9),
        [0, 255, 0]
    );
    let bad = one.frame(&mut live, 3).unwrap();
    assert!(near(at(&bad, 0.25, 0.9), [0x45, 0x0a, 0x0a]));
    assert_eq!(at(&bad, 0.75, 0.5), [0, 0, 255]);
    assert_eq!(
        at(&one.frame(&mut live, 4).unwrap(), 0.25, 0.9),
        [0, 255, 0]
    );
    let mut exact = FrameRender::new().unwrap();
    let error = one.frame(&mut exact, 3).err().unwrap();
    assert!(error.ends_with("scene bad: three is too many"), "{error}");
    assert!(one.frame(&mut exact, 4).is_ok());

    // A program that ends cannot take the app with it.
    let dead = film("\n    let _ = (scene, ctx);\n    std::process::abort()\n}");
    let bad = dead.frame(&mut live, 0).unwrap();
    assert!(near(at(&bad, 0.25, 0.9), [0x45, 0x0a, 0x0a]));
    assert!(dead.frame(&mut exact, 0).is_err());
}

#[test]
#[ignore = "needs the engine"]
fn a_scene_that_hangs_is_stopped() {
    let mut film = Film::new(&[(
        "bad",
        "\n    let _ = (scene, ctx);\n    loop { std::thread::park(); }\n}",
    )]);
    film.show("bad", WHOLE, Props::new());
    let started = std::time::Instant::now();
    let mut live = FrameRender::live().unwrap();
    emotion_scenes::build(&film.project.scenes, &film.files().cache).unwrap();
    for frame in 0..3 {
        let bad = film.frame(&mut live, frame).unwrap();
        assert!(near(at(&bad, 0.25, 0.9), [0x45, 0x0a, 0x0a]));
    }
    // Waiting once is enough.
    assert!(started.elapsed().as_secs() < 25, "{:?}", started.elapsed());
}

#[test]
#[ignore = "needs the engine"]
fn an_undo_brings_the_code_back() {
    let mut film = Film::new(&[("half", HALF)]);
    film.show("half", WHOLE, Props::new());
    let mut history = emotion_project::History::new(Arc::new(film.project.clone()));
    let source = Some(
        film.project.scenes["half"]
            .replace("#ff0000", "#00ff00")
            .into(),
    );
    let edit = Edit::SetScene {
        name: "half".into(),
        source,
    };
    history
        .edit("Edit scene", emotion_project::Author::You, [edit])
        .unwrap();
    let mut render = FrameRender::new().unwrap();
    for (undo, color) in [(false, [0, 128, 128]), (true, [128, 0, 128])] {
        if undo {
            assert!(history.undo());
        }
        film.project = (**history.project()).clone();
        let picture = film.frame(&mut render, 0).unwrap();
        assert!(near(at(&picture, 0.25, 0.5), color));
    }
}

/// The folder is a real fframes project: its own program draws the same as the app.
#[test]
#[ignore = "needs the engine"]
fn the_project_draws_itself_like_the_app_does_and_an_export_has_its_scenes() {
    let mut film = Film::new(&[("half", HALF), ("clock", CLOCK)]);
    film.show("half", [100.0, 50.0, 700.0, 540.0], Props::new());
    film.show("clock", WHOLE, Props::new());
    film.project.duration = 200;
    film.library.save(&film.id, &film.project).unwrap();
    let files = film.files();
    let folder = film.library.folder(&film.id);
    let program = emotion_scenes::build(&film.project.scenes, &files.cache).unwrap();
    let project = Arc::new(film.project.clone());
    let read = |path: &Path| image::open(path).unwrap().to_rgb8();
    for frame in [20, 130] {
        let (ours, own) = (folder.join("ours.png"), folder.join("own.png"));
        emotion_render::still(project.clone(), &files, frame, 1.0, &ours).unwrap();
        let mut still = Command::new(&program.path);
        still
            .args(["still", &frame.to_string(), "own.png"])
            .current_dir(&folder);
        assert!(still.status().unwrap().success());
        let (ours, own) = (read(&ours), read(&own));
        assert_eq!(ours.dimensions(), (1920, 1080));
        let unlike = ours
            .pixels()
            .zip(own.pixels())
            .filter(|(a, b)| !near(a.0, b.0));
        // Only the edges of the box can be softer in one of them.
        let unlike = unlike.count();
        assert!(unlike < 4000, "{unlike} pixels differ in frame {frame}");
    }

    let how = Export {
        scale: 0.25,
        quality: Quality::Good,
    };
    let output = folder.join("film.mp4");
    let progress = Arc::new(Progress::default());
    emotion_render::export(&project, &files, how, &output, &progress).unwrap();
    assert_eq!(progress.frames(), 200);

    // Read it back as footage.
    let id = "film".to_owned();
    let asset = Asset {
        id: id.clone(),
        name: "film.mp4".into(),
        file: "film.mp4".into(),
        media: Media::Video {
            width: 480,
            height: 270,
            turn: 0,
            frames: 200,
            sound: false,
        },
    };
    let mut check = Project::new("Check");
    check.clips = vec![Clip {
        id,
        track: check.tracks[0].id.clone(),
        label: String::new(),
        start: 0,
        duration: 200,
        content: asset.content([1920, 1080]).unwrap(),
        motion: [[0.0; 2]; 2],
        fade: [0; 2],
    }];
    check.duration = 200;
    check.assets = vec![asset];
    let exported = Arc::new(Files {
        assets: folder.clone(),
        cache: folder.join("nothing"),
    });
    let picture = FrameRender::new()
        .unwrap()
        .with_project(&Arc::new(check), &exported, 0.25, |f| f.render(150, true))
        .unwrap();
    let [red, green, blue] = at(&picture, 0.4, 0.5);
    assert!(green > 200 && red < 60 && blue < 60, "{red} {green} {blue}");
    let [red, green, blue] = at(&picture, 0.6, 0.5);
    assert!(blue > 200 && red < 60 && green < 60, "{red} {green} {blue}");
}
