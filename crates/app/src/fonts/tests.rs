use std::cell::Cell;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use emotion_project::{Clip, Content, Project, Track};
use serde_json::{Value, json};

use super::*;
use crate::ai::bridge::Bridge;
use crate::chat::{Item, Note};
use crate::studio::Studio;
use crate::templates::agent::tests::{alone, begin, end};

const INTER: &[u8] = include_bytes!("../../../render/assets/Inter-Medium.ttf");
const SHEET: &str = "@font-face {
  font-style: normal;
  font-weight: 400;
  src: url(https://fonts.gstatic.com/a.ttf) format('truetype');
}";

fn order(library: &Library, wanted: &[&str]) -> Order {
    let id = library.create(&Project::new("Fonts")).unwrap();
    Order {
        wanted: wanted.iter().map(|w| Wanted::read(w).unwrap()).collect(),
        library: library.clone(),
        project: id,
        assets: Vec::new(),
        branded: BTreeSet::new(),
    }
}

#[test]
fn families_are_written_in_many_ways() {
    let read = |words: &str| Wanted::read(words).unwrap();
    let bold = Style::read("700i").unwrap();
    let wanted = read("google:Playfair Display:400, bold italic");
    assert_eq!(wanted.source, Some(Source::Google));
    assert_eq!(wanted.family, "Playfair Display");
    assert_eq!(wanted.styles, Styles::These(vec![Style::REGULAR, bold]));
    assert_eq!(read("Mac:Futura:all").styles, Styles::All);
    assert_eq!(read("Inter").styles, Styles::Standard);
    for wrong in ["", "google:", ":700", "Inter:pretty"] {
        assert!(Wanted::read(wrong).is_err(), "{wrong}");
    }
    let has = |s: &[&str]| {
        s.iter()
            .map(|s| Style::read(s).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        standard(&has(&["300", "400", "400i", "700"])),
        has(&["400", "700"])
    );
    assert_eq!(standard(&has(&["300", "900"])), has(&["300"]));
}

#[test]
fn a_font_is_downloaded_once_and_never_by_halves() {
    let root = tempfile::tempdir().unwrap();
    let library = Library::open(root.path()).unwrap();
    let asked = Cell::new(0);
    let server = |font: &'static [u8]| {
        let asked = &asked;
        move |url: &str, _: u64| {
            asked.set(asked.get() + 1);
            Ok(match url.contains("css2") {
                true => SHEET.into(),
                false => font.to_vec(),
            })
        }
    };
    let left = |order: &Order| {
        let assets = library.files(&order.project).assets;
        let kept = root.path().join(KEPT);
        let count = |folder: &Path| std::fs::read_dir(folder).map_or(0, Iterator::count);
        (count(&assets), count(&kept))
    };
    let go = || false;

    // What is wrong is told before anything is asked for.
    for (wrong, why) in [
        ("Pacifico:700", "only 400"),
        ("google:No Such Font", "no “No Such Font” in Google Fonts"),
    ] {
        let order = order(&library, &["Lobster", wrong]);
        let told = order.fill(&server(INTER), &go).err().unwrap();
        assert!(told.contains(why), "{told}");
        assert_eq!((asked.get(), left(&order)), (0, (0, 0)));
    }

    // A page of the network's owner, and a turn that is over.
    let broken = order(&library, &["Pacifico"]);
    assert!(broken.fill(&server(b"<html>"), &go).is_err());
    assert!(broken.fill(&server(INTER), &|| true).is_err());
    assert_eq!(left(&broken), (0, 0));

    let first = order(&library, &["Pacifico", "pacifico:400"]);
    let added = first.fill(&server(INTER), &go).unwrap();
    assert_eq!((added.len(), left(&first)), (1, (1, 1)));
    let asset = &added[0].asset;
    assert_eq!(asset.media, Media::Font);
    assert!(library.files(&first.project).asset(asset).is_file());

    // The next project has it without the network.
    asked.set(0);
    let second = order(&library, &["Pacifico"]);
    assert_eq!(second.fill(&server(b""), &go).unwrap()[0].asset, *asset);
    assert_eq!((asked.get(), left(&second)), (0, (1, 1)));
}

/// What the agent's process asks, and the answer of the app.
fn ask(s: &mut Studio, socket: &Path, folder: &Path, args: [&str; 2]) -> Result<String, String> {
    let mut stream = UnixStream::connect(socket).unwrap();
    let args = [&["fonts"], args.as_slice()].concat();
    let query = json!({"folder": folder, "args": args, "body": ""});
    serde_json::to_writer(&mut stream, &query).unwrap();
    stream.shutdown(std::net::Shutdown::Write).unwrap();
    let start = Instant::now();
    while !s.poll_bridge() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(2));
    }
    stream.set_nonblocking(true).unwrap();
    let mut answer = Vec::new();
    while std::io::Read::read_to_end(&mut stream, &mut answer).is_err() {
        assert!(start.elapsed() < Duration::from_secs(20));
        s.poll_fonts();
        std::thread::sleep(Duration::from_millis(2));
    }
    serde_json::from_slice(&answer).unwrap()
}

