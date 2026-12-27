use super::*;
use std::os::unix::fs::symlink;

fn fixture() -> (TempDir, Prepared) {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join(APP);
    let stage = staging(root.path()).unwrap();
    assert_eq!(
        stage.path().metadata().unwrap().permissions().mode() & 0o777,
        0o700
    );
    for (bundle, data) in [(&target, "old"), (&stage.path().join(APP), "new")] {
        fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        fs::write(bundle.join(EXE), data).unwrap();
        fs::write(bundle.join(PLIST), data).unwrap();
    }
    let original = identify(&target).unwrap();
    let candidate = identify(&stage.path().join(APP)).unwrap();
    (
        root,
        Prepared {
            target,
            original,
            stage,
            candidate,
        },
    )
}

#[test]
fn only_the_installed_app_can_update_in_place() {
    let user = Path::new("/Users/Example Name");
    let app = Path::new("/Applications").join(APP);
    let local = user.join("Applications").join(APP);
    for target in [&app, &local] {
        assert_eq!(destination(&target.join(EXE), Some(user)).unwrap(), *target);
    }
    for exe in [
        user.join("Downloads").join(APP).join(EXE),
        Path::new("/Volumes/Emotion Studio").join(APP).join(EXE),
        Path::new("/Applications/Other.app").join(EXE),
        app.join("Contents/MacOS/other"),
    ] {
        assert!(destination(&exe, Some(user)).is_err());
    }
    assert!(prepare(Path::new("unused.dmg"), "1.2.3").is_err());
}

#[test]
fn an_exchange_installs_the_whole_app_and_a_schedule_failure_rolls_back() {
    for success in [true, false] {
        let (root, update) = fixture();
        let stage = update.stage.path().to_owned();
        let result = update.exchange(|app| {
            assert_eq!(fs::read(app.join(EXE)).unwrap(), b"new");
            assert_eq!(fs::read(app.join(PLIST)).unwrap(), b"new");
            assert_eq!(fs::read(stage.join(APP).join(EXE)).unwrap(), b"old");
            if success {
                Ok(())
            } else {
                Err(std::io::Error::other("no process"))
            }
        });
        assert_eq!(result.is_ok(), success);
        assert!(!stage.exists());
        for file in [EXE, PLIST] {
            assert_eq!(
                fs::read(root.path().join(APP).join(file)).unwrap(),
                if success { b"new" } else { b"old" }
            );
        }
    }
}

#[test]
fn a_changed_installation_or_staged_symlink_is_never_swapped() {
    for replaced in [true, false] {
        let (root, update) = fixture();
        let target = root.path().join(APP);
        if replaced {
            fs::rename(&target, root.path().join("saved")).unwrap();
            fs::create_dir(&target).unwrap();
        } else {
            let exe = update.stage.path().join(APP).join(EXE);
            fs::remove_file(&exe).unwrap();
            symlink(target.join(EXE), exe).unwrap();
        }
        assert!(update.exchange(|_| panic!("unexpected relaunch")).is_err());
        let unchanged = if replaced {
            root.path().join("saved")
        } else {
            target
        };
        assert_eq!(fs::read(unchanged.join(EXE)).unwrap(), b"old");
    }
}

#[test]
fn relaunch_waits_for_exit_and_passes_the_path_literally() {
    let mut old = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let app = "/Users/It's $HOME/Applications/Emotion Studio.app";
    let script = RELAUNCH.replace("/usr/bin/open", "/bin/echo");
    let mut waiter = Command::new("/bin/sh")
        .args(["-c", &script, "relaunch"])
        .arg(old.id().to_string())
        .arg(app)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(waiter.try_wait().unwrap().is_none());
    assert!(old.wait().unwrap().success());
    let done = waiter.wait_with_output().unwrap();
    assert!(done.status.success());
    assert_eq!(done.stdout, app.as_bytes());
}

#[test]
#[ignore = "Requires a verified native release DMG and its version in EMOTION_TEST_MAC_DMG and EMOTION_TEST_MAC_VERSION"]
fn verified_dmg_in_a_disposable_app_folder() {
    let image = PathBuf::from(std::env::var_os("EMOTION_TEST_MAC_DMG").unwrap());
    let version = std::env::var("EMOTION_TEST_MAC_VERSION").unwrap();
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join(APP);
    copy_image(&image, &target).unwrap();
    assert!(validate(&target, "invalid").is_err());
    let update = prepare_at(&image, &version, target.clone(), &version).unwrap();
    let first = identify(&target).unwrap();
    update.exchange(|_| Ok(())).unwrap();
    assert_ne!(first, identify(&target).unwrap());
    validate(&target, &version).unwrap();
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}
