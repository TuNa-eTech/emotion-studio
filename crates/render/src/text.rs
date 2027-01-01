//! Text in lines: where they break, and what is drawn around the letters.
//!
//! Lines are broken once for a document, with the measure the picture is drawn with. So every
//! frame, the preview and the export have the same lines.

use std::collections::HashMap;

use emotion_project::{Align, Content, Project, Shadow, TextStyle};
use fframes::usvgr::{self, FontFamily, FontResolver, FontStretch, fontdb};
use fframes::{FontStyle, RawFontData, Svgr, svgr};
use unicode_linebreak::{BreakOpportunity, linebreaks};
use unicode_segmentation::UnicodeSegmentation;

use crate::FONT;
use crate::font::{Face, alias};

/// The lines of the texts that have more than one, or a style, by the id of their clip.
pub(crate) type Lines = HashMap<String, Vec<String>>;

pub(crate) fn lines(project: &Project, fonts: &[RawFontData], faces: &Faces) -> Lines {
    let mut ruler = None;
    let texts = project.clips.iter().filter_map(|clip| {
        let Content::Text {
            size,
            text,
            font,
            style,
            ..
        } = &clip.content
        else {
            return None;
        };
        if style.is_plain() && !text.contains(['\n', '\r']) {
            return None;
        }
        let font = Written::new(font.as_deref(), style, faces);
        let broken = match style.width {
            Some(width) => {
                let ruler = ruler.get_or_insert_with(|| Ruler::new(fonts));
                let wide = |words: &str| ruler.wide(words, &font, *size, style.spacing);
                text.lines()
                    .flat_map(|line| wrap(line, width, &wide))
                    .collect()
            }
            None => text.lines().map(joined).collect(),
        };
        Some((clip.id.clone(), broken))
    });
    texts.collect()
}

pub(crate) type Faces = HashMap<String, Face>;

/// What the picture asks for to draw in a font.
pub(crate) struct Written {
    pub family: String,
    pub weight: u16,
    face: Option<FontStyle>,
}

impl Written {
    pub fn new(font: Option<&str>, style: &TextStyle, faces: &Faces) -> Self {
        let face = font.and_then(|hash| Some((hash, faces.get(hash)?)));
        match face {
            Some((hash, face)) => Self {
                family: alias(hash),
                weight: style.weight.unwrap_or(face.weight),
                face: Some(face.style),
            },
            // The app's own has one weight. Another one could be found in a font of the project.
            None => Self {
                family: FONT.into(),
                weight: 500,
                face: None,
            },
        }
    }

    pub fn slant(&self) -> &'static str {
        match self.face {
            None | Some(FontStyle::Normal) => "normal",
            Some(FontStyle::Italic) => "italic",
            Some(FontStyle::Oblique) => "oblique",
        }
    }
}

struct Ruler {
    fonts: fontdb::Database,
    resolver: FontResolver<'static>,
}

impl Ruler {
    fn new(fonts: &[RawFontData]) -> Self {
        let mut db = fontdb::Database::new();
        for font in fonts {
            db.load_font_source(fontdb::Source::Binary(font.data.clone()));
        }
        Self {
            fonts: db,
            resolver: FontResolver::default(),
        }
    }

    fn wide(&self, words: &str, font: &Written, size: f32, spacing: f32) -> f32 {
        let style = match font.face {
            None | Some(FontStyle::Normal) => usvgr::FontStyle::Normal,
            Some(FontStyle::Italic) => usvgr::FontStyle::Italic,
            Some(FontStyle::Oblique) => usvgr::FontStyle::Oblique,
        };
        let family = vec![FontFamily::Named(font.family.clone())];
        let asked = usvgr::Font::new(family, style, FontStretch::Normal, font.weight, Vec::new());
        let words_only =
            usvgr::text_advance(words, &asked, size, &self.resolver, &self.fonts, None);
        let gaps = words.graphemes(true).count().saturating_sub(1);
        words_only.unwrap_or_default() + spacing * size * gaps as f32
    }
}