fn track(id: &str) -> Track {
    Track {
        id: id.into(),
        name: id.into(),
        ..Track::default()
    }
}

fn words(id: &str, text: &str) -> Clip {
    Clip {
        id: id.into(),
        track: "title".into(),
        label: id.into(),
        start: 0,
        duration: 90,
        content: Content::Text {
            style: Default::default(),
            x: 960.0,
            y: 540.0,
            size: 80.0,
            fill: "#ffffff".into(),
            text: text.into(),
            font: None,
        },
        motion: [[0.0; 2]; 2],
        fade: [0, 0],
    }
}

/// Makes a brand kit with this font, which the project is made with. Returns its digest.
fn brand(library: &Library, project: &str, font: &Path) -> String {
    let kits = brand::Store::new(library.root());
    let mut kit = brand::Kit {
        id: "house".into(),
        name: "House".into(),
        ..brand::Kit::default()
    };
    kits.save(&mut kit).unwrap();
    let hash = kits.import_font("house", font).unwrap();
    kit.items.push(brand::Item {
        id: "headline".into(),
        name: "Headline".into(),
        group: "Text".into(),
        font: hash.clone(),
        ..brand::Item::default()
    });
    kits.publish(&mut kit).unwrap();
    kits.set_pin(project, Some(&kit.pin())).unwrap();
    hash
}

#[test]
fn fonts_of_the_brand_kit_are_found_and_added() {
    let root = tempfile::tempdir().unwrap();
    let library = Library::open(root.path().join("library")).unwrap();
    let mut order = order(&library, &["brand:Inter"]);
    let none = |_: &str, _: u64| -> Result<Vec<u8>, String> { panic!("no network") };
    assert!(
        order
            .fill(&none, &|| false)
            .err()
            .unwrap()
            .contains("Brand Kit")
    );
    let file = root.path().join("inter.ttf");
    std::fs::write(&file, INTER).unwrap();
    let hash = brand(&library, &order.project, &file);
    let folder = library.folder(&order.project);
    let found = answer(&["fonts", "search", "inter"], &folder, &Project::new("")).unwrap();
    assert!(found.contains("- brand:Inter · 500"), "{found}");
    // Its own file comes before that of Google, which has the same family.
    for name in ["brand:Inter", "Inter", "Inter:500"] {
        order.wanted = vec![Wanted::read(name).unwrap()];
        let added = order.fill(&none, &|| false).unwrap();
        assert_eq!(added[0].asset.font(), Some(hash.as_str()), "{name}");
    }
    order.branded.insert(hash.clone());
    assert!(order.fill(&none, &|| false).err().unwrap().contains(&hash));
}

