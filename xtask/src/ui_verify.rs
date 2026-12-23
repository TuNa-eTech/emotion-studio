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
    (
        "dna-style",
        &[
            "start-@",
            "type:Bep",
            "key:Enter",
            "dna-context",
            "type:dish=sauce",
            "dna-once",
        ],
    ),
    (
        "dna-pin",
        &[
            "start-@",
            "type:Bep",
            "key:Enter",
            "dna-context",
            "type:dish=sauce",
            "dna-pin",
        ],
    ),
    (
        "dna-agent",
        &[
            "start-@",
            "type:Bep",
            "key:Enter",
            "dna-context",
            "type:dish=sauce",
            "dna-once",
            "type:Color the scene",
            "send",
            "allow-agent",
            "forward",
            "forward",
            "forward",
            "forward",
            "forward",
            "undo-turn",
            "composer",
            "type:Next request",
            "send",
            "allow-agent",
            "forward",
            "forward",
        ],
    ),
    (
        "dna-author",
        &[
            "creative-dna",
            "new-dna",
            "dna-add-group",
            "dna-field-0",
            "type:料理 · Bếp · مطبخ",
            "dna-submit",
            "dna-add-0",
            "dna-field-0",
            "type:Show thickness",
            "dna-field-1",
            "type:dish=sauce",
            "dna-submit",
            "dna-tab-Try",
            "dna-trials",
            "type:dish=sauce",
            "dna-save-test",
            "dna-publish",
        ],
    ),
    (
        "dna-sources",
        &[
            "creative-dna",
            "dna-capture",
            "scroll-sources",
            "dna-source-0",
            "dna-promote",
            "dna-accept",
            "dna-publish",
        ],
    ),
    (
        "dna-proposal",
        &[
            "creative-dna",
            "dna-start",
            "dna-message",
            "type:Keep real sounds.",
            "dna-send",
            "dna-allow",
            "wait-proposal",
            "dna-accept",
            "dna-publish",
        ],
    ),
    (
        "dna-variants",
        &[
            "creative-dna",
            "open-kitchen",
            "dna-tab-Try",
            "dna-retest",
            "dna-compare-variants",
        ],
    ),
    (
        "dna-lesson",
        &[
            "creative-dna",
            "open-kitchen",
            "dna-tab-References",
            "dna-learn",
            "dna-use",
            "dna-context",
            "type:dish=sauce",
            "dna-pin",
            "ratio",
            "menu:9:16",
            "creative-dna",
        ],
    ),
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

fn seed_styles(home: &Path, variants: bool) -> Result<()> {
    for (id, name, dish) in [
        ("kitchen", "Bếp", "sauce"),
        ("jp", "Japan", "bread"),
        ("vn", "Vietnam", "cake"),
    ] {
        let dna = home.join("projects/.creative-dna").join(id);
        fs::create_dir_all(&dna)?;
        let mut profile = json!({"id":id,"name":name,"revision":1});
        if id != "kitchen" {
            profile["base"] = json!({"id":"kitchen","revision":1});
        }
        let head = json!({"format":1,"summary":profile,"draft":1,"published":true});
        fs::write(dna.join("head.json"), serde_json::to_vec(&head)?)?;
        profile["draft"] = json!(1);
        if variants {
            profile["briefs"] = json!(["dish=sauce", "dish=bread", "dish=cake"]);
        }
        profile["groups"] = json!([{"id":"g","name":"Cooking","rules":[{
            "id":"r1","instruction":"Show thickness",
            "when":[{"key":"dish","op":"eq","value":dish}]
        }]}]);
        fs::write(dna.join("v1.json"), serde_json::to_vec(&profile)?)?;
        if !variants {
            break;
        }
    }
    Ok(())
}

