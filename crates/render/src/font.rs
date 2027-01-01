//! The fonts of a project. Text asks fframes for a family, a weight and a style, so each font is
//! also given a name that no other one has.
use fframes::{FontStyle, RawFontData, usvgr::fontdb};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::sfnt;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Face {
    pub family: String,
    pub weight: u16,
    pub style: FontStyle,
}
impl Face {
    pub fn read(raw: &RawFontData) -> Option<Self> {
        let mut db = fontdb::Database::new();
        db.load_font_source(fontdb::Source::Binary(raw.data.clone()));
        let f = db.faces().next()?;
        Some(Self {
            family: f.families.first()?.0.clone(),
            weight: f.weight.0,
            style: match f.style {
                fontdb::Style::Normal => FontStyle::Normal,
                fontdb::Style::Italic => FontStyle::Italic,
                fontdb::Style::Oblique => FontStyle::Oblique,
            },
        })
    }
}

/// The family that only the font with this SHA-256 has. Two files that call themselves the same
/// can be in one video with it.
pub(crate) fn alias(hash: &str) -> String {
    format!("font-{}", hash.get(..16).unwrap_or(hash))
}

/// A copy shares its bytes.
#[derive(Clone)]
pub struct ProjectFont {
    /// The font as its file has it.
    data: Arc<Vec<u8>>,
    /// What fframes gets, named after the content.
    pub(crate) raw: RawFontData,
    pub(crate) face: Face,
}
impl ProjectFont {
    /// Reads the font of a project and checks that it is still the same file.
    pub fn read(path: &Path, hash: &str) -> Result<Self, String> {
        let font = Self::open(path)?;
        match font.hash() == hash {
            true => Ok(font),
            false => Err("Font changed. Restore the original file.".into()),
        }
    }

    /// Reads a file with one TrueType or OpenType font, as projects keep them.
    pub fn open(path: &Path) -> Result<Self, String> {
        let data = read(path, sfnt::MAX)
            .map_err(|_| "Missing or invalid project font. Restore the original font file.")?;
        if ttf_parser::fonts_in_collection(&data).is_some() {
            return Err("Expected a single OpenType or TrueType font.".into());
        }
        Self::new(data)
    }

    /// Reads every font in a file from anywhere: TrueType, OpenType, a collection of them, WOFF
    /// or WOFF2. Each becomes a font that [`Self::open`] can read.
    pub fn all(path: &Path) -> Result<Vec<Self>, String> {
        let fonts = sfnt::singles(read(path, sfnt::COLLECTION)?);
        let fonts = fonts.ok_or("this font file is damaged or too large")?;
        fonts.into_iter().map(Self::new).collect()
    }

    /// Reads one font of a file, by its place among the others.
    pub fn nth(path: &Path, index: u32) -> Result<Self, String> {
        let font = sfnt::nth(&read(path, sfnt::COLLECTION)?, index);
        Self::new(font.ok_or("this font file is damaged")?)
    }

    fn new(data: Vec<u8>) -> Result<Self, String> {
        let invalid = "Expected a single OpenType or TrueType font.";
        if data.len() > sfnt::MAX {
            return Err("Fonts can be up to 64 MB.".into());
        }
        let face = ttf_parser::Face::parse(&data, 0).map_err(|_| invalid)?;
        let tables = face.tables();
        let outlines = [tables.glyf.is_some(), tables.cff.is_some()];
        let pictures = [tables.sbix.is_some(), tables.cbdt.is_some()];
        let drawn = [outlines, pictures].concat().contains(&true);
        if !(drawn || tables.cff2.is_some() || tables.svg.is_some()) {
            return Err(invalid.into());
        }
        let hash = format!("{:x}", Sha256::digest(&data));
        let named = sfnt::also_known_as(&data, &[&alias(&hash)]).ok_or(invalid)?;
        let raw = RawFontData {
            file_name: hash,
            data: Arc::new(named),
        };
        let face = Face::read(&raw).ok_or("Cannot read the selected font family.")?;
        Ok(Self {
            data: Arc::new(data),
            raw,
            face,
        })
    }

    pub fn hash(&self) -> &str {
        &self.raw.file_name
    }
    pub fn family(&self) -> &str {
        &self.face.family
    }
    /// From 1 to 1000, where 400 is regular and 700 is bold.
    pub fn weight(&self) -> u16 {
        self.face.weight
    }
    pub fn is_italic(&self) -> bool {
        self.face.style != FontStyle::Normal
    }
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    /// The font for the window, with the family to ask for. Under its real name it could take the
    /// place of a font the window is written in.
    pub fn for_window(&self) -> Option<(String, Vec<u8>)> {
        let name = alias(self.hash());
        let data = sfnt::only_known_as(self.bytes(), &name)?;
        Some((name, data))
    }

