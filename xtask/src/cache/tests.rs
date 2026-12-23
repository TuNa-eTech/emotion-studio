use super::*;
use tempfile::tempdir;

fn limits() -> Limits {
    Limits {
        warn: 8 * GIB,
        limit: 10 * GIB,
        reserve: 15 * GIB,
    }
}

#[test]
fn boundaries_and_low_space() {
    let l = limits();
    assert_eq!(l.action(8 * GIB - 1, 15 * GIB), Action::Keep);
    assert_eq!(l.action(8 * GIB, 15 * GIB), Action::Warn);
    assert_eq!(l.action(10 * GIB, 15 * GIB), Action::Warn);
    assert_eq!(l.action(10 * GIB + 1, 15 * GIB), Action::Trim);
    assert_eq!(l.action(1024, 15 * GIB - 1), Action::Trim);
    assert_eq!(l.action(0, 0), Action::Keep);
}

fn fixture() -> tempfile::TempDir {
    let root = tempdir().unwrap();
    for dir in [
        "debug/deps",
        "debug/incremental",
        "rune-hot",
        "aarch64-apple-darwin/rune-hot",
        "tools",
        "release",
    ] {
        let path = root.path().join(dir);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("sample"), [42; 8192]).unwrap();
    }
    fs::write(root.path().join("debug/app"), "binary").unwrap();
    root
}

#[test]
fn optimize_rechecks_after_incremental_and_preserves_binary() {
    let t = fixture();
    let debug = t.path().join("debug");
    trim(&debug, false, |_| Ok(false)).unwrap();
    assert!(!debug.join("incremental").exists());
    assert!(debug.join("deps/sample").is_file());
    trim(&debug, false, |_| Ok(true)).unwrap();
    assert!(!debug.join("deps").exists());
    assert!(debug.join("app").is_file());
}

#[test]
fn clean_preserves_cargo_locks_hot_reload_and_originals() {
    let t = fixture();
    let debug = t.path().join("debug");
    let lock = debug.join(".cargo-lock");
    File::create(&lock).unwrap();
    let source = t.path().join("source");
    fs::write(&source, "original").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&source, debug.join("deps/link")).unwrap();
    trim(&debug, true, |_| Ok(false)).unwrap();
    assert!(lock.is_file());
    assert!(!debug.join("app").exists());
    assert!(!debug.join("deps").exists());
    assert_eq!(fs::read_to_string(source).unwrap(), "original");
    for dir in [
        "rune-hot",
        "aarch64-apple-darwin/rune-hot",
        "tools",
        "release",
    ] {
        assert_eq!(
            fs::read(t.path().join(dir).join("sample")).unwrap(),
            [42; 8192]
        );
    }
}

#[test]
fn cargo_and_task_locks_defer_cleanup() {
    let t = fixture();
    let debug = t.path().join("debug");
    let running = task_lock(t.path()).unwrap();
    running.lock_shared().unwrap();
    assert!(exclusive(t.path()).is_err());
    drop(running);
    for name in CARGO_LOCKS {
        let lock = File::create(debug.join(name)).unwrap();
        lock.lock().unwrap();
        assert!(exclusive(t.path()).is_err());
    }
    assert!(exclusive(t.path()).is_ok());
    assert!(debug.join("deps/sample").is_file());
}

#[cfg(unix)]
#[test]
fn redirected_output_is_rejected() {
    use std::os::unix::fs::symlink;
    let t = fixture();
    let link = t.path().join("target");
    symlink(t.path(), &link).unwrap();
    assert!(check_directory(&link).is_err());
    let debug = t.path().join("debug");
    fs::rename(&debug, t.path().join("original")).unwrap();
    symlink(t.path().join("original"), &debug).unwrap();
    assert!(exclusive(t.path()).is_err());
    assert!(debug.join("app").exists());
}

#[test]
fn detect_unwrapped_cargo_tests_without_inspecting_arguments() {
    assert!(busy("/path/to/toolchain/bin/cargo\n"));
    assert!(busy("cargo-nextest\n"));
    assert!(!busy("/bin/zsh\nxtask\ncargo-cache\n"));
}

#[test]
fn custom_build_paths_and_requested_test_executables_are_protected() {
    assert_eq!(phases(false, &["--all-targets".into()]), (true, true));
    assert_eq!(phases(false, &["--no-run".into()]), (true, false));
    for option in ["--target-dir=elsewhere", "--config", "--manifest-path"] {
        assert_eq!(phases(true, &[option.into()]), (false, false));
    }
    for option in ["--no-run", "--example=media", "--all-targets"] {
        assert_eq!(phases(true, &[option.into()]), (true, false));
    }
    assert_eq!(
        phases(true, &["--".into(), "--example".into()]),
        (true, true)
    );
}
