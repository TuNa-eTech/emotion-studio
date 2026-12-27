//! An app that carries the bundle and compiles a project when it is opened, as Emotion Studio
//! would.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::bundle::{Bundle, Linker};
use crate::compile::compile;
use crate::host::{self, Host, fact, finish};
use crate::{Result, run};

const INFO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Spike</string>
<key>CFBundleIdentifier</key><string>dev.emotionstudio.scene-spike</string>
<key>CFBundleName</key><string>Scene spike</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>LSUIElement</key><true/>
</dict></plist>
"#;

/// Who signs, and the notarytool profile if Apple shall check it.
pub struct Signer {
    pub identity: String,
    pub notary: Option<String>,
}

/// Builds and signs the app, opens it and returns what it found out.
pub fn check(here: &Path, host: &Host<'_>, out: &Path, signer: Option<&Signer>) -> Result<String> {
    if out.exists() {
        fs::remove_dir_all(out)?;
    }
    let app = out.join("Spike.app");
    let contents = app.join("Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::create_dir_all(contents.join("Resources"))?;
    fs::write(contents.join("Info.plist"), INFO)?;
    fs::copy(std::env::current_exe()?, contents.join("MacOS/Spike"))?;
    host::copy_project(here, &contents.join("Resources"))?;
    // Keeps links and is much faster than reading every file here.
    run(Command::new("ditto")
        .arg(&host.bundle.root)
        .arg(contents.join("Resources/bundle")))?;

    let mut code = Vec::new();
    find_code(&contents.join("Resources"), &mut code)?;
    sign(&code, signer)?;
    sign(std::slice::from_ref(&app), signer)?;
    run(Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&app))?;
    if let Some(profile) = signer.and_then(|signer| signer.notary.as_ref()) {
        notarize(&app, out, profile)?;
    }

    let work = out.join("work");
    fs::create_dir_all(&work)?;
    let mut open = Command::new("open")
        .args(["-W", "-n"])
        .arg(&app)
        .args(["--args", "inside"])
        .arg(&work)
        .arg(match host.bundle.linker {
            Linker::Own => "own",
            Linker::System => "system",
        })
        .arg(if host.sandboxed { "sandbox" } else { "plain" })
        .spawn()?;
    finish(&mut open, Duration::from_secs(300))?;
    let result = fs::read_to_string(work.join("result"))
        .map_err(|_| "macOS did not let the app start, or it crashed")?;
    match result.split_once(':') {
        Some(("ok", text)) => Ok(text.trim().into()),
        _ => Err(result.into()),
    }
}

/// What the app does once it is open.
pub fn inside(work: &Path, linker: &str, sandbox: &str) -> Result<()> {
    let result = match try_inside(work, linker, sandbox) {
        Ok(text) => format!("ok: {text}"),
        Err(error) => format!("failed: {error}"),
    };
    Ok(fs::write(work.join("result"), result)?)
}

fn try_inside(work: &Path, linker: &str, sandbox: &str) -> Result<String> {
    let program = std::env::current_exe()?.canonicalize()?;
    let contents = program.parent().and_then(Path::parent);
    let resources = contents.ok_or("not in an app")?.join("Resources");
    let mut bundle = Bundle::at(resources.join("bundle"))?;
    if linker == "system" {
        bundle.linker = Linker::System;
    }
    let output = work.join("film");
    let compiled = compile(&bundle, &resources, &output)?;
    if !compiled.errors.is_empty() {
        return Err(compiled.errors.join("; ").into());
    }
    let mark = Command::new("/usr/bin/xattr")
        .args(["-p", "com.apple.quarantine"])
        .arg(&output)
        .output()?;
    if mark.status.success() {
        return Err("the compiled project is quarantined".into());
    }
    let host = Host {
        bundle: &bundle,
        project: resources,
        program: output,
        out: work.join("host"),
        sandboxed: sandbox == "sandbox",
    };
    let look = host.look()?;
    if fact(&look, "blank") != "false" {
        return Err("a frame is blank".into());
    }
    let time = compiled.time.as_millis();
    Ok(format!("compiled in {time} ms, {}", fact(&look, "device")))
}

fn sign(files: &[PathBuf], signer: Option<&Signer>) -> Result<()> {
    for files in files.chunks(50) {
        let mut codesign = Command::new("codesign");
        codesign.arg("--force");
        match signer {
            // Notarization asks for both options.
            Some(signer) => codesign
                .args(["--options", "runtime", "--timestamp", "--sign"])
                .arg(&signer.identity),
            None => codesign.args(["--sign", "-"]),
        };
        run(codesign.args(files))?;
    }
    Ok(())
}

fn find_code(folder: &Path, found: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            find_code(&path, found)?;
        } else if is_code(&path)? {
            found.push(path);
        }
    }
    Ok(())
}

/// Whether a file starts like a Mach-O file, for one processor or several.
fn is_code(path: &Path) -> Result<bool> {
    let mut start = [0; 4];
    let read = fs::File::open(path)?.read(&mut start)?;
    let known = [[0xcf, 0xfa, 0xed, 0xfe], [0xca, 0xfe, 0xba, 0xbe]];
    Ok(read == 4 && known.contains(&start))
}

/// Sends the app to Apple. Only runs when `SPIKE_NOTARY_PROFILE` is set.
fn notarize(app: &Path, out: &Path, profile: &str) -> Result<()> {
    let zip = out.join("Spike.zip");
    run(Command::new("ditto")
        .args(["-c", "-k", "--keepParent"])
        .args([app, &zip]))?;
    run(Command::new("xcrun")
        .args([
            "notarytool",
            "submit",
            "--wait",
            "--keychain-profile",
            profile,
        ])
        .arg(&zip))?;
    run(Command::new("xcrun").args(["stapler", "staple"]).arg(app))?;
    // As if it had been downloaded, so that Gatekeeper looks at it.
    let mark = "0083;00000000;Safari;";
    run(Command::new("xattr")
        .args(["-w", "com.apple.quarantine", mark])
        .arg(app))?;
    Ok(())
}
