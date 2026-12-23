//! Drive the real Rune binary with semantic events, isolated from the user's projects.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

const CASES: &[(&str, &[&str])] = &[
    ("desktop", &[]),
    ("narrow", &[]),
    ("scroll", &["start-#", "scroll"]),
    ("home", &["home"]),
    ("search", &["search"]),
    ("settings", &["settings"]),
    ("typing", &["settings", "input", "type:voice"]),
    ("chat", &["start-#"]),
    ("escape", &["start-#", "key:Escape"]),
    ("reference", &["start-@"]),
    ("workflow", &["start-/"]),
    ("catalog", &["segment2"]),
    ("focus", &["focus-preview"]),
    ("forward", &["forward"]),
    ("keyboard", &["key:."]),
    ("export", &["export"]),
];

pub fn reset_evidence(root: &Path) -> Result<()> {
    let summary = root.join("ui/cases.json");
    if summary.is_file() {
        fs::remove_file(summary)?;
    }
    for &(name, _) in CASES {
        let dir = root.join("ui").join(name);
        for filename in [
            "script.json",
            "tree.json",
            "actual.png",
            "diff.png",
            "rune.log",
        ] {
            let path = dir.join(filename);
            if path.is_file() {
                fs::remove_file(path)?;
            }
        }
    }
    Ok(())
}

pub fn run() -> Result<()> {
    let build = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "-p",
            "emotion-studio",
            "--message-format=json-render-diagnostics",
        ])
        .stderr(std::process::Stdio::inherit())
        .output()?;
    ensure!(build.status.success(), "building UI failed");
    let exe = build
        .stdout
        .split(|&b| b == b'\n')
        .find_map(|line| {
            let artifact = serde_json::from_slice::<Value>(line).ok()?;
            if artifact["target"]["name"] != "emotion-studio" {
                return None;
            }
            Some(std::path::PathBuf::from(artifact["executable"].as_str()?))
        })
        .context("cargo did not report the Studio executable")?;
    let root = Path::new("out/verification/ui");
    fs::create_dir_all(root)?;
    let mut failures = vec![];
    let mut outcomes = json!({});
    for &(name, steps) in CASES {
        let dir = root.join(name);
        fs::create_dir_all(&dir)?;
        let result = check(&exe, &dir, name, steps);
        outcomes[name] = json!(if result.is_ok() { "PASS" } else { "FAIL" });
        fs::write(
            root.join("cases.json"),
            serde_json::to_vec_pretty(&outcomes)?,
        )?;
        match result {
            Ok(()) => println!("PASS ui/{name}"),
            Err(e) => {
                eprintln!("FAIL ui/{name}: {e:#}");
                failures.push(name);
            }
        }
    }
    ensure!(failures.is_empty(), "failed UI scenarios: {failures:?}");
    Ok(())
}

