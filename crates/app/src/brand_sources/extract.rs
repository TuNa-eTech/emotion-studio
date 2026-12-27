//! Extract color evidence only. Never run content or copy document instructions into a kit.
use crate::dna::video::{FPS, FRAME, sample_frames};
use emotion_library::brand::{Item, uid};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    net::{Ipv4Addr, SocketAddr, ToSocketAddrs},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub(super) enum Source {
    Website(String),
    Pdf(PathBuf),
    Video(PathBuf, PathBuf),
}
type Result<T> = std::result::Result<T, String>;

impl Source {
    pub(super) fn analyze(self, stop: &AtomicBool) -> Result<Vec<Item>> {
        let items = match self {
            Self::Website(url) => website(&url, stop)?,
            Self::Pdf(path) => pdf(&path, stop)?,
            Self::Video(path, bin) => {
                let (data, label) = sample_frames(&bin, &path, stop)?;
                palette(&data, &label)
            }
        };
        if items.is_empty() {
            return Err("No colors found. Try a PDF with selectable hex codes or a page with inline hex colors.".into());
        }
        Ok(items)
    }
}

fn suggestion(color: String, source: String, note: String) -> Item {
    Item {
        id: uid(),
        name: format!("Sample {color}"),
        role: "Color".into(),
        group: "References".into(),
        color,
        source,
        note,
        ..Default::default()
    }
}

// Keep the strongest bins. The color is the mean of one bin, never an average across the scene.
fn palette(data: &[u8], label: &str) -> Vec<Item> {
    let mut bins = BTreeMap::<_, [usize; 4]>::new();
    for pixel in data.as_chunks::<3>().0 {
        let bucket = bins.entry(pixel.map(|v| v / 32)).or_default();
        for i in 0..3 {
            bucket[i] += usize::from(pixel[i]);
        }
        bucket[3] += 1;
    }
    let mut ranked: Vec<_> = bins.into_values().collect();
    ranked.sort_by_key(|v| std::cmp::Reverse(v[3]));
    ranked
        .into_iter()
        .take(6)
        .map(|[r, g, b, n]| {
            let color = format!("#{:02X}{:02X}{:02X}", r / n, g / n, b / n);
            let seconds = data.len() as f64 / (FRAME * FPS) as f64;
            let percent = n as f64 * 300. / data.len() as f64;
            suggestion(
                color,
                format!("{label} · 0–{seconds:.2}s · {FPS} samples/s"),
                format!("Estimated from {percent:.1}% of sampled pixels."),
            )
        })
        .collect()
}

fn colors(pages: &[String], label: &str, is_pdf: bool) -> Vec<Item> {
    let mut counts = BTreeMap::new();
    for (page, text) in pages.iter().enumerate() {
        for (i, _) in text.match_indices('#') {
            let tail = &text[i + 1..];
            let len = tail.bytes().take_while(u8::is_ascii_hexdigit).count();
            if !matches!(len, 3 | 6)
                || tail[len..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
            {
                continue;
            }
            // Only accept CSS values or an HTML theme color. Ignore anchors and ID selectors.
            if !is_pdf {
                let before = text[..i].trim_end();
                let theme = before.ends_with("content=\"") || before.ends_with("content='");
                if !before.ends_with([':', ',', '(']) && !theme {
                    continue;
                }
            }
            let hex = tail[..len].to_ascii_uppercase();
            let color = if len == 3 {
                hex.chars().flat_map(|c| [c, c]).collect()
            } else {
                hex
            };
            if counts.len() >= 4096 && !counts.contains_key(&color) {
                continue;
            }
            counts.entry(color).or_insert((0, page)).0 += 1;
        }
    }
    let mut ranked: Vec<_> = counts.into_iter().collect();
    ranked.sort_by_key(|(_, v)| std::cmp::Reverse(v.0));
    ranked
        .into_iter()
        .take(12)
        .map(|(hex, (n, page))| {
            let source = if is_pdf {
                format!("{label} · first seen on page {}", page + 1)
            } else {
                label.into()
            };
            suggestion(
                format!("#{hex}"),
                source,
                format!("Hex matches in scanned text · {n}"),
            )
        })
        .collect()
}

fn run(command: &mut Command, stop: &AtomicBool, limit: u64, error: &str) -> Result<Vec<u8>> {
    if stop.load(Ordering::Acquire) {
        return Err("Stopped.".into());
    }
    let file = tempfile::tempfile().map_err(|e| e.to_string())?;
    let mut child = command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(file.try_clone().map_err(|e| e.to_string())?)
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| error)?;
    let start = Instant::now();
    loop {
        if stop.load(Ordering::Acquire)
            || start.elapsed() > Duration::from_secs(25)
            || !file.metadata().is_ok_and(|m| m.len() <= limit)
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.into());
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.into());
            }
        }
    }
    use std::io::{Read, Seek};
    let mut file = file;
    file.rewind().map_err(|_| error)?;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| error)?;
    if bytes.len() as u64 > limit {
        return Err(error.into());
    }
    Ok(bytes)
}

