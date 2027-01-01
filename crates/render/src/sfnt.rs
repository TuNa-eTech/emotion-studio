//! The container of TrueType and OpenType fonts: a list of tables. fframes finds a font by what
//! these say about it, and many files say it badly. So fonts are corrected in memory before they
//! are drawn, while the file of the project stays as it came.

use std::borrow::Cow;

use fframes::usvgr::fontdb;
use ttf_parser::name::Table as Names;
use ttf_parser::{Tag, name_id};

/// The most a single font may take. Those for emoji and for Chinese are large.
pub(crate) const MAX: usize = 64 * 1024 * 1024;
/// The most a file with several fonts may take.
pub(crate) const COLLECTION: usize = 4 * MAX;

const NAME: &[u8; 4] = b"name";
const OS2: &[u8; 4] = b"OS/2";
const HEAD: &[u8; 4] = b"head";

/// Families in Windows' English come first in fontdb. The others only need to be different.
const ENGLISH: u16 = 0x0409;

/// The fonts in a file of any kind a font comes in, each as a file of its own.
pub(crate) fn singles(data: Vec<u8>) -> Option<Vec<Vec<u8>>> {
    let data = match data.get(..4)? {
        b"wOFF" | b"wOF2" if declared(&data)? > COLLECTION => return None,
        b"wOFF" => wuff::decompress_woff1(&data).ok()?,
        b"wOF2" => wuff::decompress_woff2(&data).ok()?,
        _ => data,
    };
    match ttf_parser::fonts_in_collection(&data) {
        None => Some(vec![data]),
        Some(count) => (0..count)
            .map(|index| Some(Font::read(&data, index)?.write()))
            .collect(),
    }
}

/// One font of a collection, or the only one there is.
pub(crate) fn nth(data: &[u8], index: u32) -> Option<Vec<u8>> {
    match ttf_parser::fonts_in_collection(data) {
        Some(_) => Some(Font::read(data, index)?.write()),
        None => Some(data.to_vec()),
    }
}

/// How large a compressed font says it is when unpacked. Both versions have it in this place.
fn declared(data: &[u8]) -> Option<usize> {
    Some(u32::from_be_bytes(data.get(16..20)?.try_into().ok()?) as usize)
}

/// The same font, also found under other names. It keeps its own names, which come first.
pub(crate) fn also_known_as(data: &[u8], aliases: &[&str]) -> Option<Vec<u8>> {
    let mut font = Font::read(data, 0)?;
    let names = font.table(NAME).and_then(Names::parse);
    let weight = names.as_ref().and_then(|names| font.true_weight(names));
    let names = named(names, &families(data), aliases);
    font.put(NAME, names);
    if let Some(weight) = weight {
        let mut table = font.table(OS2)?.to_vec();
        table.get_mut(4..6)?.copy_from_slice(&weight.to_be_bytes());
        font.put(OS2, table);
    }
    Some(font.write())
}

/// The same font under one name only, for a place that has fonts of its own.
pub(crate) fn only_known_as(data: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut font = Font::read(data, 0)?;
    font.put(NAME, named(None, &[name.to_owned()], &[]));
    Some(font.write())
}

/// The family as fontdb reads it. Fonts made for one web page often have no names.
fn families(data: &[u8]) -> Vec<String> {
    let mut db = fontdb::Database::new();
    db.load_font_data(data.to_vec());
    let face = db.faces().next();
    let families = face.into_iter().flat_map(|f| f.families.iter());
    let mut families: Vec<String> = families.map(|(name, _)| name.clone()).collect();
    families.retain(|name| !name.trim().is_empty());
    families
}

fn named(old: Option<Names<'_>>, families: &[String], aliases: &[&str]) -> Vec<u8> {
    struct Record<'a> {
        /// Platform, encoding, language and what the name is for, in the order of the file.
        key: [u16; 4],
        text: Cow<'a, [u8]>,
    }
    let windows = |language, id, text: &str| Record {
        key: [3, 1, language, id],
        text: Cow::Owned(text.encode_utf16().flat_map(u16::to_be_bytes).collect()),
    };
    let old: Vec<_> = old.iter().flat_map(|t| t.names).collect();
    // "Montserrat Thin" is what some programs call the Thin of Montserrat.
    let longer = [name_id::FAMILY, name_id::FULL_NAME].into_iter();
    let longer = longer.flat_map(|id| old.iter().filter(move |n| n.name_id == id));
    let longer = longer.filter_map(ttf_parser::name::Name::to_string);

    let mut all: Vec<String> = families.to_vec();
    all.extend(longer.chain(aliases.iter().map(|&a| a.to_owned())));
    let mut seen = std::collections::HashSet::new();
    all.retain(|name| !name.trim().is_empty() && seen.insert(name.clone()));

    let kept = [
        name_id::FAMILY,
        name_id::SUBFAMILY,
        name_id::FULL_NAME,
        name_id::POST_SCRIPT_NAME,
        name_id::TYPOGRAPHIC_SUBFAMILY,
    ];
    let kept = old.iter().filter(|n| kept.contains(&n.name_id));
    let mut records: Vec<_> = kept
        .map(|n| Record {
            key: [
                n.platform_id as u16,
                n.encoding_id,
                n.language_id,
                n.name_id,
            ],
            text: Cow::Borrowed(n.name),
        })
        .collect();
    let family = name_id::TYPOGRAPHIC_FAMILY;
    records.extend(
        all.iter()
            .zip(0_u16..)
            .map(|(name, n)| windows(ENGLISH + n * 0x400, family, name)),
    );
    // fontdb refuses a font without one.
    let script = name_id::POST_SCRIPT_NAME;
    if !old
        .iter()
        .any(|n| n.name_id == script && n.to_string().is_some())
    {
        let name = all.last().map_or("font", String::as_str);
        records.push(windows(ENGLISH, script, name));
    }
    records.sort_by_key(|r| r.key);

    let start = 6 + 12 * records.len();
    let (mut head, mut texts) = (Vec::with_capacity(start), Vec::new());
    for n in [0, records.len() as u16, start as u16] {
        head.extend(n.to_be_bytes());
    }
    for record in &records {
        let place = [record.text.len() as u16, texts.len() as u16];
        for n in record.key.into_iter().chain(place) {
            head.extend(n.to_be_bytes());
        }
        texts.extend_from_slice(&record.text);
    }
    head.extend(texts);
    head
}

