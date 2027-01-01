//! Fonts as people have them: families whose files call themselves the same, collections, fonts
//! from web sites, and files that are gone.

use super::*;
use crate::{ProjectFont, boxes, check_fonts, clip_pictures};

const INTER: &[u8] = include_bytes!("../../assets/Inter-Medium.ttf");
/// Inter Bold with an A and a g, as Google Fonts hands it to browsers. See Inter-OFL.txt.
const BOLD: &[u8] = include_bytes!("inter-bold.woff2");

impl Folder {
    fn file(&self, name: &str, data: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, data).unwrap();
        path
    }

    /// Puts a font into the project.
    fn font(&self, font: &ProjectFont) -> Asset {
        let file = Files::font_name(font.hash()).unwrap();
        std::fs::write(self.files().assets.join(&file), font.bytes()).unwrap();
        asset(&font.hash()[..16], &file, Media::Font)
    }
}

fn words(id: &str, text: &str, font: Option<&Asset>) -> Clip {
    let content = Content::Text {
        style: Default::default(),
        x: 960.0,
        y: 540.0,
        size: 100.0,
        fill: "#fff".into(),
        text: text.into(),
        font: font.and_then(Asset::font).map(str::to_owned),
    };
    clip(id, content, 0, LENGTH)
}

/// A font that says something else about itself: the place in a table, and what is there.
fn changed(table: &[u8; 4], at: usize, value: &[u8]) -> Vec<u8> {
    let mut data = INTER.to_vec();
    let record = data.windows(4).position(|w| w == table).unwrap();
    let place = u32::from_be_bytes(data[record + 8..record + 12].try_into().unwrap());
    let place = place as usize + at;
    data[place..place + value.len()].copy_from_slice(value);
    data
}

fn collection(fonts: &[&[u8]]) -> Vec<u8> {
    let mut file = b"ttcf\0\x01\0\0".to_vec();
    file.extend((fonts.len() as u32).to_be_bytes());
    let mut starts = Vec::new();
    let mut at = 12 + 4 * fonts.len();
    for font in fonts {
        starts.push(at);
        file.extend((at as u32).to_be_bytes());
        at += font.len().next_multiple_of(4);
    }
    for (font, start) in fonts.iter().zip(starts) {
        let mut font = font.to_vec();
        // Tables are found from the start of the whole file.
        for table in 0..u16::from_be_bytes([font[4], font[5]]) as usize {
            let record = 12 + 16 * table + 8;
            let place = u32::from_be_bytes(font[record..record + 4].try_into().unwrap());
            let place = place + start as u32;
            font[record..record + 4].copy_from_slice(&place.to_be_bytes());
        }
        font.resize(font.len().next_multiple_of(4), 0);
        file.extend(font);
    }
    file
}

/// The first version of WOFF may leave its tables as they are.
fn woff(font: &[u8]) -> Vec<u8> {
    let tables = u16::from_be_bytes([font[4], font[5]]) as usize;
    let mut file = b"wOFF".to_vec();
    file.extend(&font[..4]);
    let size = 44 + 20 * tables + font.len() - 12 - 16 * tables;
    file.extend((size as u32).to_be_bytes());
    file.extend((tables as u16).to_be_bytes());
    file.extend([0; 2]);
    file.extend((font.len() as u32).to_be_bytes());
    file.resize(44, 0);
    let moved = (44 + 20 * tables) as u32 - (12 + 16 * tables) as u32;
    for table in 0..tables {
        let record = &font[12 + 16 * table..][..16];
        let place = u32::from_be_bytes(record[8..12].try_into().unwrap()) + moved;
        file.extend(&record[..4]);
        file.extend(place.to_be_bytes());
        file.extend(&record[12..16]);
        file.extend(&record[12..16]);
        file.extend(&record[4..8]);
    }
    file.extend(&font[12 + 16 * tables..]);
    file
}

#[test]
fn two_files_with_the_same_names_are_drawn_side_by_side() {
    let folder = Folder::new();
    let medium = ProjectFont::open(&folder.file("a.ttf", INTER)).unwrap();
    let bold = ProjectFont::all(&folder.file("b.woff2", BOLD)).unwrap();
    // As if its maker had forgotten to change the weight.
    let mut same = bold[0].bytes().to_vec();
    let record = same.windows(4).position(|w| w == b"OS/2").unwrap();
    let os2 = u32::from_be_bytes(same[record + 8..record + 12].try_into().unwrap()) as usize;
    same[os2 + 4..os2 + 6].copy_from_slice(&500_u16.to_be_bytes());
    let same = ProjectFont::open(&folder.file("c.ttf", &same)).unwrap();
    assert_eq!((medium.family(), same.family()), ("Inter", "Inter"));
    assert_eq!((medium.weight(), same.weight()), (500, 500));

    let assets = vec![folder.font(&medium), folder.font(&same)];
    let clips = vec![
        words("own", "Ag", None),
        words("medium", "Ag", Some(&assets[0])),
        words("same", "Ag", Some(&assets[1])),
    ];
    let project = Project {
        clips,
        ..project(assets)
    };
    check_fonts(&project, &folder.files()).unwrap();
    let boxes = boxes(&Arc::new(project), &folder.files(), 0).unwrap();
    let wide = |id: &str| boxes.iter().find(|b| b.clip == id).unwrap().rect[2];
    assert!((wide("own") - wide("medium")).abs() < 0.01);
    assert!(wide("same") > wide("medium") + 1.0);
}

