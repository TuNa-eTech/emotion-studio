//! Public stable releases only. Never use account credentials or a configured AI server here.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const CMS: &str = "https://api.emotionstudio.dev";
const REPO: &str = "https://github.com/TuNa-eTech/emotion-studio/releases/download";
const MAX_SIZE: u64 = 256 * 1024 * 1024;
const NETWORK: &str = "Couldn’t reach the update service. Check your connection and try again.";
const INVALID: &str = "Couldn’t verify this update. Try again later.";
const STORAGE: &str = "Couldn’t save the update. Check available disk space.";
const CANCELLED: &str = "Update download cancelled.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Release {
    pub version: String,
    pub size: u64,
    pub filename: String,
    pub sha256: String,
    pub url: String,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    status: String,
    channel: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    platform: String,
    file: Installer,
}

#[derive(Deserialize)]
struct Installer {
    id: String,
    filename: String,
    size: u64,
    sha256: String,
    url: String,
}

fn platform(os: &str, arch: &str) -> Option<(&'static str, &'static str)> {
    match (os, arch) {
        ("macos", "aarch64") => Some(("macos-arm64", "dmg")),
        ("macos", "x86_64") => Some(("macos-x64", "dmg")),
        ("windows", "x86_64") => Some(("windows-x64", "exe")),
        ("linux", "x86_64") => Some(("linux-x64", "deb")),
        _ => None,
    }
}

// Mirror the stable tag grammar in .github/release/plan.py.
fn version(s: &str) -> Result<[u128; 3], &'static str> {
    if s.len() > 40 {
        return Err(INVALID);
    }
    let mut parts = s.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let part = parts.next().ok_or(INVALID)?;
        if (part.starts_with('0') && part.len() > 1) || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(INVALID);
        }
        *n = part.parse().map_err(|_| INVALID)?;
    }
    if parts.next().is_some() {
        return Err(INVALID);
    }
    Ok(numbers)
}

fn select(bytes: &[u8], current: &str) -> Result<Option<Release>, String> {
    let feed: Manifest = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if feed.channel != "stable" || feed.status != "published" {
        return Err(INVALID.into());
    }
    if version(&feed.version)? <= version(current)? {
        return Ok(None);
    }
    let (target, ext) = platform(std::env::consts::OS, std::env::consts::ARCH)
        .ok_or("Automatic updates aren’t available for this device.")?;
    let mut matches = feed.assets.into_iter().filter(|a| a.platform == target);
    let file = matches.next().ok_or(INVALID)?.file;
    let id = uuid::Uuid::parse_str(&file.id).map_err(|_| INVALID)?;
    let filename = format!("Emotion-Studio-{}-{target}.{ext}", feed.version);
    let url = format!("{CMS}/files/{id}/{filename}");
    if matches.next().is_some()
        || file.id != id.to_string()
        || file.filename != filename
        || file.url != url
        || !(1..=MAX_SIZE).contains(&file.size)
        || file.sha256.len() != 64
        || !file
            .sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(INVALID.into());
    }
    Ok(Some(Release {
        version: feed.version,
        filename,
        url,
        size: file.size,
        sha256: file.sha256,
    }))
}

type Response = ureq::http::Response<ureq::Body>;
type Reply = Result<Response, &'static str>;

fn get(url: &str, seconds: u64) -> Reply {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_per_read(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .into();
    agent.get(url).call().map_err(|_| NETWORK)
}

fn body(response: Response) -> Result<ureq::Body, &'static str> {
    if response.status() != 200 {
        return Err(INVALID);
    }
    Ok(response.into_body())
}

pub(super) fn latest(current: &str) -> Result<Option<Release>, String> {
    let url = format!("{CMS}/v1/apps/emotion-studio/releases/latest");
    let bytes = body(get(&url, 20)?)?
        .into_with_config()
        .limit(128 * 1024)
        .read_to_vec()
        .map_err(|_| INVALID)?;
    select(&bytes, current)
}

