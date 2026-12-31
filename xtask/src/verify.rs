//! Local selection is conservative. CI always tests the entire workspace on macOS.
use std::{collections::BTreeSet, fs, process::Command, time::Instant};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

const APP: &str = "emotion-studio";
const RENDER: &str = "emotion-render";
const PROJECT: &str = "emotion-project";
const CORE: &str = "emotion-ai-core";
const RUNTIME: &str = "emotion-ai-runtime";
const AGENT: &str = "emotion-agent";
const LIB: &str = "emotion-library";
const SCENES: &str = "emotion-scenes";
const ENGINE: &str = "emotion-engine";
const HARNESS: &str = "emotion-harness";
const PORTABLE: &[&str] = &[HARNESS, CORE, RUNTIME, AGENT, PROJECT, LIB, SCENES, "xtask"];
/// Tests that compile scenes. They need the folder that `cargo xtask engine` makes.
const SCENE_TESTS: [&str; 2] = [
    "test --locked -p emotion-render --test scenes -- --ignored",
    "test --locked -p emotion-studio with_the_engine -- --ignored",
];

// Allowed direct workspace dependencies, including dev/build dependencies.
fn allowed(name: &str) -> Result<&'static [&'static str]> {
    Ok(match name {
        HARNESS => &[AGENT, PROJECT, LIB],
        APP => &[HARNESS, AGENT, CORE, RUNTIME, LIB, PROJECT, RENDER, SCENES],
        // The library is only for its tests.
        RENDER => &[PROJECT, SCENES, LIB],
        LIB | SCENES => &[PROJECT],
        ENGINE => &[PROJECT, SCENES, RENDER],
        "xtask" => &[PROJECT, SCENES],
        RUNTIME => &[CORE],
        AGENT | CORE | PROJECT => &[],
        _ => bail!("Classify new workspace member {name} in xtask/src/verify.rs"),
    })
}

/// Rune leaves Open, Save and folder dialogs out unless asked.
const DIALOGS: &str = "native-file-dialog";

fn architecture(meta: &Value) -> Result<()> {
    for package in meta["packages"]
        .as_array()
        .context("cargo metadata packages")?
    {
        let name = package["name"].as_str().context("package name")?;
        let edges = allowed(name)?;
        for dep in package["dependencies"].as_array().context("dependencies")? {
            let target = dep["name"].as_str().context("dependency name")?;
            if !dep["path"].is_null() || target.starts_with("emotion-") {
                ensure!(
                    edges.contains(&target),
                    "Forbidden dependency {name} -> {target}"
                );
            }
            if target == "rune" || target.starts_with("rune-") {
                ensure!(name == APP, "{name} must remain independent of Rune");
            }
            // Scripted runs answer dialogs themselves, so only this notices that the app cannot.
            if target == "rune" && dep["features"].is_array() {
                let features = dep["features"].as_array().context("Rune features")?;
                ensure!(
                    features.iter().any(|f| f == DIALOGS),
                    "Rune needs {DIALOGS}, or no file dialog opens"
                );
            }
        }
    }
    Ok(())
}

fn output(program: &str, args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new(program).args(args).output()?;
    ensure!(
        out.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(out.stdout)
}

fn changes(base: &str) -> Result<BTreeSet<String>> {
    let mut paths = BTreeSet::new();
    for args in [
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            "--end-of-options",
            base,
            "--",
        ][..],
        &["ls-files", "--others", "--exclude-standard", "-z"],
    ] {
        for path in output("git", args)?
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
        {
            paths.insert(String::from_utf8_lossy(path).into_owned());
        }
    }
    Ok(paths)
}

#[derive(Default, Debug)]
struct Impact {
    risk: u8,
    packages: BTreeSet<&'static str>,
    ui: bool,
    scenes: bool,
    full: bool,
}