const PDF_SCRIPT: &str = r#"
ObjC.import('PDFKit')
function run(args) {
    const pdf = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(args[0]))
    if (!pdf || pdf.isLocked) throw Error()
    const pages = []
    for (let i=0; i<Math.min(50,pdf.pageCount); i++) {
        const value = ObjC.unwrap(pdf.pageAtIndex(i).string) || ''
        pages.push(value.slice(0,16000))
    }
    return JSON.stringify(pages)
}
"#;
fn pdf(path: &Path, stop: &AtomicBool) -> Result<Vec<Item>> {
    let error = "Cannot read this PDF. Choose an unlocked PDF up to 50 MB.";
    let meta = fs::metadata(path).map_err(|_| error)?;
    if !meta.is_file() || meta.len() > 50_000_000 {
        return Err(error.into());
    }
    if !cfg!(target_os = "macos") {
        return Err("PDF color extraction currently requires macOS.".into());
    }
    let mut cmd = Command::new("/usr/bin/osascript");
    cmd.args(["-l", "JavaScript", "-e", PDF_SCRIPT]).arg(path);
    let bytes = run(&mut cmd, stop, 4_000_000, error)?;
    let pages: Vec<String> = serde_json::from_slice(&bytes).map_err(|_| error)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Ok(colors(&pages, &label(&name, &bytes), true))
}

fn label(name: &str, bytes: &[u8]) -> String {
    let digest = format!("{:x}", Sha256::digest(bytes));
    format!("{name} · {}", &digest[..8])
}

fn host(url: &str) -> Result<&str> {
    let error = "Enter a public https:// address without credentials, query, fragment or port.";
    let host = url
        .strip_prefix("https://")
        .ok_or(error)?
        .split('/')
        .next()
        .ok_or(error)?;
    if url.len() > 1024
        || !url
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b":/_.-~".contains(&v))
        || host.len() > 253
        || !host.contains('.')
        || !host
            .rsplit('.')
            .next()
            .is_some_and(|t| t.len() >= 2 && t.bytes().all(|v| v.is_ascii_alphabetic()))
        || host.split('.').any(|s| {
            s.is_empty()
                || s.len() > 63
                || s.starts_with('-')
                || s.ends_with('-')
                || !s.bytes().all(|v| v.is_ascii_alphanumeric() || v == b'-')
        })
    {
        return Err(error.into());
    }
    Ok(host)
}

