//! Makes the folder with which the app compiles the scenes of a project: the engine, the metadata
//! of the crates in it, and rustc. See `crates/scenes/src/engine.rs` for what is in it.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail, ensure};
use emotion_scenes::{Engine, LIBRARY, Linker, rustc};
use serde_json::Value;
use sha2::{Digest, Sha256};

const MAC: bool = cfg!(target_os = "macos");

/// Builds it into `target/engine`, where a development build of the app finds it.
pub fn make(root: &Path) -> Result<()> {
    let done = root.join("target/engine");
    let new = root.join("target/engine.new");
    if new.exists() {
        fs::remove_dir_all(&new)?;
    }
    fs::create_dir_all(new.join("sdk"))?;
    let version = said(Command::new("rustc").arg("-vV").current_dir(root))?;
    let host = version.lines().find_map(|line| line.strip_prefix("host: "));
    let host = host.context("rustc does not say its host")?;
    fs::write(new.join("host"), host)?;
    let engine = Engine {
        root: new.canonicalize()?,
        host: host.into(),
        id: String::new(),
    };

    copy_engine(root, &engine)?;
    if MAC {
        name_by_rpath(&engine.library())?;
    }
    copy_toolchain(root, &engine)?;
    if MAC {
        write_stubs(&engine)?;
    }
    fs::write(new.join("id"), id(&engine, &version)?)?;

    ensure!(Engine::at(&new).is_some(), "incomplete scene engine");

    // A running app keeps the files it has open.
    if done.exists() {
        fs::remove_dir_all(&done)?;
    }
    fs::rename(&new, &done)?;
    let size = bytes(&done)? / 1_000_000;
    println!("{} ({size} MB)", done.display());
    Ok(())
}

/// Programs are compiled again when this changes.
fn id(engine: &Engine, version: &str) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(version);
    let mut file = fs::File::open(engine.library())?;
    let mut part = vec![0; 1 << 20];
    loop {
        let length = file.read(&mut part)?;
        if length == 0 {
            break;
        }
        hash.update(&part[..length]);
    }
    let hash = hash.finalize();
    Ok(hash[..12].iter().map(|b| format!("{b:02x}")).collect())
}

/// rustc, its libraries, the linker and the standard library. No Cargo, docs or other targets.
fn copy_toolchain(root: &Path, engine: &Engine) -> Result<()> {
    let mut rustc = Command::new("rustc");
    let sysroot = said(rustc.args(["--print", "sysroot"]).current_dir(root))?;
    let (from, to) = (PathBuf::from(sysroot.trim()), engine.toolchain());
    fs::create_dir_all(to.join("bin"))?;
    fs::copy(from.join("bin/rustc"), to.join("bin/rustc"))?;
    fs::create_dir_all(to.join("lib"))?;
    for entry in fs::read_dir(from.join("lib"))? {
        let entry = entry?;
        if entry.path().is_file() {
            fs::copy(entry.path(), to.join("lib").join(entry.file_name()))?;
        }
    }
    let target = Path::new("lib/rustlib").join(&engine.host);
    copy_folder(&from.join(&target), &to.join(&target))
}

fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_folder(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

/// Cargo says where the engine and the metadata of its crates are.
fn copy_engine(root: &Path, engine: &Engine) -> Result<()> {
    let mut cargo = Command::new("cargo");
    cargo.current_dir(root).args([
        "rustc",
        "--release",
        "--locked",
        "--package=emotion-engine",
        "--crate-type=dylib",
        "--message-format=json-render-diagnostics",
        "--",
        // The project uses the same standard library. Two copies do not link.
        "-Cprefer-dynamic",
    ]);
    if MAC {
        // Leaves room for another install name.
        cargo.arg("-Clink-arg=-Wl,-headerpad_max_install_names");
    }
    let messages = said(cargo.stderr(Stdio::inherit()))?;
    for file in shipped(&messages) {
        let name = file.file_name().context("an artifact without a name")?;
        fs::copy(&file, engine.sdk().join(name))?;
    }
    ensure!(
        engine.library().is_file(),
        "Cargo did not report the engine"
    );
    Ok(())
}

/// Metadata and dynamic libraries among the artifacts of Cargo's JSON messages.
fn shipped(messages: &str) -> BTreeSet<PathBuf> {
    messages
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|message| message["reason"] == "compiler-artifact")
        .filter_map(|message| message["filenames"].as_array().cloned())
        .flatten()
        .filter_map(|file| file.as_str().map(PathBuf::from))
        .filter(|file| {
            let extension = file.extension().and_then(|e| e.to_str());
            extension == Some("rmeta") || extension == Some(LIBRARY)
        })
        .collect()
}