    /// The weights a variable font can be drawn in.
    pub fn weights(&self) -> Option<[u16; 2]> {
        let face = ttf_parser::Face::parse(self.bytes(), 0).ok()?;
        let axes = face.variation_axes().into_iter();
        let mut axes = axes.filter(|axis| axis.tag == ttf_parser::Tag::from_bytes(b"wght"));
        let axis = axes.next()?;
        Some([axis.min_value, axis.max_value].map(|weight| weight as u16))
    }

    /// What people call it, such as "Playfair Display Bold Italic".
    pub fn name(&self) -> String {
        let family = &self.face.family;
        let italic = if self.is_italic() { " Italic" } else { "" };
        // One file has every weight, and its name is that of one of them.
        if self.weights().is_some() {
            return format!("{family}{italic}");
        }
        let face = ttf_parser::Face::parse(self.bytes(), 0);
        let names = face.iter().flat_map(|face| face.names());
        let mut full = names
            .filter(|name| name.name_id == ttf_parser::name_id::FULL_NAME)
            .filter_map(|name| name.to_string());
        let full = full.find(|name| name.len() > family.len() && name.starts_with(family));
        full.unwrap_or_else(|| {
            let weight = match self.face.weight {
                100 => " Thin",
                200 => " ExtraLight",
                300 => " Light",
                500 => " Medium",
                600 => " SemiBold",
                700 => " Bold",
                800 => " ExtraBold",
                900 => " Black",
                _ if self.is_italic() => "",
                _ => " Regular",
            };
            format!("{family}{weight}{italic}")
        })
    }

    /// Unicode cmap coverage, not a claim of language or shaping support.
    pub fn missing(&self, text: &str) -> Vec<char> {
        missing(self.bytes(), text)
    }
}

/// A font somebody installed, or that came with the system.
#[derive(Clone, Debug, PartialEq)]
pub struct InstalledFont {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    pub path: PathBuf,
    /// Its place in the file, for [`ProjectFont::nth`].
    pub index: u32,
}

/// The fonts of this computer, by family and weight. It reads each file, which takes a moment.
pub fn installed_fonts() -> Vec<InstalledFont> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let fonts = db.faces().filter_map(|face| {
        let path = match &face.source {
            fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) => path.clone(),
            fontdb::Source::Binary(_) => return None,
        };
        let (family, _) = face.families.first()?;
        // The system keeps these to itself.
        (!family.starts_with('.') && face.stretch == fontdb::Stretch::Normal).then(|| {
            InstalledFont {
                family: family.clone(),
                weight: face.weight.0,
                italic: face.style != fontdb::Style::Normal,
                path,
                index: face.index,
            }
        })
    });
    let mut fonts: Vec<_> = fonts.collect();
    fonts.sort_by(|a, b| {
        let key = |f: &InstalledFont| (f.family.to_lowercase(), f.weight, f.italic);
        key(a).cmp(&key(b)).then_with(|| a.path.cmp(&b.path))
    });
    // The same font can be there twice, from the system and from another program.
    fonts.dedup_by(|b, a| (&a.family, a.weight, a.italic) == (&b.family, b.weight, b.italic));
    fonts
}

/// The first letters of `text` that a font does not have.
pub(crate) fn missing(font: &[u8], text: &str) -> Vec<char> {
    let Ok(face) = ttf_parser::Face::parse(font, 0) else {
        return text.chars().collect();
    };
    let mut missing = Vec::new();
    for ch in text.chars() {
        if ch.is_whitespace()
            || ch.is_control()
            || matches!(ch,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{fe00}'..='\u{fe0f}')
        {
            continue;
        }
        if face.glyph_index(ch).is_none() && !missing.contains(&ch) {
            missing.push(ch);
            if missing.len() == 6 {
                break;
            }
        }
    }
    missing
}

fn read(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let facts = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !facts.is_file() || facts.len() > max as u64 {
        return Err("this font file is too large".into());
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(max as u64 + 1).read_to_end(&mut data))
        .map_err(|e| e.to_string())?;
    match data.len() <= max {
        true => Ok(data),
        false => Err("Font changed. Restore the original file.".into()),
    }
}
