//! The list of Google Fonts, which comes with the app: searching needs no network and tells
//! nobody what is looked for. `cargo xtask fonts` writes it anew.

use std::sync::OnceLock;

/// A weight, and whether it is italic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Style {
    pub italic: bool,
    pub weight: u16,
}

impl Style {
    pub const REGULAR: Self = Self {
        italic: false,
        weight: 400,
    };

    /// Reads "700" and "700i".
    pub fn read(words: &str) -> Option<Self> {
        let weight = words.trim_end_matches('i');
        let style = Self {
            italic: words.len() - weight.len() == 1,
            weight: weight.parse().ok()?,
        };
        (weight.len() + 1 >= words.len() && (1..=1000).contains(&style.weight)).then_some(style)
    }

    /// Reads what people and agents write: "700i", "Bold Italic", "semi-bold" and "700 italic".
    pub fn say(words: &str) -> Option<Self> {
        let name = plain(words);
        let (weight, italic) = match name.strip_suffix("italic") {
            Some(weight) => (weight, true),
            None => (name.as_str(), false),
        };
        let weight = match weight {
            "" if italic => 400,
            "regular" | "normal" => 400,
            "thin" => 100,
            "extralight" | "ultralight" => 200,
            "light" => 300,
            "medium" => 500,
            "semibold" | "demibold" => 600,
            "bold" => 700,
            "extrabold" | "ultrabold" => 800,
            "black" | "heavy" => 900,
            number => {
                let style = Self::read(number)?;
                return Some(Self {
                    italic: italic || style.italic,
                    ..style
                });
            }
        };
        Some(Self { italic, weight })
    }

    pub fn name(self) -> String {
        let weight = match self.weight {
            100 => "Thin",
            200 => "ExtraLight",
            300 => "Light",
            400 if self.italic => return "Italic".into(),
            400 => "Regular",
            500 => "Medium",
            600 => "SemiBold",
            700 => "Bold",
            800 => "ExtraBold",
            900 => "Black",
            other => return format!("{other}{}", if self.italic { " Italic" } else { "" }),
        };
        format!("{weight}{}", if self.italic { " Italic" } else { "" })
    }
}

impl std::fmt::Display for Style {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.weight, if self.italic { "i" } else { "" })
    }
}

#[derive(Debug, PartialEq)]
pub struct Family {
    pub name: &'static str,
    /// Sans Serif, Serif, Display, Handwriting or Monospace.
    pub kind: &'static str,
    pub styles: Vec<Style>,
    /// The scripts it has letters for, such as `latin,vietnamese`.
    pub scripts: &'static str,
}

impl Family {
    pub fn has(&self, script: &str) -> bool {
        self.scripts.split(',').any(|s| s == script)
    }
}

/// The most used families come first.
pub fn all() -> &'static [Family] {
    static ALL: OnceLock<Vec<Family>> = OnceLock::new();
    ALL.get_or_init(|| {
        let row = |line: &'static str| {
            let mut cells = line.split('\t');
            Some(Family {
                name: cells.next()?,
                kind: cells.next()?,
                styles: cells.next()?.split(',').filter_map(Style::read).collect(),
                scripts: cells.next()?,
            })
        };
        include_str!("google.tsv")
            .lines()
            .filter_map(row)
            .filter(|family| !family.styles.is_empty())
            .collect()
    })
}

/// Without what people write differently: "playfair-display" is "Playfair Display".
pub fn plain(name: &str) -> String {
    let letters = name.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

pub fn find(name: &str) -> Option<&'static Family> {
    let name = plain(name);
    all().iter().find(|family| plain(family.name) == name)
}

/// What a search is for, apart from names.
#[derive(Debug, Default, PartialEq)]
pub struct Wish {
    pub kind: Option<&'static str>,
    pub scripts: Vec<&'static str>,
    pub bold: bool,
    pub italic: bool,
    /// Words that can only be a part of a name.
    pub names: Vec<String>,
}

