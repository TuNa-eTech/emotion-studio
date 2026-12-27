use super::*;
use serde_json::{Value, json};

const ID: &str = "fb1bb80a-2f9f-43c1-9021-e66f8f884f50";
const DATA: &[u8] = b"test installer";

fn fixture() -> Value {
    let (platform, extension) = platform(std::env::consts::OS, std::env::consts::ARCH).unwrap();
    let filename = format!("Emotion-Studio-0.10.0-{platform}.{extension}");
    json!({
        "version": "0.10.0", "status": "published", "channel": "stable",
        "assets": [{"platform": platform, "file": {
            "id": ID, "filename": filename, "url": format!("{CMS}/files/{ID}/{filename}"),
            "size": DATA.len(), "sha256": format!("{:x}", Sha256::digest(DATA))
        }}]
    })
}

fn release() -> Release {
    select(fixture().to_string().as_bytes(), "0.9.9")
        .unwrap()
        .unwrap()
}

#[test]
fn only_newer_stable_versions_for_this_platform() {
    assert_eq!(release().version, "0.10.0");
    for current in ["0.10.0", "0.10.1", "1.0.0"] {
        assert_eq!(select(fixture().to_string().as_bytes(), current), Ok(None));
    }
    for invalid in [
        "0.010.0",
        "0.10.0-rc.1",
        "0.10",
        "0.10.0.1",
        "+1.0.0",
        "../1.0.0",
        "1.0.0\n",
    ] {
        assert!(version(invalid).is_err(), "{invalid}");
    }
    assert_eq!(platform("macos", "aarch64"), Some(("macos-arm64", "dmg")));
    assert_eq!(platform("macos", "x86_64"), Some(("macos-x64", "dmg")));
    assert_eq!(platform("linux", "x86_64"), Some(("linux-x64", "deb")));
    assert_eq!(platform("windows", "x86_64"), Some(("windows-x64", "exe")));
    assert_eq!(platform("linux", "aarch64"), None);
}

#[test]
fn rejects_unpublished_malformed_ambiguous_or_foreign_assets() {
    for (field, value) in [
        ("/status", json!("withdrawn")),
        ("/channel", json!("beta")),
        ("/assets/0/platform", json!("other")),
        ("/assets/0/file/filename", json!("../bad.dmg")),
        ("/assets/0/file/id", json!("../../bad")),
        ("/assets/0/file/sha256", json!("a".repeat(63))),
        ("/assets/0/file/size", json!(0)),
        ("/assets/0/file/size", json!(MAX_SIZE + 1)),
        (
            "/assets/0/file/url",
            json!(
                release()
                    .url
                    .replace(CMS, "https://api.emotionstudio.dev.example")
            ),
        ),
        (
            "/assets/0/file/url",
            json!(format!("{}?name=bad", release().url)),
        ),
        (
            "/assets/0/file/url",
            json!(
                release()
                    .url
                    .replace(ID, "fb1bb80a-2f9f-43c1-9021-e66f8f884f51")
            ),
        ),
    ] {
        let mut feed = fixture();
        *feed.pointer_mut(field).unwrap() = value;
        assert!(
            select(feed.to_string().as_bytes(), "0.1.0").is_err(),
            "{field}"
        );
    }
    let mut feed = fixture();
    let other = feed["assets"][0].clone();
    feed["assets"].as_array_mut().unwrap().push(other);
    assert!(select(feed.to_string().as_bytes(), "0.1.0").is_err());
}

#[test]
fn corroboration_requires_a_single_matching_github_checksum() {
    let r = release();
    let line = format!("{}  {}\n", r.sha256, r.filename);
    assert!(matches_sums(&r, &line));
    assert!(!matches_sums(&r, &line.repeat(2)));
    assert!(!matches_sums(&r, &line.replace("0.10", "0.11")));
    assert!(!matches_sums(&r, &line.replace(&r.sha256, &"0".repeat(64))));
    assert!(!matches_sums(
        &r,
        &format!("{line}{}  {}\n", "0".repeat(64), r.filename)
    ));
}

const CDN: &str =
    "https://release-assets.githubusercontent.com/github-production-release-asset/test";
const SUMS: &str =
    "https://github.com/TuNa-eTech/emotion-studio/releases/download/v0.10.0/SHA256SUMS";

fn reply(status: u16, location: &str, data: impl Into<Vec<u8>>) -> Reply {
    Ok(ureq::http::Response::builder()
        .status(status)
        .header("location", location)
        .body(ureq::Body::builder().data(data))
        .unwrap())
}

fn simulate<'a>(r: &'a Release, payload: Option<&'a [u8]>) -> impl FnMut(&str, u64) -> Reply + 'a {
    move |url, _| match url {
        SUMS => reply(302, CDN, ""),
        CDN => reply(200, "", format!("{}  {}\n", r.sha256, r.filename)),
        _ => {
            assert_eq!(url, r.url);
            reply(
                200,
                "",
                payload.expect("should reuse the checked installer"),
            )
        }
    }
}