/// Compiled projects look for the engine in their rpath, not where it was built.
fn name_by_rpath(library: &Path) -> Result<()> {
    let name = library.file_name().unwrap_or_default().to_string_lossy();
    let id = format!("@rpath/{name}");
    said(
        Command::new("install_name_tool")
            .args(["-id", &id])
            .arg(library),
    )?;
    // Changing the file broke its signature.
    said(
        Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(library),
    )?;
    Ok(())
}

/// Text files that stand for Apple's SDK, which may not be passed on. They hold no symbols: those
/// are looked up when the program starts.
fn write_stubs(engine: &Engine) -> Result<()> {
    let lib = engine.stubs().join("usr/lib");
    fs::create_dir_all(&lib)?;
    fs::write(
        lib.join("libSystem.tbd"),
        stub("/usr/lib/libSystem.B.dylib"),
    )?;

    // Print what a project would link, without linking it.
    let work = tempfile::tempdir()?;
    let work = work.path().canonicalize()?;
    for (file, text) in emotion_project::crate_files(&Default::default()) {
        let path = work.join(file);
        fs::create_dir_all(path.parent().context("a file has a folder")?)?;
        fs::write(path, text)?;
    }
    let mut print = rustc(engine, &work, &work.join("unused"), Linker::Own);
    print.args(["-Clinker=/usr/bin/true", "--print=link-args"]);
    let output = print.output()?;
    let printed = String::from_utf8_lossy(&output.stdout);
    let (frameworks, libraries) = wanted(&printed);
    if printed.trim().is_empty() {
        let error = String::from_utf8_lossy(&output.stderr);
        bail!("rustc printed no link arguments: {error}");
    }
    for name in frameworks {
        let folder = engine.stubs().join("System/Library/Frameworks");
        let folder = folder.join(format!("{name}.framework"));
        fs::create_dir_all(&folder)?;
        let path = format!("/System/Library/Frameworks/{name}.framework/{name}");
        fs::write(folder.join(format!("{name}.tbd")), stub(&path))?;
    }
    for name in libraries.iter().filter(|name| *name != "System") {
        // These two are part of libSystem.
        let path = match name.as_str() {
            "c" | "m" => "/usr/lib/libSystem.B.dylib".into(),
            _ => format!("/usr/lib/lib{name}.dylib"),
        };
        fs::write(lib.join(format!("lib{name}.tbd")), stub(&path))?;
    }
    Ok(())
}

fn stub(path: &str) -> String {
    format!(
        "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos, x86_64-macos ]\n\
         install-name: '{path}'\ncurrent-version: 1\nexports: []\n...\n"
    )
}

/// The frameworks and libraries in a linker command.
fn wanted(command: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let words: Vec<&str> = command
        .split_whitespace()
        .map(|word| word.trim_matches('"'))
        .collect();
    let frameworks = words
        .windows(2)
        .filter(|pair| pair[0].ends_with("-framework"))
        .map(|pair| pair[1].to_owned())
        .collect();
    let libraries = words
        .iter()
        .filter_map(|word| word.strip_prefix("-l").or(word.strip_prefix("-needed-l")))
        .map(str::to_owned)
        .collect();
    (frameworks, libraries)
}

/// Runs a command and returns what it says.
fn said(command: &mut Command) -> Result<String> {
    let output = command.output().with_context(|| format!("{command:?}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        bail!("{command:?} ended with {}: {error}", output.status);
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn bytes(path: &Path) -> std::io::Result<u64> {
    let mut sum = 0;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let facts = entry.metadata()?;
        sum += match facts.is_dir() {
            true => bytes(&entry.path())?,
            false => facts.len(),
        };
    }
    Ok(sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linker_command_names_what_needs_a_stub() {
        let command = r#""ld" "-framework" "Metal" "-lc++" "-framework" "CoreFoundation" "-lSystem" "-needed-lSystem" "-L" "/x" "-lobjc""#;
        let (frameworks, libraries) = wanted(command);
        assert_eq!(Vec::from_iter(frameworks), ["CoreFoundation", "Metal"]);
        assert_eq!(Vec::from_iter(libraries), ["System", "c++", "objc"]);
    }

    #[test]
    fn only_metadata_and_dynamic_libraries_are_shipped() {
        let message =
            |files: &str| format!(r#"{{"reason":"compiler-artifact","filenames":[{files}]}}"#);
        let messages = [
            message(r#""/t/liba-1.rlib","/t/liba-1.rmeta""#),
            message(&format!(r#""/t/libmacro-2.{LIBRARY}""#)),
            r#"{"reason":"build-script-executed","filenames":["/t/x.rmeta"]}"#.into(),
            "not JSON".into(),
        ];
        let files = shipped(&messages.join("\n"));
        let expected = ["/t/liba-1.rmeta".into(), format!("/t/libmacro-2.{LIBRARY}")];
        assert_eq!(files, expected.map(PathBuf::from).into());
    }
}
