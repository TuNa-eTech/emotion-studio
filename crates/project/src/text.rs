//! How a text clip is set, beyond its font, size and color.

use serde::{Deserialize, Serialize};

/// Everything has a usual value, which the file leaves out. Lengths are in sizes of the font
/// unless they say otherwise, so that larger text keeps its look.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextStyle {
    /// From 1 to 1000. Only variable fonts have more than one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<u16>,
    /// Added between letters.
    #[serde(skip_serializing_if = "is_default")]
    pub spacing: f32,
    /// From one line to the next.
    #[serde(skip_serializing_if = "is_usual_line")]
    pub line: f32,
    /// Composition pixels. Words that do not fit go to the next line. `None` only starts a line
    /// where the text does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(skip_serializing_if = "is_default")]
    pub align: Align,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<Outline>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
}

/// Where the lines of a text are in its box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outline {
    pub color: String,
    /// How far it goes out from the letters.
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shadow {
    pub color: String,
    /// To the right and down.
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub blur: f32,
    #[serde(default = "full")]
    pub opacity: f32,
}

const LINE: f32 = 1.2;

fn full() -> f32 {
    1.0
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            weight: None,
            spacing: 0.0,
            line: LINE,
            width: None,
            align: Align::default(),
            outline: None,
            shadow: None,
        }
    }
}

impl TextStyle {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    /// What is wrong with its numbers, for whoever wrote them by hand.
    pub fn problem(&self) -> Option<&'static str> {
        let within = |value: f32, least: f32, most: f32| (least..=most).contains(&value);
        let shadow = |s: &Shadow| {
            let near = within(s.x, -2.0, 2.0) && within(s.y, -2.0, 2.0);
            near && within(s.blur, 0.0, 2.0) && within(s.opacity, 0.0, 1.0)
        };
        Some(match self {
            _ if self.weight.is_some_and(|w| !(1..=1000).contains(&w)) => {
                "style.weight goes from 1 to 1000"
            }
            _ if !within(self.spacing, -0.5, 2.0) => "style.spacing goes from -0.5 to 2",
            _ if !within(self.line, 0.5, 4.0) => "style.line goes from 0.5 to 4",
            _ if self.width.is_some_and(|w| !within(w, 1.0, 20_000.0)) => {
                "style.width is in pixels and must be at least 1"
            }
            _ if self
                .outline
                .as_ref()
                .is_some_and(|o| !within(o.width, 0.0, 0.5)) =>
            {
                "style.outline.width goes from 0 to 0.5"
            }
            _ if !self.shadow.as_ref().is_none_or(shadow) => {
                "style.shadow takes x and y from -2 to 2, blur from 0 to 2 and opacity from 0 to 1"
            }
            _ => return None,
        })
    }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

fn is_usual_line(line: &f32) -> bool {
    *line == LINE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Content, Project, VERSION};
    use serde_json::json;

    #[test]
    fn a_style_is_saved_without_what_is_usual() {
        let read = |json| serde_json::from_value::<TextStyle>(json);
        let style = json!({"width": 900.0, "align": "Left", "shadow": {"color": "#000"}});
        let read_style = read(style).unwrap();
        assert_eq!((read_style.line, read_style.spacing), (1.2, 0.0));
        assert_eq!(
            serde_json::to_value(&read_style).unwrap(),
            json!({"width": 900.0, "align": "Left",
                   "shadow": {"color": "#000", "x": 0.0, "y": 0.0, "blur": 0.0, "opacity": 1.0}})
        );
        assert!(read(json!({})).unwrap().is_plain());
        // A misspelled field would otherwise do nothing, and nobody would know why.
        let error = read(json!({"letterSpacing": 2})).unwrap_err().to_string();
        assert!(
            error.contains("letterSpacing") && error.contains("spacing"),
            "{error}"
        );
    }

    #[test]
    fn lines_of_older_projects_stay_on_one_line() {
        let mut project = Project::demo();
        project.clips[0].content.set_text("not text");
        let title = |p: &Project| p.clip("title").unwrap().content.text().map(str::to_owned);
        let mut write = |version, words: &str| {
            project.version = version;
            let mut clips = project.clips.iter_mut();
            let clip = clips.find(|c| c.id == "title").unwrap();
            clip.content.set_text(words);
            project.upgrade();
            assert_eq!(project.version, VERSION);
            title(&project).unwrap()
        };
        assert_eq!(write(8, "one\ntwo"), "one two");
        assert_eq!(write(VERSION, "one\ntwo"), "one\ntwo");
    }

    #[test]
    fn a_box_grows_with_its_text() {
        let mut title = Project::demo().clip("title").unwrap().content.clone();
        title.set_box(100.0, 700.0);
        title.stretch([100.0, 0.0], [2.0, 2.0]);
        let Content::Text { x, style, .. } = &title else {
            unreachable!()
        };
        assert_eq!((*x, style.width), (700.0, Some(1200.0)));
    }

    #[test]
    fn a_review_reads_the_style() {
        let before = Project::demo();
        let review = |change: fn(&mut TextStyle)| {
            let mut after = before.clone();
            let mut clips = after.clips.iter_mut();
            let clip = clips.find(|c| c.id == "title").unwrap();
            change(clip.content.style_mut().unwrap());
            let wrong = after.review(&before);
            wrong.iter().map(ToString::to_string).collect::<Vec<_>>()
        };
        assert!(review(|s| s.width = Some(600.0)).is_empty());
        assert_eq!(
            review(|s| s.spacing = 12.0),
            ["clip \"title\": style.spacing goes from -0.5 to 2"]
        );
        let red = review(|s| {
            s.outline = Some(Outline {
                color: "red".into(),
                width: 0.1,
            });
        });
        assert!(red[0].contains("not a colour"), "{red:?}");
    }

    #[test]
    fn numbers_in_pixels_or_percent_are_told_apart() {
        let style = |change: fn(&mut TextStyle)| {
            let mut style = TextStyle::default();
            change(&mut style);
            style.problem()
        };
        assert_eq!(style(|_| ()), None);
        assert!(style(|s| s.spacing = 20.0).unwrap().contains("spacing"));
        assert!(style(|s| s.line = f32::NAN).unwrap().contains("line"));
        assert!(style(|s| s.weight = Some(0)).unwrap().contains("weight"));
        assert!(style(|s| s.width = Some(0.0)).unwrap().contains("width"));
    }
}
