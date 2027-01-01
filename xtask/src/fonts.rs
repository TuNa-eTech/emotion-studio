//! The list of Google Fonts that the app searches without a network. It is public data: no key.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde_json::Value;
use xshell::{Shell, cmd};

const LIST: &str = "https://fonts.google.com/metadata/fonts";
const FILE: &str = "crates/app/src/fonts/google.tsv";

/// Writes the list anew: a family in each line, the most used first, with its kind, its weights
/// (`i` is italic) and the languages and scripts it has letters for.
pub fn update(sh: &Shell, root: &Path) -> Result<()> {
    let mut list = cmd!(sh, "curl -fsSL --proto =https {LIST}")
        .output()?
        .stdout;
    // Some descriptions have line breaks that JSON does not allow.
    for byte in &mut list {
        if *byte < b' ' {
            *byte = b' ';
        }
    }
    let list: Value = serde_json::from_slice(&list).context("read the list of Google Fonts")?;
    let text = table(&list)?;
    std::fs::write(root.join(FILE), &text)?;
    println!("{} families -> {FILE}", text.lines().count());
    Ok(())
}

fn table(list: &Value) -> Result<String> {
    let families = list["familyMetadataList"].as_array();
    let mut families: Vec<_> = families.context("no families")?.iter().collect();
    families.retain(|f| f["isOpenSource"] == true);
    families.sort_by_key(|f| f["popularity"].as_u64().unwrap_or(u64::MAX));
    let mut text = String::new();
    for family in families {
        let name = family["family"].as_str().context("a family has no name")?;
        let kind = family["category"].as_str().unwrap_or_default();
        let styles = family["fonts"].as_object().context("no weights")?;
        let mut styles: Vec<&str> = styles.keys().map(String::as_str).collect();
        styles.sort_by_key(|s| (s.ends_with('i'), *s));
        let subsets = family["subsets"].as_array().into_iter().flatten();
        let subsets: BTreeSet<&str> = subsets
            .filter_map(Value::as_str)
            .filter(|s| *s != "menu")
            .collect();
        let subsets: Vec<&str> = subsets.into_iter().collect();
        let (styles, subsets) = (styles.join(","), subsets.join(","));
        let row = [name, kind, &styles, &subsets];
        ensure!(!row.iter().any(|c| c.contains('\t')), "{name} has a tab");
        writeln!(text, "{}", row.join("\t"))?;
    }
    Ok(text)
}

#[test]
fn the_most_used_family_comes_first() {
    let family = |name: &str, popularity: u32, open: bool| {
        serde_json::json!({
            "family": name, "category": "Serif", "popularity": popularity, "isOpenSource": open,
            "fonts": {"700i": {}, "400": {}, "700": {}}, "subsets": ["menu", "vietnamese", "latin"]
        })
    };
    let list = [
        family("B", 2, true),
        family("C", 3, false),
        family("A", 1, true),
    ];
    let text = table(&serde_json::json!({"familyMetadataList": list})).unwrap();
    assert_eq!(
        text,
        "A\tSerif\t400,700,700i\tlatin,vietnamese\nB\tSerif\t400,700,700i\tlatin,vietnamese\n"
    );
}