fn check(exe: &Path, dir: &Path, name: &str, steps: &[&str]) -> Result<()> {
    let home = tempfile::tempdir()?;
    if matches!(
        name,
        "dna-style" | "dna-pin" | "dna-agent" | "dna-lesson" | "dna-variants"
    ) {
        seed_styles(home.path(), name == "dna-variants")?;
    }
    let mut extra = 0.0;
    let events: Vec<_> = steps
        .iter()
        .enumerate()
        .filter_map(|(i, key)| {
            let t = 0.1 + 0.35 * i as f64 + extra;
            if *key == "wait-proposal" {
                extra += 6.;
                return None;
            }
            Some(if *key == "scroll-sources" {
                json!({"t":t,"type":"scroll","key":"dna-content-References","dy":-420,"dur":0.22})
            } else if *key == "scroll" {
                json!({"t":t,"type":"scroll","key":"chat-options","dy":-600,"dur":0.2})
            } else if let Some(text) = key.strip_prefix("type:") {
                json!({"t":t,"type":"type","text":text,"every":0.01})
            } else if let Some(key) = key.strip_prefix("key:") {
                json!({"t":t,"type":"key","name":key})
            } else if let Some(id) = key.strip_prefix("menu:") {
                json!({"t":t,"type":"menu-pick","id":id})
            } else {
                json!({"t":t,"type":"tap","key":key})
            })
        })
        .collect();
    let (w, h) = if matches!(
        name,
        "dna-style" | "dna-author" | "dna-sources" | "dna-proposal" | "dna-variants"
    ) {
        (860, 560)
    } else if matches!(name, "narrow" | "scroll") {
        (1024, 650)
    } else if name == "dna-lesson" {
        // The full editor toolbar exposes the aspect ratio menu at this size.
        (1440, 900)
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
    let mut command = Command::new(exe);
    if matches!(name, "dna-agent" | "dna-proposal") {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let agents = home.path().join("agents");
            fs::create_dir(&agents)?;
            let stub = agents.join("claude");
            fs::copy(
                if name == "dna-proposal" {
                    "tests/ui/dna-chat.sh"
                } else {
                    "tests/ui/dna-agent.sh"
                },
                &stub,
            )?;
            fs::set_permissions(&stub, fs::Permissions::from_mode(0o700))?;
            // CLI replies arrive in wall time. Virtual frames can reach the
            // next tap before the child process has even started on CI.
            command
                .arg("--realtime")
                .env("EMOTION_STUDIO_AGENTS", agents);
        }
        #[cfg(not(unix))]
        bail!("The offline DNA agent fixture needs a POSIX shell");
    }
    let mut child = command
        .env("HOME", home.path())
        .env("LOCALAPPDATA", home.path())
        .env("XDG_DATA_HOME", home.path())
        .env("EMOTION_STUDIO_LIBRARY", home.path().join("projects"))
        .env("RUNE_PREFS_DIR", home.path().join("prefs"))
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
            &(0.2 + steps.len() as f64 * 0.35 + extra).to_string(),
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
            rect("home-dna")?;
            ensure!(focused("What to make", ""));
        }
        "dna-agent" => {
            let read = |file: &str| -> Result<Value> {
                Ok(serde_json::from_slice(&fs::read(home.path().join(file))?)?)
            };
            let original = read("original")?;
            ensure!(original != read("edited")?, "simulated edit did not run");
            ensure!(
                original == read("undone")?,
                "undo did not restore the saved clip"
            );
            let sent = fs::read_to_string(home.path().join("requests"))?;
            let turns: Vec<_> = sent.lines().collect();
            ensure!(
                turns.len() == 2
                    && turns[0].contains("Show thickness")
                    && turns[1].contains("Next request")
            );
            for private in [
                "Creative DNA",
                "secret sauce",
                "Color the scene",
                "Show thickness",
            ] {
                ensure!(
                    !turns[1].contains(private),
                    "first style leaked into the next turn"
                );
            }
        }
        "dna-variants" => {
            let dishes = ["sauce", "bread", "cake"];
            for (style, target) in ["Bếp", "Japan", "Vietnam"].into_iter().zip(dishes) {
                for dish in dishes {
                    let count = usize::from(dish == target);
                    let text = format!("{style} · {count} matched · dish={dish}");
                    ensure!(nodes.iter().any(|e| e["text"] == text), "missing {text}");
                }
            }
        }
        "dna-lesson" => {
            ensure!(nodes.iter().any(|e| e["text"] == "Compose for 9:16."));
            ensure!(nodes.iter().any(|e| e["text"] == "Turn off suggestions"));
            let dir = home.path().join("projects/.creative-dna/kitchen");
            let sources: Vec<Value> = serde_json::from_slice(&fs::read(dir.join("sources.json"))?)?;
            ensure!(
                sources.len() == 1
                    && sources[0]["key"] == "aspect"
                    && sources[0]["value"] == "9:16"
            );
            let head: Value = serde_json::from_slice(&fs::read(dir.join("head.json"))?)?;
            // Opting in saves a new draft. The lesson itself remains a source.
            ensure!(head["summary"]["revision"] == 1);
            let draft = dir.join(format!("draft-{}.json", head["draft"]));
            let draft: Value = serde_json::from_slice(&fs::read(draft)?)?;
            ensure!(draft["learning"] == true);
            ensure!(!draft["groups"].to_string().contains("9:16"));
            ensure!(draft["groups"][0]["rules"][0]["instruction"] == "Show thickness");
            ensure!(!fs::read_to_string(dir.join("v1.json"))?.contains("9:16"));
        }
        "dna-author" | "dna-sources" | "dna-proposal" => {
            rect("dna-publish")?;
            let root = home.path().join("projects/.creative-dna");
            let saved = fs::read_dir(root)?
                .flatten()
                .map(|e| e.path().join("v1.json"))
                .find(|file| file.is_file())
                .context("missing published v1")?;
            let profile: Value = serde_json::from_slice(&fs::read(saved)?)?;
            let group = &profile["groups"][0];
            let rule = &group["rules"][0];
            if name == "dna-author" {
                ensure!(group["name"] == "料理 · Bếp · مطبخ");
                ensure!(rule["when"][0]["value"] == "sauce");
                ensure!(profile["briefs"][0] == "dish=sauce");
                rect("dna-retest")?;
                ensure!(
                    nodes
                        .iter()
                        .any(|e| e["text"] == "Applies · Show thickness")
                );
            } else {
                rect("edit-0-0")?;
                if name == "dna-sources" {
                    ensure!(
                        rule["key"] == "aspect"
                            && rule["source"]
                                .as_str()
                                .is_some_and(|s| s.contains("frames"))
                    );
                } else {
                    ensure!(rule["when"][0]["value"] == "sauce");
                    let cwd = fs::read_to_string(home.path().join("dna-requests"))?;
                    ensure!(
                        cwd.lines().count() == 1 && !Path::new(cwd.trim()).exists(),
                        "a single disposable working folder is required"
                    );
                }
            }
        }
        "dna-style" | "dna-pin" => {
            rect("dna-chip")?;
            rect("composer")?;
            rect("send")?;
            let pins = home.path().join("projects/.creative-dna/pins.json");
            if name == "dna-pin" {
                let pins: Value = serde_json::from_slice(&fs::read(pins)?)?;
                ensure!(pins.as_object().is_some_and(|m| {
                    m.values().any(|pin| {
                        pin["pin"] == json!({"id":"kitchen","revision":1})
                            && pin["labels"] == "dish=sauce"
                    })
                }));
            } else {
                ensure!(!pins.exists() && focused("Chat message", ""));
            }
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