#[test]
fn collections_and_web_fonts_become_single_fonts() {
    let folder = Folder::new();
    let light = changed(b"OS/2", 4, &300_u16.to_be_bytes());
    let both = folder.file("both.ttc", &collection(&[INTER, &light]));
    assert!(ProjectFont::open(&both).is_err());
    let fonts = ProjectFont::all(&both).unwrap();
    let weights: Vec<_> = fonts.iter().map(ProjectFont::weight).collect();
    assert_eq!(weights, [500, 300]);
    assert_eq!(fonts[0].name(), "Inter Medium");
    // The same file gives the same fonts, so that one that is lost can be put back.
    let again = ProjectFont::all(&both).unwrap();
    assert!(fonts.iter().zip(&again).all(|(a, b)| a.hash() == b.hash()));

    for (name, data) in [("a.woff", woff(INTER)), ("b.woff2", BOLD.to_vec())] {
        let fonts = ProjectFont::all(&folder.file(name, &data)).unwrap();
        assert_eq!(fonts[0].family(), "Inter", "{name}");
        assert!(fonts[0].missing("Ag").is_empty(), "{name}");
        let kept = folder.file("kept.font", fonts[0].bytes());
        assert_eq!(ProjectFont::open(&kept).unwrap().hash(), fonts[0].hash());
    }
    for broken in [&b"wOF2"[..], b"wOFF and more, but no font", b"ttcf", b""] {
        assert!(ProjectFont::all(&folder.file("broken", broken)).is_err());
    }
}

#[test]
fn a_weight_that_is_wrong_is_taken_from_the_name() {
    let folder = Folder::new();
    let weight = |declared: u16| {
        let data = changed(b"OS/2", 4, &declared.to_be_bytes());
        let font = ProjectFont::open(&folder.file("x.ttf", &data)).unwrap();
        font.weight()
    };
    // Inter Medium.
    assert_eq!(weight(250), 500);
    assert_eq!(weight(300), 300);
}

#[test]
fn text_stays_in_the_picture_without_its_font_but_is_not_exported() {
    let folder = Folder::new();
    let font = ProjectFont::open(&folder.file("a.ttf", INTER)).unwrap();
    let asset = folder.font(&font);
    std::fs::remove_file(folder.files().asset(&asset)).unwrap();
    let project = Arc::new(Project {
        clips: vec![words("title", "Ag", Some(&asset))],
        ..project(vec![asset])
    });
    let drawn = clip_pictures(
        project.size,
        "#000",
        72,
        &project.clips,
        &project.assets,
        &folder.files(),
    );
    let drawn = &drawn.unwrap()[0].rgba;
    assert!(drawn.as_chunks::<4>().0.iter().any(|pixel| pixel[0] > 200));
    let error = boxes(&project, &folder.files(), 0).unwrap_err().to_string();
    assert!(error.contains("Restore the original"), "{error}");
}

#[test]
fn letters_a_font_lacks_come_from_another_font_of_the_project() {
    let folder = Folder::new();
    // It has A and g only, and the other one has the rest.
    let short = ProjectFont::all(&folder.file("b.woff2", BOLD)).unwrap();
    let short = folder.font(&short[0]);
    let project = Project {
        clips: vec![words("title", "Ag", Some(&short))],
        ..project(vec![short])
    };
    let fonts = |project: &Project| {
        let mut sources = crate::sources::Sources::new(&folder.files());
        sources.load_pictures(project).unwrap();
        sources.provider(project).fontdata.len()
    };
    let other = ProjectFont::open(&folder.file("a.ttf", INTER)).unwrap();
    let mut with_other = project.clone();
    with_other.assets.push(folder.font(&other));
    assert_eq!((fonts(&project), fonts(&with_other)), (2, 2));
    with_other
        .clips
        .push(words("more", "Xin chào", Some(&project.assets[0])));
    assert_eq!(fonts(&with_other), 3);
}