impl Impact {
    fn add(&mut self, path: &str) {
        let (risk, packages): (u8, &[&'static str]) =
            if path.starts_with("crates/library/project-template/") {
                self.ui = true;
                self.scenes = true;
                (4, &[LIB, AGENT, APP])
            } else if path.starts_with("docs/") || (!path.contains('/') && path.ends_with(".md")) {
                (0, &[])
            } else if path.starts_with("xtask/") {
                self.ui |= path.contains("ui_verify");
                (2, &["xtask"])
            } else if path.starts_with("crates/harness/") {
                (4, &[HARNESS, AGENT, LIB, PROJECT])
            } else if path.starts_with("crates/ai-") || path.starts_with("crates/agent/") {
                self.ui = true;
                (4, &[CORE, RUNTIME, AGENT, APP])
            } else if path.starts_with("crates/project/") {
                self.ui = true;
                self.scenes = true;
                (4, &[PROJECT, LIB, RENDER, APP])
            } else if path.starts_with("crates/scenes/") || path.starts_with("crates/engine/") {
                self.scenes = true;
                (4, &[SCENES, ENGINE, RENDER, APP])
            } else if path.starts_with("crates/render/") {
                self.scenes = true;
                (3, &[RENDER, ENGINE, APP])
            } else if path.starts_with("crates/library/") {
                self.ui = true;
                (3, &[LIB, APP])
            } else if path.starts_with("crates/app/") {
                self.ui = true;
                self.scenes |= path.contains("scenes") || path.ends_with("catalog.rs");
                let render = ["timeline", "export", "preview", "audio", "playback"]
                    .iter()
                    .any(|s| path.contains(s));
                if render {
                    self.packages.extend([PROJECT, RENDER]);
                }
                if ["saver", "storage", "project", "studio.rs"]
                    .iter()
                    .any(|s| path.contains(s))
                {
                    self.packages.extend([PROJECT, LIB]);
                }
                if [
                    "saver",
                    "studio.rs",
                    "abilities",
                    "services",
                    "eleven",
                    "models",
                    "review",
                    "ai/",
                    "chat",
                    "vault",
                    "settings",
                    "provider",
                    "trust",
                    "agent",
                    "project",
                    "storage",
                    "request",
                ]
                .iter()
                .any(|s| path.contains(s))
                {
                    (4, &[APP, AGENT, CORE, RUNTIME])
                } else if render {
                    (3, &[APP, PROJECT, RENDER])
                } else if path.ends_with(".svg") {
                    (1, &[APP])
                } else {
                    (2, &[APP])
                }
            } else {
                self.full = true;
                (4, &[])
            };
        self.risk = self.risk.max(risk);
        if packages.iter().any(|p| matches!(*p, LIB | AGENT | PROJECT)) {
            self.packages.insert(HARNESS);
        }
        self.packages.extend(packages);
    }
}

fn plan(mode: &str, impact: &Impact) -> Vec<String> {
    let mut checks = vec!["fmt --all --check".into(), "architecture".into()];
    let full = mode == "--full" || (mode == "auto" && impact.full);
    let packages = match mode {
        "--portable" | "--quick" => PORTABLE.to_vec(),
        "--ai" => vec![CORE, RUNTIME, AGENT, APP],
        "--render" => vec![PROJECT, RENDER, SCENES, ENGINE],
        "--ui" => vec![APP],
        _ => impact.packages.iter().copied().collect(),
    };
    if full || !packages.is_empty() {
        let scope = if full {
            "--workspace".into()
        } else {
            packages
                .iter()
                .map(|p| format!("-p {p}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        if mode != "--quick" {
            checks.push(format!(
                "clippy --locked {scope} --all-targets -- -D warnings"
            ));
        }
        let output = if full || packages.contains(&RENDER) {
            " -- --show-output"
        } else {
            ""
        };
        checks.push(format!("test --locked {scope}{output}"));
    }
    if full || mode == "--render" || (mode == "auto" && impact.scenes) {
        checks.push("engine".into());
        checks.extend(SCENE_TESTS.map(String::from));
    }
    if full || mode == "--ui" || (mode == "auto" && impact.ui) {
        checks.push("ui".into());
    }
    checks
}

fn execute(check: &str) -> Result<()> {
    match check {
        "architecture" => architecture(&serde_json::from_slice(&output(
            "cargo",
            &["metadata", "--locked", "--no-deps", "--format-version", "1"],
        )?)?),
        "ui" => crate::ui_verify::run(),
        "engine" => crate::engine::make(&std::env::current_dir()?),
        _ => {
            let status = Command::new("cargo")
                .args(check.split_ascii_whitespace())
                .status()?;
            ensure!(status.success(), "cargo {check} exited with {status}");
            Ok(())
        }
    }
}

pub fn run(args: &[String]) -> Result<()> {
    let (mut mode, mut base, mut preview) = ("auto", "HEAD", false);
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        match arg {
            "--plan" => preview = true,
            "--base" => base = args.next().context("--base requires a Git revision")?,
            "--quick" | "--portable" | "--ai" | "--render" | "--ui" | "--full"
                if mode == "auto" =>
            {
                mode = arg
            }
            _ => bail!("Unknown or conflicting option {arg}. Run cargo xtask help"),
        }
    }
    let files = changes(base)?;
    let mut impact = Impact {
        full: files.is_empty(),
        ..Impact::default()
    };
    for file in &files {
        impact.add(file);
    }
    let checks = plan(mode, &impact);
    let risk = (!files.is_empty()).then_some(impact.risk);
    println!(
        "Mode {mode}, {} paths against {base}, risk {}",
        files.len(),
        risk.map_or("unknown".into(), |r| format!("L{r}"))
    );
    for check in &checks {
        println!("  {check}");
    }
    if preview {
        return Ok(());
    }
    let dir = std::path::Path::new("out/verification");
    fs::create_dir_all(dir)?;
    let lock = fs::File::create(dir.join(".lock"))?;
    lock.try_lock()
        .context("another verification owns out/verification")?;
    let mut report = json!({
        "mode":mode,"base":base,"head":String::from_utf8(output("git",&["rev-parse","HEAD"])?)?.trim(),
        "files":files,"risk":risk,"independent_review_recommended":risk.map(|r|r>=3),
        "status":"RUNNING","checks":checks.iter().map(|c|json!({"name":c,"status":"SKIPPED"})).collect::<Vec<_>>()
    });
    let save = |report: &Value| {
        fs::write(
            dir.join("report.json"),
            serde_json::to_vec_pretty(report).unwrap(),
        )
    };
    save(&report)?;
    if checks.iter().any(|c| c == "ui") {
        crate::ui_verify::reset_evidence(dir)?;
    }
    if checks
        .iter()
        .any(|c| c.starts_with("test ") && (c.contains(RENDER) || c.contains("--workspace")))
    {
        let file = dir.join("render.json");
        if file.is_file() {
            ensure!(
                std::env::var_os("EMOTION_RENDER_BASELINE")
                    .is_none_or(|p| fs::canonicalize(p).ok() != fs::canonicalize(&file).ok()),
                "copy render.json to a separate baseline first"
            );
            fs::remove_file(file)?;
        }
    }
    let start = Instant::now();
    let mut failed = 0;
    for (i, check) in checks.iter().enumerate() {
        println!("Checking {check}");
        let t = Instant::now();
        let result = execute(check);
        let row = &mut report["checks"][i];
        row["duration_ms"] = json!(t.elapsed().as_millis());
        row["status"] = if let Err(error) = result {
            eprintln!("{error:#}");
            failed += 1;
            json!("FAIL")
        } else {
            json!("PASS")
        };
        save(&report)?;
    }
    report["duration_ms"] = json!(start.elapsed().as_millis());
    report["failed"] = json!(failed);
    report["status"] = json!(if failed == 0 { "PASS" } else { "FAIL" });
    save(&report)?;
    println!(
        "{} checks, {failed} failed in {:.1}s. See out/verification/report.json",
        checks.len(),
        start.elapsed().as_secs_f64()
    );
    ensure!(failed == 0, "verification failed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harness_is_portable_and_uses_only_the_project_ports() {
        assert!(PORTABLE.contains(&HARNESS));
        assert_eq!(allowed(HARNESS).unwrap(), &[AGENT, PROJECT, LIB]);
        let mut i = Impact::default();
        i.add("crates/harness/src/lib.rs");
        assert!(i.packages.contains(HARNESS));
        assert_eq!(i.risk, 4);
        execute("architecture").unwrap();
    }

    #[test]
    fn the_app_can_open_file_dialogs() {
        let app = |features: &[&str]| {
            let rune = json!({"name":"rune","path":null,"features":features});
            architecture(&json!({"packages":[{"name":APP,"dependencies":[rune]}]}))
        };
        assert!(app(&["desktop-shell", DIALOGS]).is_ok());
        assert!(app(&["desktop-shell"]).is_err());
        execute("architecture").unwrap();
    }

    #[test]
    fn risk_and_suites_accumulate() {
        let mut i = Impact::default();
        i.add("crates/app/src/chat_actions.rs");
        i.add("crates/app/src/timeline.rs");
        i.add("README.md");
        assert_eq!(i.risk, 4);
        let checks = plan("auto", &i);
        assert!(checks.iter().any(|c| c == "ui"));
        for name in [CORE, RUNTIME, AGENT, APP, PROJECT, RENDER] {
            assert!(
                checks
                    .iter()
                    .any(|c| c.starts_with("test ") && c.contains(name))
            );
        }
    }

    #[test]
    fn embedded_markdown_and_cross_cutting_changes() {
        let mut i = Impact::default();
        i.add("crates/library/project-template/AGENTS.md");
        assert!(i.packages.is_superset(&BTreeSet::from([LIB, AGENT, APP])));
        i.add("crates/app/src/ui/settings/audio.rs");
        assert!(
            i.packages
                .is_superset(&BTreeSet::from([CORE, RUNTIME, PROJECT, RENDER]))
        );
    }

    #[test]
    fn persistence_and_provider_entry_points_are_high_risk() {
        for name in ["services.rs", "saver.rs", "studio.rs", "abilities.rs"] {
            let mut i = Impact::default();
            i.add(&format!("crates/app/src/{name}"));
            assert_eq!(i.risk, 4);
            assert!(i.packages.contains(RUNTIME));
        }
    }

    #[test]
    fn what_draws_scenes_is_checked_with_the_engine() {
        for path in ["crates/engine/src/lib.rs", "crates/render/src/scene.rs"] {
            let mut i = Impact::default();
            i.add(path);
            let checks = plan("auto", &i);
            assert!(checks.iter().any(|check| check == "engine"), "{path}");
            for test in SCENE_TESTS {
                assert!(checks.iter().any(|check| check == test), "{path}");
            }
        }
        assert!(!plan("--portable", &Impact::default()).contains(&"engine".into()));
    }

    #[test]
    fn unknown_changes_select_everything() {
        let mut i = Impact::default();
        i.add("crates/new/src/lib.rs");
        assert_eq!(plan("auto", &i), plan("--full", &i));
        assert!(!plan("--quick", &i).join(" ").contains(APP));
    }

    #[test]
    fn forbidden_edges_fail_even_for_renamed_dependencies() {
        for target in [APP, RENDER, "rune-kit"] {
            let package = json!({"name":PROJECT,"dependencies":[{"name":target,"rename":"other","path":"../other"}]});
            assert!(architecture(&json!({"packages":[package]})).is_err());
        }
        assert!(architecture(&json!({"packages":[{"name":RUNTIME,"dependencies":[{"name":CORE,"path":"../core"}]}]})).is_ok());
    }
}