/// White space as the picture shows it: one space for any amount.
fn joined(line: &str) -> String {
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Breaks a line where the next word would not fit. A word wider than the box is cut.
fn wrap(line: &str, width: f32, wide: &dyn Fn(&str) -> f32) -> Vec<String> {
    // So that a box made to fit its words does.
    let fits = |words: &str| wide(words.trim_end()) <= width + 0.5;
    let line = joined(line);
    let (mut lines, mut now) = (Vec::new(), String::new());
    let mut from = 0;
    for (to, _) in linebreaks(&line).filter(|(_, kind)| {
        matches!(
            kind,
            BreakOpportunity::Allowed | BreakOpportunity::Mandatory
        )
    }) {
        let word = &line[from..to];
        from = to;
        if fits(&format!("{now}{word}")) {
            now.push_str(word);
            continue;
        }
        if !now.is_empty() {
            lines.push(std::mem::take(&mut now));
        }
        if fits(word) {
            now = word.into();
            continue;
        }
        for letter in word.graphemes(true) {
            if !now.is_empty() && !fits(&format!("{now}{letter}")) {
                lines.push(std::mem::take(&mut now));
            }
            now.push_str(letter);
        }
    }
    lines.push(now);
    lines
        .iter()
        .map(|line| line.trim_end().to_owned())
        .collect()
}

/// Draws a text in lines, with its outline and shadow.
pub(crate) fn draw<'a>(
    clip: &str,
    content: &'a Content,
    lines: &[String],
    faces: &Faces,
) -> Option<Svgr<'a>> {
    let Content::Text {
        x,
        y,
        size,
        fill,
        font,
        style,
        ..
    } = content
    else {
        return None;
    };
    let (x, y, size) = (*x, *y, *size);
    let font = Written::new(font.as_deref(), style, faces);
    let step = style.line * size;
    let half = style.width.unwrap_or_default() / 2.0;
    // Without a width the lines are still in the middle of `x`, whatever side they keep to.
    let (at, anchor) = match style.align {
        Align::Center => (x, "middle"),
        Align::Left => (x - half, "start"),
        Align::Right => (x + half, "end"),
    };
    let spans = || -> Svgr<'a> {
        let lines = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| !line.is_empty());
        lines
            .map(|(i, line)| {
                let line = line.clone();
                svgr!(<tspan x={at} y={y + i as f32 * step}>{line}</tspan>)
            })
            .collect()
    };
    // Below all letters, so that a line does not cover the one above it.
    let outline = style.outline.as_ref().filter(|o| o.width > 0.0).map(|o| {
        svgr!(
            <text font-family={font.family.clone()} font-size={size} font-weight={font.weight}
                  font-style={font.slant()} letter-spacing={style.spacing * size} text-anchor={anchor}
                  fill="none" stroke={o.color.as_str()} stroke-width={2.0 * o.width * size}
                  stroke-linejoin="round">
                {spans()}
            </text>
        )
    });
    let words = svgr!(
        <g>
            {outline}
            <text font-family={font.family.clone()} font-size={size} font-weight={font.weight}
                  font-style={font.slant()} letter-spacing={style.spacing * size} text-anchor={anchor}
                  fill={fill.as_str()}>
                {spans()}
            </text>
        </g>
    );
    let last = y + lines.len().saturating_sub(1) as f32 * step;
    let words = match &style.shadow {
        Some(shadow) => {
            let out = style.outline.as_ref().map_or(0.0, |o| o.width);
            shaded(clip, words, shadow, out, size, [y, last])
        }
        None => words,
    };
    // What is selected is the box, and not just the words in it.
    let frame = style.width.map(|width| {
        svgr!(
            <rect x={x - half} y={y - size * 0.5} width={width} height={last - y + size * 0.5}
                  fill="#000000" fill-opacity="0" />
        )
    });
    Some(svgr!(<g>{frame}{words}</g>))
}

/// Puts a shadow behind. Only the lines between two baselines are looked at, across any width.
fn shaded<'a>(
    clip: &str,
    words: Svgr<'a>,
    shadow: &'a Shadow,
    outline: f32,
    size: f32,
    [first, last]: [f32; 2],
) -> Svgr<'a> {
    /// Wider than any picture.
    const ACROSS: f32 = 8192.0;
    let id = format!("shadow-{}", clip.replace(' ', "-"));
    let around = (outline + shadow.blur * 1.5 + shadow.y.abs()) * size;
    let top = first - 1.5 * size - around;
    let height = last + size + around - top;
    svgr!(
        <g>
            <defs>
                <filter id={id.clone()} filterUnits="userSpaceOnUse" x={-ACROSS} y={top}
                        width={2.0 * ACROSS} height={height} color-interpolation-filters="sRGB">
                    <feDropShadow dx={shadow.x * size} dy={shadow.y * size}
                                  stdDeviation={shadow.blur * size / 2.0}
                                  flood-color={shadow.color.as_str()} flood-opacity={shadow.opacity} />
                </filter>
            </defs>
            <g filter={format!("url(#{id})")}>{words}</g>
        </g>
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As if every letter was one wide.
    fn lines(text: &str, width: f32) -> Vec<String> {
        wrap(text, width, &|words| words.graphemes(true).count() as f32)
    }

    #[test]
    fn lines_break_between_words() {
        assert_eq!(lines("one two  three", 7.0), ["one two", "three"]);
        assert_eq!(lines("one", 20.0), ["one"]);
        // An empty line stays, as it sets others apart.
        assert_eq!(lines("", 20.0), [""]);
        assert_eq!(lines("well-known", 6.0), ["well-", "known"]);
    }

    #[test]
    fn lines_break_in_languages_without_spaces() {
        assert_eq!(lines("你好，世界", 3.0), ["你好，", "世界"]);
        // Accents written apart stay with their letter.
        let accented = "e\u{301}e\u{301}e\u{301}";
        assert_eq!(lines(accented, 2.0), ["e\u{301}e\u{301}", "e\u{301}"]);
        // No dictionary here, so Thai is cut like a word that is too long.
        assert_eq!(lines("สวัสดีชาวโลก", 5.0).len(), 2);
    }
}
