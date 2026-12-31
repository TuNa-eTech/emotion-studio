//! A saved video template for the scenarios of the Video templates page, and what they check.

use std::fs;
use std::path::Path;

use anyhow::{Result, ensure};
use serde_json::{Value, json};

/// Name, hint and whether it takes words.
const SLOTS: [(&str, &str, bool); 8] = [
    ("Cảnh mở đầu", "Người thật, nhìn vào máy", false),
    ("Tên sản phẩm", "Hai đến bốn chữ", true),
    ("Cận cảnh chất liệu", "Đủ sáng, máy đứng yên", false),
    ("Lợi ích chính", "Một câu, không quá tám chữ", true),
    ("Sản phẩm khi dùng", "", false),
    ("Giá", "Có đơn vị tiền", true),
    ("Cảnh kết", "Sản phẩm ở giữa khung hình", false),
    ("Lời kêu gọi", "Một việc người xem làm tiếp", true),
];

/// A portrait template with eight slots, a kept panel and two versions.
pub(super) fn seed(projects: &Path) -> Result<()> {
    let dir = projects.join(".video-templates/ad");
    fs::create_dir_all(dir.join("samples"))?;
    fs::create_dir_all(dir.join("assets"))?;
    let clip = |id: &str, track: &str, start: usize, content: Value| {
        json!({"id":id,"track":track,"label":id,"start":start,"duration":45,"content":content,
               "motion":[[0.0,0.0],[0.0,0.0]],"fade":[0,0]})
    };
    let mut slots = vec![];
    for (i, (name, hint, words)) in SLOTS.iter().enumerate() {
        let id = format!("slot-{i}");
        let mut place = if *words {
            let text = json!({"Text":{"x":540.0,"y":300.0,"size":72.0,"fill":"#ffffff","text":""}});
            json!({"clip":clip(&id, "words", i * 45, text),"follow":"start","room":900.0})
        } else {
            let image =
                json!({"Image":{"asset":"","x":0.0,"y":0.0,"width":1080.0,"height":1920.0}});
            json!({"clip":clip(&id, "footage", i * 45, image),"follow":"start",
                   "framing":{"cover":{"focus":[0.5,0.5],"zoom":1.0}}})
        };
        place["clip"]["label"] = json!(name);
        slots.push(
            json!({"id":id,"name":name,"hint":hint,"sample":i * 45,"places":[place],
                          "kind":if *words { "words" } else { "picture" }}),
        );
        for revision in 1..=2 {
            sample(&dir.join(format!("samples/v{revision}-slot-{i}.png")), i)?;
        }
    }
    let track = |id: &str| json!({"id":id,"name":id});
    let panel = json!({"Rect":{"x":0.0,"y":1700.0,"width":1080.0,"height":220.0,"radius":0.0,
                               "fill":"#fde123"}});
    let name = "Quảng cáo sản phẩm dọc";
    let about = "Giới thiệu một sản phẩm mới trong 12 giây, có tên, giá và lời kêu gọi.";
    let mut version = json!({"revision":1,"made_with":["Mây Coffee"],"template":{
        "format":1,"name":name,"about":about,"length":"fixed","size":"9:16","fps":30,
        "duration":360,"background":"#101318","assets":[],"slots":slots,
        "tracks":[track("footage"),track("panel"),track("words")],
        "kept":[{"clip":clip("panel", "panel", 0, panel),"follow":"start"}]}});
    fs::write(dir.join("v1.json"), serde_json::to_vec(&version)?)?;
    version["revision"] = json!(2);
    fs::write(dir.join("v2.json"), serde_json::to_vec(&version)?)?;
    let names: Vec<_> = SLOTS.iter().map(|s| s.0).collect();
    let head = json!({"format":1,"summary":{"id":"ad","name":name,"about":about,"revision":2,
        "size":"9:16","seconds":12.0,"follows":false,"slots":names}});
    fs::write(dir.join("head.json"), serde_json::to_vec(&head)?)?;
    Ok(())
}

