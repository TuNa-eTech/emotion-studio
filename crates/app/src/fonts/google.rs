//! Downloads from Google Fonts. It asks for families by their name and hands over nothing else.

use std::io::Read;
use std::time::{Duration, Instant};

use super::catalog::{Family, Style};

const LIST: &str = "https://fonts.googleapis.com/css2";
const FILES: &str = "https://fonts.gstatic.com/";
/// The most a font may take, as in a project.
const MAX: u64 = 64 * 1024 * 1024;
const NETWORK: &str = "Couldn’t reach Google Fonts. Check your connection and try again.";
const INVALID: &str = "Google Fonts sent something unexpected. Try again later.";

/// Reads an address, up to a number of bytes.
pub type Get<'a> = &'a dyn Fn(&str, u64) -> Result<Vec<u8>, String>;

/// Only ever these two servers, over HTTPS and without a detour, and not after `until`.
pub fn get(url: &str, max: u64, until: Instant) -> Result<Vec<u8>, String> {
    debug_assert!(url.starts_with(LIST) || url.starts_with(FILES));
    #[cfg(debug_assertions)]
    if let Some(answer) = recorded(url) {
        return answer;
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_per_read(Some(Duration::from_secs(20)))
        .timeout_global(Some(until.saturating_duration_since(Instant::now())))
        .build()
        .into();
    let response = agent.get(url).call().map_err(|error| match error {
        ureq::Error::StatusCode(_) => INVALID,
        _ => NETWORK,
    })?;
    if response.status() != 200 {
        return Err(INVALID.into());
    }
    let mut data = Vec::new();
    let body = response.into_body().into_reader();
    let read = body.take(max + 1).read_to_end(&mut data);
    read.map_err(|_| NETWORK)?;
    match data.len() as u64 <= max {
        true => Ok(data),
        false => Err("This font is larger than 64 MB.".into()),
    }
}

/// Tests and snapshots never use the network. `EMOTION_TEST_FONTS` is a folder with answers.
#[cfg(debug_assertions)]
fn recorded(url: &str) -> Option<Result<Vec<u8>, String>> {
    let folder = std::env::var_os("EMOTION_TEST_FONTS");
    if folder.is_none() && !cfg!(test) && !rune::is_headless() {
        return None;
    }
    let name: String = url
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let file = folder.map(|folder| std::path::PathBuf::from(folder).join(name));
    Some(
        file.and_then(|f| std::fs::read(f).ok())
            .ok_or(NETWORK.into()),
    )
}

/// The address of the list of files for some styles of a family, and with `text` of files that
/// only have the letters in it.
fn address(family: &Family, styles: &[Style], text: Option<&str>) -> String {
    let mut styles = styles.to_vec();
    styles.sort_unstable();
    styles.dedup();
    let styles: Vec<String> = match styles.iter().any(|s| s.italic) {
        true => styles
            .iter()
            .map(|s| format!("{},{}", u8::from(s.italic), s.weight))
            .collect(),
        false => styles.iter().map(|s| s.weight.to_string()).collect(),
    };
    let axes = match styles.iter().any(|s| s.contains(',')) {
        true => "ital,wght",
        false => "wght",
    };
    let text = text.map_or_else(String::new, |t| format!("&text={}", escaped(t)));
    let name = escaped(family.name);
    format!("{LIST}?family={name}:{axes}@{}{text}", styles.join(";"))
}

fn escaped(words: &str) -> String {
    let escape = |byte: u8| match byte {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => char::from(byte).into(),
        _ => format!("%{byte:02X}"),
    };
    words.bytes().map(escape).collect()
}

/// The files in a style sheet, each with its style.
fn files(sheet: &str) -> Vec<(Style, &str)> {
    let value = |block: &str, name: &str| {
        let (_, rest) = block.split_once(name)?;
        Some(rest.split_once(';')?.0.trim().to_owned())
    };
    let file = |block: &'_ str| {
        let weight = value(block, "font-weight:")?.parse().ok()?;
        let italic = value(block, "font-style:")? != "normal";
        Some(Style { italic, weight })
    };
    let blocks = sheet.split("@font-face").skip(1);
    let found = blocks.filter_map(|block| {
        let url = block.split_once("url(")?.1.split_once(')')?.0;
        // Another server is none of ours.
        Some((file(block)?, url)).filter(|(_, url)| url.starts_with(FILES))
    });
    found.collect()
}

/// Downloads some styles of a family and hands over each as soon as it is there.
pub fn download(
    get: Get<'_>,
    family: &Family,
    styles: &[Style],
    keep: &mut dyn FnMut(Style, Vec<u8>) -> Result<(), String>,
) -> Result<(), String> {
    let sheet = get(&address(family, styles, None), 512 * 1024)?;
    let sheet = String::from_utf8(sheet).map_err(|_| INVALID)?;
    let files = files(&sheet);
    for style in styles {
        let (_, url) = files.iter().find(|(s, _)| s == style).ok_or(INVALID)?;
        keep(*style, get(url, MAX)?)?;
    }
    Ok(())
}

/// A few kilobytes with the letters of the family's own name, to show what it looks like.
pub fn sample(get: Get<'_>, family: &Family) -> Result<Vec<u8>, String> {
    let style = super::usual(&family.styles);
    let sheet = get(&address(family, &[style], Some(family.name)), 64 * 1024)?;
    let sheet = String::from_utf8(sheet).map_err(|_| INVALID)?;
    let files = files(&sheet);
    get(files.first().ok_or(INVALID)?.1, 1024 * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::catalog;

    const SHEET: &str = "\
@font-face {
  font-family: 'Playfair Display';
  font-style: normal;
  font-weight: 400;
  src: url(https://fonts.gstatic.com/s/a.ttf) format('truetype');
}
@font-face {
  font-family: 'Playfair Display';
  font-style: italic;
  font-weight: 700;
  src: url(https://fonts.gstatic.com/s/b.ttf) format('truetype');
}
@font-face {
  font-style: normal;
  font-weight: 900;
  src: url(https://example.com/c.ttf) format('truetype');
}";

    fn style(words: &str) -> Style {
        Style::read(words).unwrap()
    }

    #[test]
    fn only_the_wanted_files_of_google_are_read() {
        let family = catalog::find("Playfair Display").unwrap();
        let asked = std::cell::RefCell::new(Vec::new());
        let get = |url: &str, _: u64| {
            asked.borrow_mut().push(url.to_owned());
            Ok(match url.starts_with(LIST) {
                true => SHEET.into(),
                false => url.as_bytes().to_vec(),
            })
        };
        let wanted = [style("700i"), style("400")];
        let mut fonts = Vec::new();
        let mut keep = |style, data| {
            fonts.push((style, data));
            Ok(())
        };
        download(&get, family, &wanted, &mut keep).unwrap();
        // A file on another server.
        assert!(download(&get, family, &[style("900")], &mut keep).is_err());
        assert_eq!(fonts[0].0, style("700i"));
        assert!(fonts[0].1.ends_with(b"/s/b.ttf") && fonts[1].1.ends_with(b"/s/a.ttf"));
        assert_eq!(
            asked.borrow()[0],
            "https://fonts.googleapis.com/css2?family=Playfair%20Display:ital,wght@0,400;1,700"
        );
        assert!(!asked.borrow().iter().any(|url| url.contains("example")));

        asked.borrow_mut().clear();
        sample(&get, family).unwrap();
        assert!(asked.borrow()[0].ends_with("wght@400&text=Playfair%20Display"));
    }

    #[test]
    fn tests_have_no_network() {
        assert_eq!(get(FILES, 1, Instant::now()), Err(NETWORK.into()));
    }
}