impl Wish {
    pub fn read(words: &str) -> Self {
        let words = words.to_lowercase();
        let words = words
            .replace("sans serif", "sans")
            .replace("sans-serif", "sans");
        let mut wish = Self::default();
        for word in words.split(|c: char| c.is_whitespace() || c == ',') {
            match word {
                "" | "font" | "fonts" | "with" | "and" | "for" => {}
                "sans" => wish.kind = Some("Sans Serif"),
                "serif" => wish.kind = Some("Serif"),
                "display" | "headline" | "decorative" => wish.kind = Some("Display"),
                "handwriting" | "handwritten" | "script" | "cursive" | "calligraphy" => {
                    wish.kind = Some("Handwriting");
                }
                "mono" | "monospace" | "monospaced" | "code" => wish.kind = Some("Monospace"),
                "bold" | "heavy" => wish.bold = true,
                "italic" => wish.italic = true,
                "vietnam" | "viet" => wish.scripts.push("vietnamese"),
                "chinese" => wish.scripts.push("chinese-simplified"),
                "hindi" => wish.scripts.push("devanagari"),
                "russian" | "ukrainian" => wish.scripts.push("cyrillic"),
                word => match script(word) {
                    Some(script) => wish.scripts.push(script),
                    None => wish.names.push(plain(word)),
                },
            }
        }
        wish.names.retain(|name| !name.is_empty());
        wish
    }

    fn allows(&self, family: &Family) -> bool {
        self.kind.is_none_or(|kind| family.kind == kind)
            && self.scripts.iter().all(|script| family.has(script))
            && (!self.bold || family.styles.iter().any(|s| s.weight >= 700))
            && (!self.italic || family.styles.iter().any(|s| s.italic))
    }

    /// How well a name fits: 0 is best, `None` is not at all.
    fn rank(&self, name: &str) -> Option<u8> {
        let name = plain(name);
        let typed = self.names.concat();
        match () {
            () if name == typed => Some(0),
            () if name.starts_with(&typed) => Some(1),
            () => self.names.iter().all(|w| name.contains(w)).then_some(2),
        }
    }
}

/// The script with this name, if there are fonts for it.
pub fn script(word: &str) -> Option<&'static str> {
    let scripts = all().iter().flat_map(|family| family.scripts.split(','));
    scripts.into_iter().find(|script| *script == word)
}

/// The families that fit `words`, the best first. Words that no name has are handed back: nobody
/// calls a font "elegant", and what else was asked for still counts.
pub fn search(words: &str) -> (Vec<&'static Family>, Vec<String>) {
    let mut wish = Wish::read(words);
    // "Noto Serif Display" is a name, though each word of it could be a wish.
    let named = plain(words);
    let exact = all().iter().filter(|f| plain(f.name) == named);
    let mut found: Vec<&Family> = exact.collect();
    let known = |word: &String| all().iter().any(|f| plain(f.name).contains(word));
    let (names, unknown) = wish.names.drain(..).partition(known);
    wish.names = names;
    let fits = all().iter().filter(|family| wish.allows(family));
    let mut fits: Vec<_> = fits
        .filter_map(|family| Some((wish.rank(family.name)?, family)))
        .collect();
    fits.sort_by_key(|(rank, _)| *rank);
    for (_, family) in fits {
        if !found.contains(&family) {
            found.push(family);
        }
    }
    (found, unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_are_found_by_name_kind_and_language() {
        assert!(all().len() > 1500);
        assert_eq!(find("playfair-display").unwrap().name, "Playfair Display");
        assert_eq!(search("Playfair Display").0[0].name, "Playfair Display");
        assert_eq!(search("noto serif display").0[0].name, "Noto Serif Display");

        let (found, unknown) = search("elegant handwriting vietnamese");
        assert!(found.len() > 10 && unknown == ["elegant"]);
        let fits = |f: &&Family| f.kind == "Handwriting" && f.has("vietnamese");
        assert!(found.iter().all(fits));
        // "Sans serif" is not a serif.
        assert!(
            search("sans serif")
                .0
                .iter()
                .all(|f| f.kind == "Sans Serif")
        );
        let heavy = search("bold italic serif").0;
        assert!(heavy.iter().all(|f| f.styles.iter().any(|s| s.italic)));
    }

    #[test]
    fn styles_are_written_like_google_does() {
        let bold = Style {
            italic: true,
            weight: 700,
        };
        assert_eq!(Style::read("700i"), Some(bold));
        assert_eq!(bold.to_string(), "700i");
        assert_eq!(bold.name(), "Bold Italic");
        for wrong in ["", "i", "700ii", "bold", "0", "1001"] {
            assert_eq!(Style::read(wrong), None, "{wrong}");
        }
        for same in ["Bold Italic", "700i", "700 italic", "bold-italic"] {
            assert_eq!(Style::say(same), Some(bold), "{same}");
        }
        assert_eq!(Style::say("regular"), Some(Style::REGULAR));
        assert_eq!(Style::say("pretty"), None);
    }
}
