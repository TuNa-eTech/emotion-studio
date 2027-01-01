//! Text in lines, with outlines and shadows.

use emotion_project::{Align, Outline, Shadow, TextStyle};

use super::*;
use crate::{boxes, clip_pictures};

const WORDS: &str = "Tiếng Việt có dấu\nvà những dòng chữ dài hơn khung";

fn title(text: &str, style: TextStyle) -> Clip {
    let content = Content::Text {
        x: 960.0,
        y: 400.0,
        size: 100.0,
        fill: "#ffffff".into(),
        text: text.into(),
        font: None,
        style,
    };
    clip("title", content, 0, LENGTH)
}

fn rect(clip: &Clip) -> [f32; 4] {
    let project = Project {
        clips: vec![clip.clone()],
        ..project(Vec::new())
    };
    boxes(&Arc::new(project), &Folder::new().files(), 0).unwrap()[0].rect
}

/// Red, green and blue of each pixel, and how many are in a row.
fn drawn(clip: &Clip) -> (Vec<[u8; 3]>, usize) {
    let (size, clips) = (emotion_project::Size::Landscape, [clip.clone()]);
    let pictures = clip_pictures(size, "#0000ff", 540, &clips, &[], &Folder::new().files());
    let picture = &pictures.unwrap()[0];
    let (pixels, _) = picture.rgba.as_chunks::<4>();
    let pixels = pixels.iter().map(|[r, g, b, _]| [*r, *g, *b]).collect();
    (pixels, picture.width as usize)
}

#[test]
fn words_go_on_in_the_next_line_of_their_box() {
    let plain = |text: &str| rect(&title(text, TextStyle::default()));
    let boxed = |align, width| {
        let style = TextStyle {
            width: Some(width),
            align,
            ..TextStyle::default()
        };
        rect(&title(WORDS, style))
    };
    let [one, two] = [plain("Một dòng"), plain("Một dòng\nHai dòng")];
    assert!(
        (one[1] - two[1]).abs() < 0.1,
        "the first line stays where it is"
    );
    assert!((two[3] - one[3] - 120.0).abs() < 0.1, "{one:?} {two:?}");
    // The box is what was asked for, wherever its lines are in it.
    for align in [Align::Left, Align::Center, Align::Right] {
        let [x, _, width, height] = boxed(align, 700.0);
        assert!(
            (x - 610.0).abs() < 0.1 && (width - 700.0).abs() < 0.1,
            "{x} {width}"
        );
        assert!(
            (height - one[3] - 4.0 * 120.0).abs() < 0.1,
            "five lines: {height}"
        );
    }
    // It breaks where the picture says that words are too wide, and not before.
    let natural = plain("Một dòng chữ")[2];
    let lines = |width| {
        let style = TextStyle {
            width: Some(width),
            ..TextStyle::default()
        };
        ((rect(&title("Một dòng chữ", style))[3] - one[3]) / 120.0).round()
    };
    assert_eq!((lines(natural + 1.0), lines(natural - 2.0)), (0.0, 1.0));
}

#[test]
fn outlines_and_shadows_are_around_the_letters() {
    let style = TextStyle {
        spacing: 0.1,
        outline: Some(Outline {
            color: "#ff0000".into(),
            width: 0.05,
        }),
        shadow: Some(Shadow {
            color: "#00ff00".into(),
            x: 0.0,
            y: 1.5,
            blur: 0.0,
            opacity: 1.0,
        }),
        ..TextStyle::default()
    };
    let plain = title("H I", TextStyle::default());
    let mut styled = plain.clone();
    *styled.content.style_mut().unwrap() = style;
    // Two gaps of a tenth of the size.
    let wider = rect(&styled)[2] - rect(&plain)[2];
    assert!((wider - 20.0).abs() < 0.1, "{wider}");

    let count = |clip: &Clip, color: [u8; 3]| {
        let (pixels, _) = drawn(clip);
        pixels.iter().filter(|p| **p == color).count()
    };
    let (white, red, green) = ([255; 3], [255, 0, 0], [0, 255, 0]);
    assert_eq!((count(&plain, red), count(&plain, green)), (0, 0));
    assert_eq!(
        count(&styled, white),
        count(&plain, white),
        "letters stay whole"
    );
    assert!(count(&styled, red) > 100);
    // The shadow is that of the letters and their outline.
    assert!(count(&styled, green) > count(&styled, white) + count(&styled, red));
}

#[test]
fn the_export_has_the_text_of_the_preview() {
    let folder = Folder::new();
    let files = folder.files();
    let style = TextStyle {
        spacing: 0.02,
        line: 1.4,
        width: Some(900.0),
        align: Align::Right,
        outline: Some(Outline {
            color: "#d92d20".into(),
            width: 0.06,
        }),
        shadow: Some(Shadow {
            color: "#ffffff".into(),
            x: 0.05,
            y: 0.1,
            blur: 0.1,
            opacity: 0.6,
        }),
        ..TextStyle::default()
    };
    let words = Project {
        clips: vec![title(WORDS, style)],
        background: "#102040".into(),
        duration: LENGTH,
        ..project(Vec::new())
    };
    let media = folder.video().media;
    write(&words, &files, &files.assets.join("words.mp4"));
    let mut film = project(vec![asset("words", "words.mp4", media)]);
    let content = film.assets[0].content([1920, 1080]).unwrap();
    film.clips = vec![clip("v", content, 0, LENGTH)];
    film.duration = LENGTH;

    let mut draw = FrameRender::new().unwrap();
    let mut look = |project: Project| {
        let frame = |frames: &mut dyn crate::Frames| frames.render(20, false);
        draw.with_project(&Arc::new(project), &files, 0.5, frame)
            .unwrap()
            .bgra
    };
    let (preview, exported) = (look(words), look(film));
    assert_eq!(preview.len(), exported.len());
    let far = preview.iter().zip(&exported).map(|(a, b)| a.abs_diff(*b));
    let (most, all) = far.fold((0, 0), |(most, all), d| (d.max(most), all + u64::from(d)));
    let mean = all as f64 / preview.len() as f64;
    // Compression blurs edges a little. A line elsewhere would differ by far more.
    assert!(mean < 1.5, "{mean} on average, {most} at most");
}