struct Font<'a> {
    kind: [u8; 4],
    tables: Vec<([u8; 4], Cow<'a, [u8]>)>,
}

impl<'a> Font<'a> {
    fn read(data: &'a [u8], index: u32) -> Option<Self> {
        let face = ttf_parser::RawFace::parse(data, index).ok()?;
        let start = match ttf_parser::fonts_in_collection(data) {
            None => 0,
            Some(_) => {
                let at = 12 + 4 * index as usize;
                u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize
            }
        };
        let kind = data.get(start..start + 4)?.try_into().ok()?;
        let tables = face.table_records.into_iter();
        let tables = tables.map(|record| {
            let Tag(tag) = record.tag;
            Some((tag.to_be_bytes(), Cow::Borrowed(face.table(record.tag)?)))
        });
        Some(Self {
            kind,
            tables: tables.collect::<Option<_>>()?,
        })
    }

    fn table(&self, tag: &[u8; 4]) -> Option<&'a [u8]> {
        self.tables.iter().find_map(|(t, data)| match data {
            Cow::Borrowed(data) if t == tag => Some(*data),
            _ => None,
        })
    }

    fn put(&mut self, tag: &[u8; 4], data: Vec<u8>) {
        self.tables.retain(|(t, _)| t != tag);
        self.tables.push((*tag, data.into()));
    }

    /// Google's Thin and ExtraLight both say 250, which old versions of Windows wanted. Then the
    /// name of the style tells them apart. Any round weight is taken at its word.
    fn true_weight(&self, names: &Names<'_>) -> Option<u16> {
        let weight = self.table(OS2)?.get(4..6)?;
        let weight = u16::from_be_bytes(weight.try_into().ok()?);
        if (100..=900).contains(&weight) && weight.is_multiple_of(100) {
            return None;
        }
        let id = name_id::TYPOGRAPHIC_SUBFAMILY;
        let mut styles = names.names.into_iter().filter(|n| n.name_id == id);
        let style = styles.find_map(|n| n.to_string())?.to_lowercase();
        let style: String = style.chars().filter(char::is_ascii_alphabetic).collect();
        Some(match style.trim_end_matches("italic") {
            "thin" | "hairline" => 100,
            "extralight" | "ultralight" => 200,
            "light" => 300,
            "regular" | "normal" | "" => 400,
            "medium" => 500,
            "semibold" | "demibold" => 600,
            "bold" => 700,
            "extrabold" | "ultrabold" => 800,
            "black" | "heavy" => 900,
            _ => return None,
        })
    }

    fn write(mut self) -> Vec<u8> {
        self.tables.sort_by_key(|(tag, _)| *tag);
        let count = self.tables.len() as u16;
        let steps = count.max(1).ilog2() as u16;
        let range = (1 << steps) * 16;
        let mut file = self.kind.to_vec();
        for n in [count, range, steps, count * 16 - range] {
            file.extend(n.to_be_bytes());
        }
        let mut at = 12 + 16 * self.tables.len();
        let mut body = Vec::new();
        let mut head = None;
        for (tag, data) in &self.tables {
            let mut data = Cow::Borrowed(data.as_ref());
            if tag == HEAD && data.len() >= 12 {
                // The sum over the whole file, which is taken without it.
                data.to_mut()[8..12].fill(0);
                head = Some(at + 8);
            }
            file.extend(tag);
            for n in [sum(&data), at as u32, data.len() as u32] {
                file.extend(n.to_be_bytes());
            }
            body.extend_from_slice(&data);
            body.resize(body.len().next_multiple_of(4), 0);
            at += data.len().next_multiple_of(4);
        }
        file.extend(body);
        if let Some(at) = head {
            let rest = 0xB1B0_AFBA_u32.wrapping_sub(sum(&file));
            file[at..at + 4].copy_from_slice(&rest.to_be_bytes());
        }
        file
    }
}

fn sum(data: &[u8]) -> u32 {
    let words = data.chunks(4).map(|chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        u32::from_be_bytes(word)
    });
    words.fold(0, u32::wrapping_add)
}