#[test]
fn restricts_redirects_and_rechecks_github_even_with_a_warm_cache() {
    let dir = tempfile::tempdir().unwrap();
    let r = release();
    let download =
        |response: &mut dyn FnMut(&str, u64) -> Reply| stage(&r, dir.path(), |_| true, response);
    assert!(
        download(&mut |url, seconds| if url == r.url {
            reply(302, CDN, DATA)
        } else {
            simulate(&r, None)(url, seconds)
        })
        .is_err()
    );
    fs::write(dir.path().join(&r.filename), DATA).unwrap();
    for target in [
        "http://release-assets.githubusercontent.com/github-production-release-asset/test",
        "https://release-assets.githubusercontent.com.example/github-production-release-asset/test",
        "https://elsewhere.test",
    ] {
        assert!(
            download(&mut |url, _| {
                assert_eq!(url, SUMS);
                reply(302, target, "")
            })
            .is_err()
        );
    }
    let mut count = 0;
    assert!(
        download(&mut |_, _| {
            count += 1;
            reply(302, CDN, "")
        })
        .is_err()
    );
    assert_eq!(count, 2);
    let oversized = format!("{}  {}\n{}", r.sha256, r.filename, "x".repeat(8192));
    assert!(download(&mut |_, _| reply(200, "", oversized.as_bytes())).is_err());
    assert!(download(&mut |_, _| reply(200, "", "wrong checksum")).is_err());
    assert!(download(&mut |_, _| Err(NETWORK)).is_err());
    assert!(
        stage(
            &r,
            dir.path(),
            |_| false,
            |_, _| panic!("cancel before sending")
        )
        .is_err()
    );
}

#[test]
fn only_complete_verified_downloads_replace_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let r = release();
    let path = dir.path().join(&r.filename);
    fs::write(&path, b"old").unwrap();
    for bad in [
        b"test installe".as_slice(),
        b"test installeX",
        b"test installer!",
    ] {
        assert!(stage(&r, dir.path(), |_| true, simulate(&r, Some(bad))).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old");
    }
    assert!(stage(&r, dir.path(), |n| n == 0, simulate(&r, Some(DATA))).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"old");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    let mut downloaded = 0;
    let got = stage(
        &r,
        dir.path(),
        |size| {
            downloaded = size;
            true
        },
        simulate(&r, Some(DATA)),
    )
    .unwrap();
    assert_eq!(got, path);
    assert_eq!(downloaded, r.size);
    verify(&r, &path).unwrap();
    assert_eq!(
        stage(&r, dir.path(), |_| true, simulate(&r, None)).unwrap(),
        path
    );
    fs::write(&path, b"test installeX").unwrap();
    assert!(verify(&r, &path).is_err());
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_installers() {
    let dir = tempfile::tempdir().unwrap();
    let r = release();
    let path = dir.path().join(&r.filename);
    let original = dir.path().join("original");
    fs::write(&original, DATA).unwrap();
    std::os::unix::fs::symlink(&original, &path).unwrap();
    assert!(verify(&r, &path).is_err());
    assert!(stage(&r, dir.path(), |_| true, simulate(&r, Some(DATA))).is_err());
    assert_eq!(fs::read(original).unwrap(), DATA);
}

#[test]
#[ignore = "downloads the current public installer to a temporary folder without opening it"]
fn public_update_matches_both_publishers() {
    let r = latest("0.0.0").unwrap().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let got = download(&r, dir.path(), |_| true).unwrap();
    verify(&r, &got).unwrap();
    eprintln!("Verified {} ({} bytes)", r.filename, r.size);
    assert_eq!(latest(&r.version), Ok(None));
}

#[test]
fn cleanup_only_removes_owned_obsolete_or_interrupted_files() {
    let root = tempfile::tempdir().unwrap();
    let (platform, ext) = platform(std::env::consts::OS, std::env::consts::ARCH).unwrap();
    let package = |v| {
        root.path()
            .join(format!("Emotion-Studio-{v}-{platform}.{ext}"))
    };
    let old = package("0.9.8");
    let current = package("0.10.0");
    let newer = package("0.11.0");
    let other = package("notes");
    let partial = root.path().join(".studio-partial-a1B2c3D4e5F6");
    let fresh = root.path().join(".studio-partial-aaaaaaaaaaaa");
    for file in [&old, &current, &newer, &other, &fresh] {
        fs::write(file, b"fixture").unwrap();
    }
    File::create(&partial)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    prune(root.path(), "0.10.0");
    assert!(!partial.exists() && !old.exists());
    assert!(fresh.exists() && current.exists() && newer.exists() && other.exists());
}