#[test]
fn an_agent_leaves_a_brand_font_only_by_name_and_for_one_turn() {
    alone(|home| {
        let mut s = Studio::new();
        let id = s.projects.create("Brand").unwrap();
        let library = s.projects.library().clone();
        let folder = library.folder(&id).canonicalize().unwrap();
        let file = home.join("inter.ttf");
        std::fs::write(&file, INTER).unwrap();
        let hash = brand(&library, &id, &file);
        std::fs::copy(&file, library.files(&id).font(&hash).unwrap()).unwrap();
        let mut doc = library.load(&id).unwrap();
        doc.tracks = ["title", "other", "fixed"].map(track).to_vec();
        doc.tracks[2].locked = true;
        for id in ["title", "other", "fixed"] {
            let mut clip = words(id, &format!("{id} words"));
            clip.track = id.into();
            clip.content.set_font(Some(&hash));
            doc.clips.push(clip);
        }
        doc.duration = 90;
        library.save(&id, &doc).unwrap();
        s.visit(&id);
        begin(&mut s);
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("ai.sock");
        s.ai.bridge = Some(Bridge::open(dir, folder.clone()));

        let mut doc = library.load(&id).unwrap();
        let brand = doc.clone();
        doc.clips[0].content.set_font(None);
        let refused = |doc: &Project, known: &Project| {
            let wrong = doc.review(known);
            wrong
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert!(refused(&doc, &brand).contains("fonts release on \"title\""));
        let locked = ask(&mut s, &socket, &folder, ["release", "fixed"]);
        assert!(locked.unwrap_err().contains("locked"));
        assert!(ask(&mut s, &socket, &folder, ["release", "nobody"]).is_err());
        ask(&mut s, &socket, &folder, ["release", "title"]).unwrap();
        // What `studio check` compares with has it too.
        assert_eq!(emotion_library::review(&folder, None).unwrap(), brand);
        emotion_library::save_project(&folder, &doc).unwrap();
        assert_eq!(emotion_library::review(&folder, None).unwrap(), doc);
        end(&mut s);

        let font = |s: &Studio, clip: usize| {
            s.history.project().clips[clip]
                .content
                .font()
                .map(str::to_owned)
        };
        assert_eq!((font(&s, 0), font(&s, 1)), (None, Some(hash.clone())));
        let items = &s.chat.chats.now().items;
        let note = Item::Note(Note::Released("“title words”".into()));
        assert!(items.contains(&note), "{items:?}");
        // The turn is one step, and the next one is asked again.
        assert!(s.history.undo());
        assert_eq!(**s.history.project(), brand);
        begin(&mut s);
        let known = s.known(&s.history.project().clone());
        assert!(!refused(&doc, &known).is_empty());
    });
}

#[test]
fn an_agent_adds_a_font_in_its_turn() {
    alone(|home| {
        let server = home.join("fonts");
        std::fs::create_dir(&server).unwrap();
        let css = "https___fonts_googleapis_com_css2_family_Pacifico_wght_400";
        std::fs::write(server.join(css), SHEET).unwrap();
        std::fs::write(server.join("https___fonts_gstatic_com_a_ttf"), INTER).unwrap();

        let mut s = Studio::new();
        let id = s.projects.create("Fonts").unwrap();
        let library = s.projects.library().clone();
        let folder = library.folder(&id).canonicalize().unwrap();
        let mut doc = library.load(&id).unwrap();
        doc.tracks = vec![track("title")];
        doc.clips = vec![words("name", "Mây 雲")];
        doc.duration = 90;
        library.save(&id, &doc).unwrap();
        s.visit(&id);
        begin(&mut s);
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("ai.sock");
        s.ai.bridge = Some(Bridge::open(dir, folder.clone()));
        let ask = |s: &mut Studio, words: &str| ask(s, &socket, &folder, ["add", words]);
        assert!(
            ask(&mut s, "Pacifico:900")
                .unwrap_err()
                .contains("only 400")
        );
        let reply: Value = serde_json::from_str(&ask(&mut s, "Pacifico").unwrap()).unwrap();
        let report = reply["report"].as_str().unwrap();
        let asset = s.history.project().assets[0].clone();
        let hash = asset.font().unwrap();
        // The agent reads how to use it, and that it cannot write all there is.
        assert!(
            report.contains(hash) && report.contains("no “雲”"),
            "{report}"
        );

        let mut doc = library.load(&id).unwrap();
        assert_eq!(doc.assets, std::slice::from_ref(&asset));
        doc.clips[0].content.set_font(Some(hash));
        emotion_library::save_project(&folder, &doc).unwrap();
        let notes = notes(&doc, &library.files(&id));
        assert!(
            notes.len() == 1 && notes[0].contains("Noto Sans SC"),
            "{notes:?}"
        );
        end(&mut s);

        let font = |s: &Studio| {
            s.history.project().clips[0]
                .content
                .font()
                .map(str::to_owned)
        };
        assert_eq!(font(&s).as_deref(), Some(hash));
        let said = s.chat.chats.now().items.iter().find_map(|item| match item {
            Item::Note(Note::Fonts(fonts)) => Some(fonts.clone()),
            _ => None,
        });
        assert_eq!(said.as_deref(), Some("Inter (Medium)"));
        assert!(s.history.undo());
        assert_eq!(font(&s), None);
        // No turn, no download.
        let doc = s.history.project().clone();
        assert!(s.fonts.end_turn(&doc, &doc).is_empty());
    });
}

#[test]
fn scenes_and_texts_tell_what_their_fonts_lack() {
    let root = tempfile::tempdir().unwrap();
    let files = emotion_project::Files {
        assets: root.path().into(),
        cache: root.path().into(),
    };
    let mut doc = Project::demo();
    doc.assets.clear();
    assert!(notes(&doc, &files).is_empty());
    let code = "svgr!(<text font-family=\"Lobster, serif\">{a}</text><text font-family={f}/>\
                <text font-family=\"Inter\"/>)";
    doc.scenes.insert("bars".into(), code.into());
    let notes = notes(&doc, &files);
    assert!(
        notes.len() == 1 && notes[0].contains("\"Lobster\""),
        "{notes:?}"
    );
}
