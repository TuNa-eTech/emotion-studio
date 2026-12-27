//! Builds the engine once, as a release of the app would, and puts next to it all that is needed
//! to compile a project on another machine.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::{Result, run};

pub const MAC: bool = cfg!(target_os = "macos");
const LIBRARY: &str = if MAC { "dylib" } else { "so" };

/// What the app would ship.
pub struct Bundle {
    pub root: PathBuf,
    pub host: String,
    pub linker: Linker,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Linker {
    /// The one that comes with rustc, and stubs in place of Apple's SDK.
    Own,
    /// What `cc` finds: on a Mac, Xcode or its Command Line Tools.
    System,
}

impl Bundle {
    pub fn at(root: PathBuf) -> Result<Self> {
        let host = fs::read_to_string(root.join("host"))?;
        let linker = if MAC { Linker::Own } else { Linker::System };
        Ok(Self { root, host, linker })
    }

    pub fn toolchain(&self) -> PathBuf {
        self.root.join("toolchain")
    }

    pub fn sdk(&self) -> PathBuf {
        self.root.join("sdk")
    }

    pub fn stubs(&self) -> PathBuf {
        self.root.join("stubs")
    }

    pub fn standard_library(&self) -> PathBuf {
        let target = self.toolchain().join("lib/rustlib").join(&self.host);
        target.join("lib")
    }

    pub fn own_linker(&self) -> PathBuf {
        let target = self.toolchain().join("lib/rustlib").join(&self.host);
        target.join("bin/rust-lld")
    }

    pub fn engine(&self) -> PathBuf {
        self.sdk().join(format!("libstudio_engine.{LIBRARY}"))
    }
}

pub fn build(here: &Path, root: PathBuf) -> Result<Bundle> {
    if root.exists() {
        fs::remove_dir_all(&root)?;
    }
    fs::create_dir_all(root.join("sdk"))?;

    let version = run(Command::new("rustc").arg("-vV"))?;
    let host = version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .ok_or("rustc does not say its host")?;
    fs::write(root.join("host"), host)?;
    let bundle = Bundle::at(root)?;

    copy_toolchain(&bundle)?;
    copy_engine(here, &bundle)?;
    if MAC {
        name_by_rpath(&bundle.engine())?;
    }
    Ok(bundle)
}

/// rustc, its libraries, the linker and the standard library. No Cargo, docs or other targets.
fn copy_toolchain(bundle: &Bundle) -> Result<()> {
    let sysroot = run(Command::new("rustc").args(["--print", "sysroot"]))?;
    let (from, to) = (PathBuf::from(sysroot.trim()), bundle.toolchain());
    fs::create_dir_all(to.join("bin"))?;
    fs::copy(from.join("bin/rustc"), to.join("bin/rustc"))?;
    fs::create_dir_all(to.join("lib"))?;
    for entry in fs::read_dir(from.join("lib"))? {
        let entry = entry?;
        if entry.path().is_file() {
            fs::copy(entry.path(), to.join("lib").join(entry.file_name()))?;
        }
    }
    let target = Path::new("lib/rustlib").join(&bundle.host);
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

/// The engine, the metadata of the crates in it and the macros. Cargo says where they are.
fn copy_engine(here: &Path, bundle: &Bundle) -> Result<()> {
    let mut cargo = Command::new("cargo");
    cargo.current_dir(here).args([
        "rustc",
        "--release",
        "--locked",
        "--package=studio-engine",
        "--message-format=json-render-diagnostics",
        "--",
        // The project uses the same standard library. Two copies do not link.
        "-Cprefer-dynamic",
    ]);
    if MAC {
        // Leaves room for another install name.
        cargo.arg("-Clink-arg=-Wl,-headerpad_max_install_names");
    }
    let messages = run(cargo.stderr(Stdio::inherit()))?;
    for file in shipped(&messages) {
        let name = file.file_name().ok_or("an artifact without a name")?;
        fs::copy(&file, bundle.sdk().join(name))?;
    }
    if !bundle.engine().is_file() {
        return Err("Cargo did not report the engine".into());
    }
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
fn name_by_rpath(engine: &Path) -> Result<()> {
    let name = engine.file_name().unwrap_or_default().to_string_lossy();
    let id = format!("@rpath/{name}");
    run(Command::new("install_name_tool")
        .args(["-id", &id])
        .arg(engine))?;
    // Changing the file broke its signature.
    run(Command::new("codesign")
        .args(["--force", "--sign", "-"])
        .arg(engine))?;
    Ok(())
}

/// Text files that stand for Apple's SDK, which may not be passed on. They hold no symbols: those
/// are looked up when the program starts.
pub fn write_stubs(bundle: &Bundle, project: &Path) -> Result<()> {
    let lib = bundle.stubs().join("usr/lib");
    fs::create_dir_all(&lib)?;
    fs::write(
        lib.join("libSystem.tbd"),
        stub("/usr/lib/libSystem.B.dylib"),
    )?;

    // Print what would be linked, without linking.
    let mut rustc = crate::compile::rustc(bundle, project, &bundle.root.join("unused"));
    rustc.args(["-Clinker=/usr/bin/true", "--print=link-args"]);
    let output = rustc.output()?;
    let printed = String::from_utf8_lossy(&output.stdout);
    let (frameworks, libraries) = wanted(&printed);
    if printed.trim().is_empty() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(format!("rustc printed no link arguments: {error}").into());
    }
    for name in frameworks {
        let folder = bundle.stubs().join("System/Library/Frameworks");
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

/// Megabytes on disk.
pub fn size(path: &Path) -> Result<u64> {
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
    Ok(bytes(path)? / 1_000_000)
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
