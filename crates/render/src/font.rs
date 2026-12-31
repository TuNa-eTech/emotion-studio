//! Bind a verified file to the exact family, weight and style used by fframes.
use fframes::{FontStyle, RawFontData, usvgr::fontdb};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path, sync::Arc};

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

pub struct ProjectFont {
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

    /// Reads a font from anywhere.
    pub fn open(path: &Path) -> Result<Self, String> {
        const MAX: u64 = 16 * 1024 * 1024;
        if !path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX)
        {
            return Err("Missing or invalid project font. Restore the original font file.".into());
        }
        let mut data = Vec::new();
        fs::File::open(path)
            .and_then(|f| f.take(MAX + 1).read_to_end(&mut data))
            .map_err(|e| e.to_string())?;
        if data.len() as u64 > MAX {
            return Err("Font changed. Restore the original file.".into());
        }
        if ttf_parser::fonts_in_collection(&data).is_some()
            || ttf_parser::Face::parse(&data, 0).is_err()
        {
            return Err("Expected a single OpenType or TrueType font.".into());
        }
        let raw = RawFontData {
            file_name: format!("{:x}", Sha256::digest(&data)),
            data: Arc::new(data),
        };
        let face = Face::read(&raw).ok_or("Cannot read the selected font family.")?;
        Ok(Self { raw, face })
    }
    pub fn hash(&self) -> &str {
        &self.raw.file_name
    }
    pub fn family(&self) -> &str {
        &self.face.family
    }
    pub fn bytes(&self) -> &[u8] {
        self.raw.data.as_ref().as_ref()
    }

    /// Unicode cmap coverage, not a claim of language or shaping support.
    pub fn missing(&self, text: &str) -> Vec<char> {
        let Ok(face) = ttf_parser::Face::parse(self.bytes(), 0) else {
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
}