fn check(exe: &Path, dir: &Path, name: &str, steps: &[&str]) -> Result<()> {
    let home = tempfile::tempdir()?;
    let events: Vec<_> = steps
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let t = 0.1 + 0.35 * i as f64;
            if *key == "scroll" {
                json!({"t":t,"type":"scroll","key":"chat-options","dy":-600,"dur":0.2})
            } else if let Some(text) = key.strip_prefix("type:") {
                json!({"t":t,"type":"type","text":text,"every":0.01})
            } else if let Some(key) = key.strip_prefix("key:") {
                json!({"t":t,"type":"key","name":key})
            } else {
                json!({"t":t,"type":"tap","key":key})
            }
        })
        .collect();
    let (w, h) = if matches!(name, "narrow" | "scroll") {
        (1024, 650)
    } else {
        (1280, 720)
    };
    let script = dir.join("script.json");
    fs::write(
        &script,
        serde_json::to_vec_pretty(&json!({"events":events}))?,
    )?;
    let tree = dir.join("tree.json");
    let snap = dir.join("actual.png");
    let diff = dir.join("diff.png");
    let mut child = Command::new(exe)
        .env("HOME", home.path())
        .env("LOCALAPPDATA", home.path())
        .env("XDG_DATA_HOME", home.path())
        .env("EMOTION_STUDIO_LIBRARY", home.path().join("projects"))
        .arg("--script")
        .arg(script)
        .arg("--snap")
        .arg(&snap)
        .arg("--tree")
        .arg(&tree)
        .args([
            "--scale",
            "1",
            "--size",
            &format!("{w}x{h}"),
            "--at",
            &(0.2 + steps.len() as f64 * 0.35).to_string(),
        ])
        .stderr(fs::File::create(dir.join("rune.log"))?)
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "Rune failed: see {}", dir.display());
            break;
        }
        if start.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            child.wait()?;
            bail!("Rune timed out");
        }
        thread::sleep(Duration::from_millis(50));
    }
    let doc: Value = serde_json::from_slice(&fs::read(tree)?)?;
    let nodes = doc["elements"].as_array().context("missing tree")?;
    let find = |key: &str| nodes.iter().find(|x| x["key"] == key);
    let rect = |key: &str| -> Result<[f64; 4]> {
        let node = find(key).with_context(|| format!("missing {key}"))?;
        let r @ [x, y, a, b] = serde_json::from_value(node["rect"].clone())?;
        ensure!(
            x >= 0.
                && y >= 0.
                && a > 0.
                && b > 0.
                && x + a <= w as f64 + 0.1
                && y + b <= h as f64 + 0.1
                && node["opacity"] != 0.0,
            "{key} inaccessible {r:?}"
        );
        Ok(r)
    };
    let focused = |label: &str, text: &str| {
        nodes
            .iter()
            .any(|x| x["label"] == label && x["focused"] == true && x["text"] == text)
    };
    match name {
        "desktop" | "narrow" => {
            for row in [["Chat", "preview", "Media"], ["agent", "model", "send"]] {
                let mut end = 0.;
                for k in row {
                    let [x, _, a, _] = rect(k)?;
                    ensure!(x >= end, "{k} overlaps its neighbour");
                    end = x + a;
                }
            }
            let [_, y, _, height] = rect("stage")?;
            ensure!(
                y + height <= rect("timeline-panel")?[1],
                "stage overlaps timeline"
            );
            if name == "narrow" {
                ensure!(find("fold-projects").is_some_and(|x| x["label"] == "Open projects"));
            }
        }
        "scroll" => {
            let [_, top, _, height] = rect("chat-options")?;
            let [_, y, _, h] = rect("suggestion-7")?;
            ensure!(
                y >= top && y + h <= top + height + 0.1,
                "last ability clipped after scroll"
            );
        }
        "home" => {
            rect("blank")?;
            ensure!(focused("What to make", ""));
        }
        "search" => {
            rect("command-0")?;
            ensure!(focused("Find a project or run a command", ""));
        }
        "settings" => {
            rect("nav-Voice")?;
            ensure!(find("header-title").is_some_and(|x| x["text"] == "Settings"));
        }
        "typing" => {
            rect("setting-result-0")?;
            ensure!(focused("Search settings", "voice"));
        }
        "chat" | "workflow" | "reference" => {
            let (title, text) = match name {
                "chat" => ("Abilities", "#"),
                "reference" => ("Media", "@"),
                _ => ("Commands", "/"),
            };
            rect("chat-options")?;
            ensure!(
                find("chat-options").is_some_and(|x| x["label"] == title)
                    && focused("Chat message", text)
            );
        }
        "escape" => ensure!(focused("Chat message", "#") && find("chat-options").is_none()),
        "catalog" => {
            rect("insert-clean")?;
        }
        "focus" => {
            rect("stage")?;
            rect("Chat")?;
            ensure!(find("Media").is_none() && find("timeline-panel").is_none());
        }
        "forward" | "keyboard" => ensure!(find("time").is_some_and(|x| x["text"] == "00:00:01")),
        "export" => {
            rect("export-dialog-dialog")?;
            ensure!(find("close-export").is_some_and(|x| x["focused"] == true));
        }
        _ => bail!("no assertions for {name}"),
    }
    let pixels = decode(&snap, w, h)?;
    if matches!(name, "desktop" | "narrow" | "typing" | "chat") {
        let expected = decode(&Path::new("tests/ui").join(format!("{name}.png")), w, h)?;
        let mut delta = Vec::with_capacity(pixels.len() / 4);
        for (a, b) in pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0)
        {
            delta.push(if a.iter().zip(b).any(|(&x, &y)| x.abs_diff(y) > 32) {
                255
            } else {
                0
            });
        }
        let changed = delta.iter().filter(|&&x| x != 0).count();
        if changed * 100 > delta.len() {
            let mut encoder = png::Encoder::new(fs::File::create(diff)?, w, h);
            encoder.set_color(png::ColorType::Grayscale);
            encoder.write_header()?.write_image_data(&delta)?;
            bail!(
                "{changed} changed pixels exceed 1%, inspect {}",
                dir.display()
            );
        }
    }
    Ok(())
}

fn decode(path: &Path, w: u32, h: u32) -> Result<Vec<u8>> {
    let mut reader =
        png::Decoder::new(std::io::BufReader::new(fs::File::open(path)?)).read_info()?;
    let mut pixels = vec![0; (w * h * 4) as usize];
    let info = reader.next_frame(&mut pixels)?;
    ensure!(
        (info.width, info.height) == (w, h)
            && info.color_type == png::ColorType::Rgba
            && info.bit_depth == png::BitDepth::Eight,
        "unexpected PNG format {}",
        path.display()
    );
    Ok(pixels)
}