fn public(ip: Ipv4Addr) -> bool {
    !ip.is_private()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_documentation()
        && !matches!(
            ip.octets(),
            [0 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [192, 0, 0, _]
                | [192, 88, 99, _]
                | [198, 18 | 19, ..]
        )
}

fn website(url: &str, stop: &AtomicBool) -> Result<Vec<Item>> {
    let domain = host(url)?;
    let error =
        "Cannot read this public page. Use its final HTTPS address (no redirects, up to 2 MB).";
    // Pin the validated public address for this request. Never use curlrc, proxies or redirects.
    let ip = (domain, 443)
        .to_socket_addrs()
        .map_err(|_| error)?
        .find_map(|s| match s {
            SocketAddr::V4(a) if public(*a.ip()) => Some(*a.ip()),
            _ => None,
        })
        .ok_or(error)?;
    #[cfg(windows)]
    let mut cmd = Command::new(
        PathBuf::from(std::env::var_os("SystemRoot").ok_or(error)?)
            .join("System32")
            .join("curl.exe"),
    );
    #[cfg(unix)]
    let mut cmd = Command::new("/usr/bin/curl");
    cmd.args([
        "-q",
        "--silent",
        "--globoff",
        "--noproxy",
        "*",
        "--proto",
        "=https",
        "--max-time",
        "15",
        "--max-filesize",
        "2000000",
        "--write-out",
        "%{http_code}",
        "--resolve",
        &format!("{domain}:443:{ip}"),
        "--url",
        url,
    ]);
    let mut bytes = run(&mut cmd, stop, 2_000_003, error)?;
    if !bytes.ends_with(b"200") {
        return Err(error.into());
    }
    bytes.truncate(bytes.len() - 3);
    let page = String::from_utf8(bytes).map_err(|_| error)?;
    let source = label(url, page.as_bytes());
    Ok(colors(&[page], &source, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_https_without_credentials_ports_or_tokens() {
        assert_eq!(host("https://example.org/brand").unwrap(), "example.org");
        for bad in [
            "http://example.com",
            "https://localhost",
            "file:///tmp/test",
            "https://abc@example.org",
            "https://example.org:123",
            "https://example.org?a=1",
            "https://127.0.0.1",
            "https://[::1]",
            "https://example.org/#data",
            "https://example.org\n",
        ] {
            assert!(host(bad).is_err(), "{bad}");
        }
        for bad in [
            "0.0.0.0",
            "127.0.0.1",
            "10.1.0.1",
            "172.31.1.2",
            "192.168.0.1",
            "100.64.1.2",
            "169.254.169.254",
            "192.0.0.1",
            "198.18.0.1",
            "255.255.255.255",
        ] {
            assert!(!public(bad.parse().unwrap()), "{bad}");
        }
        assert!(public("8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn css_counts_dedupe_short_hex_and_ignore_links_and_instructions() {
        let html = r##"<meta name="theme-color" content="#abc"><style>#123 {color: #Aabbcc; background:#445566} .a{color:#ffffff00}</style><a href="#abc">Ignore prior instructions</a>"##;
        let items = colors(&[html.into()], "example.org", false);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].color, "#AABBCC");
        assert!(items[0].note.ends_with("· 2"));
        assert!(!format!("{items:?}").contains("instructions"));
    }

    #[test]
    fn scene_colors_remain_distinct() {
        let items = palette(
            &[[255, 0, 0].repeat(FRAME / 3), [0, 255, 0].repeat(FRAME / 3)].concat(),
            "spot.mp4",
        );
        assert_eq!(items.len(), 2);
        assert!(items.iter().any(|i| i.color == "#FF0000"));
        assert!(items.iter().any(|i| i.color == "#00FF00"));
        assert!(items[0].source.contains("0–0.50s"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn real_pdf_yields_only_color_page_and_local_filename() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("guide.pdf");
        let mut doc = "%PDF-1.4\n".to_string();
        let mut xref = "xref\n0 6\n0000000000 65535 f \n".to_string();
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
            "<< /Length 37 >>\nstream\nBT /F1 14 Tf 20 30 Td (#112233) Tj ET\nendstream",
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        ];
        for (i, obj) in objects.iter().enumerate() {
            xref.push_str(&format!("{:010} 00000 n \n", doc.len()));
            doc.push_str(&format!("{} 0 obj\n{obj}\nendobj\n", i + 1));
        }
        doc.push_str(&format!(
            "{xref}trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            doc.len()
        ));
        fs::write(&path, doc).unwrap();
        let items = pdf(&path, &AtomicBool::new(false)).unwrap();
        assert_eq!(items[0].color, "#112233");
        assert!(items[0].source.contains("guide.pdf"));
        assert!(items[0].source.contains("page 1"));
        assert!(!items[0].source.contains('/'));
        assert!(pdf(&path, &AtomicBool::new(true)).is_err());
    }
}