fn sample(path: &Path, shade: usize) -> Result<()> {
    let (w, h) = (108_u32, 192_u32);
    let mut encoder = png::Encoder::new(fs::File::create(path)?, w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let line = |y: u32| [(60 + shade * 20) as u8, (y / 2 + 60) as u8, 150];
    let pixels: Vec<u8> = (0..h).flat_map(|y| line(y).repeat(w as usize)).collect();
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(())
}

/// What each scenario leaves on screen and on disk.
pub(super) fn check(
    name: &str,
    nodes: &[Value],
    home: &Path,
    rect: impl Fn(&str) -> Result<[f64; 4]>,
) -> Result<()> {
    let find = |key: &str| nodes.iter().find(|n| n["key"] == key);
    let shows = |words: &str| {
        let text = nodes.iter().filter_map(|n| n["text"].as_str());
        text.into_iter().any(|t| t.contains(words))
    };
    // The text of a field is an element inside it.
    let holds = |field: &str, words: &str| {
        let inside = format!("/{field}/");
        let mut nodes = nodes.iter().filter(|n| n["text"] == words);
        nodes.any(|n| n["path"].as_str().is_some_and(|p| p.contains(&inside)))
    };
    let enabled = |key: &str| find(key).is_some_and(|n| n["disabled"] != true);
    let saved = || -> Result<usize> {
        let dir = home.join("projects/.video-templates");
        Ok(match dir.is_dir() {
            true => fs::read_dir(dir)?
                .flatten()
                .filter(|e| e.path().join("head.json").is_file())
                .count(),
            false => 0,
        })
    };
    // One more place in the folded sidebar must not push out the last.
    rect("settings")?;
    match name {
        "template-home-small" => {
            for key in ["blank", "home-template", "home-dna"] {
                rect(key)?;
            }
        }
        "template-empty-small" => {
            rect("template-new")?;
            ensure!(shows("No video templates yet"));
        }
        "template-list-small" => {
            for key in ["template-new", "template-use-ad", "template-more-ad"] {
                rect(key)?;
            }
            ensure!(shows("9:16 · 12 s · 8 to fill"));
        }
        "template-details-small" => {
            for key in ["template-use", "template-delete", "use-version-1"] {
                rect(key)?;
            }
            ensure!(shows("Mây Coffee"), "The old Brand kit is not named");
        }
        "template-form-small" => {
            rect("template-create")?;
            rect("template-ask")?;
            rect("fill-0-slot-7")?;
            ensure!(holds("fill-0-slot-7", "Mua ngay hôm nay"));
            ensure!(!shows("Needs "), "Empty fields are not errors yet");
            ensure!(!enabled("template-create"), "Footage is still missing");
        }
        "template-files-small" => {
            // A dropped file goes to the first slot that takes one and has none.
            ensure!(shows("mark.png"));
            rect("choose-0-slot-0")?;
            rect("clear-0-slot-0")?;
            ensure!(!enabled("template-create"));
            ensure!(shows("7 left to fill"));
        }
        "template-review-small" => {
            rect("review-save")?;
            rect("review-discard")?;
            ensure!(enabled("review-save"));
            ensure!(shows("the result is the same video"));
            ensure!(saved()? == 1, "Nothing is saved before the person says so");
        }
        "template-save-small" => {
            ensure!(saved()? == 2);
            ensure!(find("review-save").is_none());
            rect("template-use-ad")?;
        }
        "template-agent-small" => {
            rect("review-template")?;
            rect("send")?;
            ensure!(shows("Weekly intro"));
            ensure!(saved()? == 1, "An agent saved a template by itself");
        }
        "template-proposal-small" => {
            rect("review-save")?;
            ensure!(enabled("review-save"));
            ensure!(holds("review-name", "Weekly intro"));
            ensure!(saved()? == 1, "An agent saved a template by itself");
        }
        _ => anyhow::bail!("no assertions for {name}"),
    }
    Ok(())
}
