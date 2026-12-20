//! Links clang's runtime library into optimised macOS builds.
//!
//! FFmpeg asks at runtime which macOS it is on, through `__isPlatformVersionAtLeast`. Rust's
//! standard library has that function, but link-time optimisation (the `dist` profile) drops it
//! before FFmpeg's objects are linked: <https://github.com/rust-lang/rust/issues/164915>.
//! Remove this file once that is fixed.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let is = |name: &str, value: &str| std::env::var(name).is_ok_and(|v| v == value);
    // Profiles that inherit from `release`: no others use link-time optimisation.
    if !is("CARGO_CFG_TARGET_OS", "macos") || !is("PROFILE", "release") {
        return;
    }
    match runtime() {
        Some(library) => println!("cargo:rustc-link-arg-bins={}", library.display()),
        None => println!("cargo:warning=clang's runtime library was not found"),
    }
}

fn runtime() -> Option<PathBuf> {
    let asked = Command::new("clang").arg("-print-resource-dir").output();
    let folder = String::from_utf8(asked.ok()?.stdout).ok()?;
    let library = PathBuf::from(folder.trim()).join("lib/darwin/libclang_rt.osx.a");
    library.exists().then_some(library)
}