// The CMS cannot authorize an installer on its own. The tagged SHA256SUMS file comes
// independently from the public repository, with one hop to GitHub's asset CDN.
fn corroborate(
    release: &Release,
    request: &mut impl FnMut(&str, u64) -> Reply,
) -> Result<(), String> {
    let url = format!("{REPO}/v{}/SHA256SUMS", release.version);
    let mut response = request(&url, 20)?;
    if response.status() == 302 {
        let location = response
            .headers()
            .get("location")
            .and_then(|h| h.to_str().ok())
            .ok_or(INVALID)?;
        if !location.starts_with(
            "https://release-assets.githubusercontent.com/github-production-release-asset/",
        ) {
            return Err(INVALID.into());
        }
        response = request(location, 20)?;
    }
    let sums = body(response)?
        .into_with_config()
        .limit(8192)
        .read_to_string()
        .map_err(|_| INVALID)?;
    if !matches_sums(release, &sums) {
        return Err(INVALID.into());
    }
    Ok(())
}

fn matches_sums(release: &Release, sums: &str) -> bool {
    let mut entries = sums
        .lines()
        .filter_map(|line| line.split_once("  "))
        .filter(|(_, filename)| *filename == release.filename);
    entries
        .next()
        .is_some_and(|(hash, _)| hash == release.sha256)
        && entries.next().is_none()
}

const PARTIAL: &str = ".studio-partial-";

/// Normal cancellation drops the temp file. A process exit mid-transfer does not.
/// Never follow links, recurse, or remove an active transfer from another window.
pub(super) fn prune(dir: &Path, keep: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let Some((target, ext)) = platform(std::env::consts::OS, std::env::consts::ARCH) else {
        return;
    };
    let suffix = format!("-{target}.{ext}");
    let Ok(keep) = version(keep) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let old = name
            .strip_prefix("Emotion-Studio-")
            .and_then(|s| s.strip_suffix(&suffix))
            .is_some_and(|v| version(v).is_ok_and(|v| v < keep));
        let abandoned = name
            .strip_prefix(PARTIAL)
            .is_some_and(|s| s.len() == 12 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age >= Duration::from_secs(86_400));
        if old || abandoned {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub(super) fn download(
    release: &Release,
    dir: &Path,
    progress: impl FnMut(u64) -> bool,
) -> Result<PathBuf, String> {
    stage(release, dir, progress, get)
}

fn stage(
    release: &Release,
    dir: &Path,
    mut progress: impl FnMut(u64) -> bool,
    mut request: impl FnMut(&str, u64) -> Reply,
) -> Result<PathBuf, String> {
    if !progress(0) {
        return Err(CANCELLED.into());
    }
    corroborate(release, &mut request)?;
    if !progress(0) {
        return Err(CANCELLED.into());
    }
    let path = dir.join(&release.filename);
    if let Ok(existing) = fs::symlink_metadata(&path) {
        if !existing.is_file() {
            return Err(STORAGE.into());
        }
        if verify(release, &path).is_ok() {
            return progress(release.size)
                .then_some(path)
                .ok_or_else(|| CANCELLED.into());
        }
    }
    let mut temp = tempfile::Builder::new()
        .prefix(PARTIAL)
        .rand_bytes(12)
        .tempfile_in(dir)
        .map_err(|_| STORAGE)?;
    let installer = body(request(&release.url, 900)?)?;
    checked_copy(release, installer.into_reader(), &mut temp, &mut progress)?;
    temp.as_file().sync_all().map_err(|_| STORAGE)?;
    if !progress(release.size) {
        return Err(CANCELLED.into());
    }
    temp.persist(&path).map_err(|_| STORAGE)?;
    Ok(path)
}

pub(super) fn verify(release: &Release, path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|_| INVALID)?;
    if !meta.is_file() || meta.len() != release.size {
        return Err(INVALID.into());
    }
    let input = File::open(path).map_err(|_| INVALID)?;
    checked_copy(release, input, io::sink(), |_| true)
}

fn checked_copy(
    release: &Release,
    mut input: impl Read,
    mut output: impl Write,
    mut progress: impl FnMut(u64) -> bool,
) -> Result<(), String> {
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    let mut total = 0;
    loop {
        let n = input.read(&mut buf).map_err(|_| NETWORK)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > release.size {
            return Err(INVALID.into());
        }
        hash.update(&buf[..n]);
        output.write_all(&buf[..n]).map_err(|_| STORAGE)?;
        if total < release.size && !progress(total) {
            return Err(CANCELLED.into());
        }
    }
    if total != release.size || format!("{:x}", hash.finalize()) != release.sha256 {
        return Err(INVALID.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
