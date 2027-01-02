//! Loopback only. Exercises the real JSON reader and HTTP methods without
//! a saved sign-in, provider, checkout, external network or customer file.
use super::{Server, Token, cloud::Session};
use base64::Engine;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    time::Duration,
};

mod agent;

fn chat_images(mode: &str) -> bool {
    matches!(
        mode,
        "emotion-images"
            | "emotion-servicecheck"
            | "emotion-pricechange"
            | "emotion-montage"
            | "emotion-background"
            | "emotion-canceled"
    )
}
const IMAGE: &str = "00000000-0000-4000-a000-000000000020";
const CHECKOUT: &str = "00000000-0000-4000-a000-000000000030";
const APP: &str = "/v1/me/apps/emotion-studio";
fn fixture() -> Value {
    serde_json::from_str(include_str!("studio.json")).unwrap()
}
fn silence() -> Vec<u8> {
    let mut wav = b"RIFF".to_vec();
    wav.extend(16036u32.to_le_bytes());
    wav.extend(b"WAVEfmt ");
    for word in [16u32, 0x00010001, 8000, 16000, 0x00100002] {
        wav.extend(word.to_le_bytes());
    }
    wav.extend(b"data");
    wav.extend(16000u32.to_le_bytes());
    wav.resize(16044, 0);
    wav
}
fn png() -> Vec<u8> {
    let x: Value = serde_json::from_str(include_str!("media.json")).unwrap();
    base64::engine::general_purpose::STANDARD
        .decode(x["data"][0]["b64_json"].as_str().unwrap())
        .unwrap()
}

#[derive(Default)]
pub(super) struct Log {
    opens: Vec<String>,
    #[cfg(test)]
    features: Vec<String>,
    #[cfg(test)]
    writing: Vec<Value>,
    calls: usize,
    #[cfg(test)]
    call_keys: Vec<String>,
    finishes: usize,
    closed: bool,
    video: Vec<u8>,
    submissions: Vec<Value>,
    attempts: usize,
    quotes: Vec<Value>,
    uploads: Vec<u8>,
    upload_count: usize,
    gets: usize,
    downloads: usize,
    checks: usize,
    checkout: Vec<Value>,
    lookups: Vec<String>,
    capability: String,
}
struct Mock {
    origin: String,
    log: Arc<Mutex<Log>>,
}
impl Mock {
    fn start(mode: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Log::default()));
        let mock = Self {
            origin: origin.clone(),
            log: log.clone(),
        };
        listener.set_nonblocking(true).unwrap();
        std::thread::spawn(move || {
            while Arc::strong_count(&log) > 1 {
                if let Ok((mut stream, _)) = listener.accept() {
                    stream.set_nonblocking(false).unwrap();
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                    if let Ok((method, route, body)) = read(&stream) {
                        let mut seen = log.lock().unwrap();
                        let response = answer(&origin, mode, &method, &route, &body, &mut seen);
                        drop(seen);
                        if let Some((status, mime, bytes)) = response {
                            if mime == "text/event-stream" && mode == "emotion-no-headers" {
                                std::thread::spawn(move || {
                                    std::thread::sleep(Duration::from_secs(3));
                                    drop(stream)
                                });
                                continue;
                            }
                            if mime == "text/event-stream"
                                && matches!(mode, "emotion-comments" | "emotion-silent")
                            {
                                let log = log.clone();
                                std::thread::spawn(move || {
                                    let _ = write!(
                                        stream,
                                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
                                    );
                                    for _ in 0..400 {
                                        if mode == "emotion-comments"
                                            && stream.write_all(b": keepalive\n\n").is_err()
                                        {
                                            log.lock().unwrap().closed = true;
                                            break;
                                        }
                                        std::thread::sleep(Duration::from_millis(100));
                                    }
                                });
                                continue;
                            }
                            let _ = write!(
                                stream,
                                "HTTP/1.1 {status} Reply\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                bytes.len()
                            );
                            if mime == "text/event-stream" {
                                for part in bytes.chunks(17) {
                                    let _ = stream.write_all(part);
                                    std::thread::sleep(Duration::from_millis(1));
                                }
                            } else {
                                let _ = stream.write_all(&bytes);
                            }
                        }
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(3));
                }
            }
        });
        mock
    }
    fn session(&self) -> Arc<Session> {
        let mut s = Session::verify(
            Server::new(&self.origin),
            Token::new(String::new()),
            "editor@example.invalid",
        )
        .unwrap();
        Arc::get_mut(&mut s).unwrap().sandbox = Some(tempfile::tempdir().unwrap());
        s
    }
}
type Response = (u16, &'static str, Vec<u8>);
fn answer(
    origin: &str,
    mode: &str,
    method: &str,
    path: &str,
    body: &[u8],
    seen: &mut Log,
) -> Option<Response> {
    let data = serde_json::from_slice::<Value>(body).unwrap_or_default();
    let fx = fixture();
    let json =
        |code, body: Value| Some((code, "application/json", serde_json::to_vec(&body).unwrap()));
    if path == "/v1/me" {
        return json(
            200,
            json!({"id":if mode=="switch"{"other"}else{"editor"},"email":"editor@example.invalid"}),
        );
    }
    let route = path.strip_prefix(APP)?;
    if route.starts_with("/agent/") {
        return agent::answer(mode, method, route, data, seen);
    }
    if mode == "legacy" && route.starts_with("/ai/") {
        return json(404, json!({}));
    }
    let mut job = fx["job"].clone();
    let images = chat_images(mode);
    let review = matches!(mode, "review" | "emotion-servicecheck");
    let second = images && seen.submissions.len() == 2;
    let job_id = if second { CHECKOUT } else { IMAGE };
    if second {
        job["id"] = job_id.into();
    }
    let part_size = if matches!(mode, "video" | "asset_expired") {
        65536
    } else {
        24
    };
    let completes_at = match mode {
        "long" => 8,
        "slow" | "video" => 20,
        _ => 1,
    };
    let held = !seen.submissions.is_empty();
    let settled = held && seen.gets >= completes_at && !review;
    let release = if settled && mode == "failed" {
        240000
    } else {
        0
    };
    let balance = if images {
        960000 - (seen.submissions.len() as i32 * 320000)
    } else if mode == "billing_free" {
        0
    } else if held {
        release
    } else if mode == "short" {
        200000
    } else {
        320000
    };
    match (method, route) {
        ("GET", "/ai/access") if mode == "billing_free" => json(
            200,
            json!({
                "plan":"free", "enabled":false, "availableCredits":0, "periodCredits":0,
                "topUpCredits":0, "lockedCredits":0, "heldCredits":0, "periodEnd":null, "quotas":[]
            }),
        ),
        ("GET", "/ai/access") => {
            let mut access = fx["access"].clone();
            if mode != "short" {
                access["availableCredits"] = 320000.into();
                access["periodCredits"] = 240000.into();
            }
            if held {
                access["availableCredits"] = balance.into();
                access["periodCredits"] = release.into();
                access["topUpCredits"] = 0.into();
                access["heldCredits"] = if settled { 0 } else { 320000 }.into();
            }
            if images {
                access["availableCredits"] = balance.into();
                access["periodCredits"] = balance.into();
                access["topUpCredits"] = 0.into();
            }
            if mode == "emotion-low" {
                access["availableCredits"] = 1200.into();
            }
            if mode == "emotion-spent" {
                access["plan"] = "trial".into();
            }
            if mode == "manual" {
                access["plan"] = "free".into();
                access["periodCredits"] = 0.into();
                access["periodEnd"] = Value::Null;
                access["topUpCredits"] = 0.into();
                access["manualCredits"] = balance.into();
                access["hasPolarCredits"] = false.into();
                access["enabled"] = (balance > 0).into();
            }
            if mode == "free" {
                access["plan"] = "free".into();
                access["enabled"] = false.into();
            }
            if mode == "trial" {
                access["plan"] = "trial".into();
                access["quotas"] = json!([{"kind":"video","used":1,"held":0,"limit":1,"resetsAt":"2027-02-01T00:00:00Z"}]);
            }
            json(200, access)
        }
        ("GET", "/ai/catalog") => {
            let item = |name: &str, video: bool| {
                let roles = match name {
                    "image.generate.v1" => vec!["reference"],
                    "image.edit.v1" => vec!["reference", "source"],
                    "video.generate.v1" => vec!["first", "last", "reference", "video_reference"],
                    _ => vec!["source", "reference", "video_reference"],
                };
                json!({"capability":name,"quality":"High","isDefault":true,"aspectRatios":["16:9","9:16"],
                    "resolutions":["720p","1080p"],"durationsMs":if video{vec![5000,10000]}else{vec![]},
                    "maxReferences":4,"roles":roles,"maxCount":if images {1} else {4},"allowAudio":video})
            };
            let mut items = vec![
                item("video.generate.v1", true),
                item("video.edit.v1", true),
                item("video.extend.v1", true),
                item("image.generate.v1", false),
                item("image.edit.v1", false),
            ];
            if matches!(
                mode,
                "speech" | "speech-lost" | "speech-busy" | "emotion-speech" | "manual"
            ) {
                items.push(json!({"capability":"speech.generate.v1","quality":"Standard","isDefault":true,
                    "aspectRatios":[],"resolutions":[],"durationsMs":[],"maxReferences":0,"roles":[],"maxCount":1,"allowAudio":false}));
            }
            json(200, json!({"items":items}))
        }
        ("GET", "/billing/offers?providers=polar,dodo") => json(
            200,
            json!({
                "enabled": matches!(mode, "billing_free" | "billing_pro" | "manual"),
                "provider": "dodo", "providerName": "Dodo Payments",
                "currency": "usd", "proPriceCents": 999, "proCredits": 2800000,
                "minTopUpUsd": 5, "maxTopUpUsd": 100, "creditsPerUsd": 200000
            }),
        ),
        ("GET", "/credits") => json(200, json!({"balance":balance})),
        ("GET", "/credits/entries?limit=20") if mode == "billing_free" => json(200, json!([])),
        ("GET", "/credits/entries?limit=20") if mode == "billing_pro" => json(
            200,
            json!([
                {"id":CHECKOUT,"kind":"grant","source":"topup","amount":80000,"createdAt":"2026-12-26T00:00:01Z"},
                {"id":IMAGE,"kind":"grant","source":"pro","amount":240000,"createdAt":"2026-12-26T00:00:00Z"}
            ]),
        ),
        ("GET", "/credits/entries?limit=20") => {
            let mut entries = vec![
                json!({"id":IMAGE,"kind":"grant","source":if mode=="manual"{"manual"}else{"pro"},"amount":if mode=="short"{200000}else{320000},"createdAt":"2026-12-26T00:00:00Z","extra":1}),
            ];
            if held {
                entries.insert(0,json!({"id":CHECKOUT,"jobId":IMAGE,"kind":"hold","amount":-320000,"createdAt":"2026-12-26T00:00:01Z"}));
            }
            if settled {
                entries.insert(0,json!({"id":"00000000-0000-4000-a000-000000000040","jobId":IMAGE,"kind":"settle","amount":release,"createdAt":"2026-12-26T00:00:02Z"}));
            }
            json(200, entries.into())
        }
        ("POST", "/billing/checkouts?providers=polar,dodo") => {
            seen.checkout.push(data);
            if mode.starts_with("before_") && seen.checkout.len() == 1 {
                return None;
            }
            if seen.checkout.len() == 2 {
                match mode {
                    "before_403" => return json(403, fx["errors"][0].clone()),
                    "before_422" => return json(422, json!({"error":{"code":"invalid_state"}})),
                    "before_busy" => return json(409, json!({"error":{"code":"conflict"}})),
                    _ => {}
                }
            }
            if mode == "declined" {
                return json(403, fx["errors"][0].clone());
            }
            if mode == "missing_checkout" && seen.checkout.len() == 1 {
                return None;
            }
            json(
                200,
                json!({"id":CHECKOUT,"provider":"dodo","url":"https://test.checkout.dodopayments.com/session/x"}),
            )
        }
        ("GET", p) if p == format!("/billing/checkouts/{CHECKOUT}") => {
            seen.checks += 1;
            json(
                200,
                json!({"id":CHECKOUT,"status":if seen.checks==1{"processing"}else{"paid"}}),
            )
        }
        ("POST", "/ai/quotes") => {
            seen.quotes.push(data.clone());
            if mode.starts_with("asset_")
                && !mode.starts_with("asset_post_")
                && seen.attempts > 0
                && data["request"]["input"]["assets"][0]["assetId"] == IMAGE
            {
                if mode == "asset_late" {
                    seen.capability = "image.edit.v1".into();
                    seen.submissions.push(data);
                }
                if mode == "asset_transient" {
                    return None;
                }
                if mode == "asset_untyped" {
                    return json(422, json!({"message":"invalid_asset"}));
                }
                return json(422, json!({"error":{"code":"invalid_asset"}}));
            }
            if data["request"]["capability"] == "video.generate.v1"
                && data["request"]["input"]["durationMs"].is_null()
            {
                return json(422, json!({"error":{"code":"unsupported_options"}}));
            }
            match mode {
                "short" => return json(402, fx["errors"][2].clone()),
                "trial" => return json(429, fx["errors"][1].clone()),
                "free" => return json(403, fx["errors"][0].clone()),
                "expired" => return json(401, json!({})),
                _ => {}
            }
            let mut quote = fx["quote"].clone();
            if data["request"]["capability"] == "speech.generate.v1" {
                if !matches!(
                    mode,
                    "speech" | "speech-lost" | "speech-busy" | "emotion-speech" | "manual"
                ) || data.get("plannedAssets").is_some()
                {
                    return json(422, json!({"error":{"code":"unsupported_options"}}));
                }
                quote["quality"] = "Standard".into();
            }
            quote["preflight"] = (data["preflight"] == true).into();
            if (mode == "emotion-pricechange" && !seen.submissions.is_empty())
                || (mode == "asset_price" && seen.attempts > 0 && data["requestKey"].is_string())
                || (mode == "increase" && quote["preflight"] == false)
                || (mode == "absent_changed" && seen.attempts > 0)
            {
                quote["requiredCredits"] = 350000.into();
                quote["availableCredits"] = 400000.into();
            }
            json(200, quote)
        }
        ("POST", "/ai/uploads") => {
            seen.upload_count += 1;
            seen.uploads.clear();
            json(200, json!({"id":IMAGE,"partSize":part_size}))
        }
        ("PUT", p) if p.starts_with("/ai/uploads/") => {
            let part = seen.uploads.len() / part_size + 1;
            if p != format!("/ai/uploads/{IMAGE}/parts/{part}") {
                return json(400, json!({}));
            }
            seen.uploads.extend(body);
            json(200, json!({"part":part}))
        }
        ("POST", p) if p == format!("/ai/uploads/{IMAGE}/complete") => json(
            200,
            json!({"assetId":if seen.upload_count==1{IMAGE}else{"00000000-0000-4000-a000-000000000041"},"mimeType":if mode=="video"{"video/mp4"}else{"image/png"},"sizeBytes":seen.uploads.len()}),
        ),
        ("POST", "/ai/jobs") => {
            seen.attempts += 1;
            if mode == "speech-busy" || mode == "speech-lost" && seen.attempts == 1 {
                return json(503, json!({"error":{"code":"service_paused"}}));
            }
            if images && seen.attempts == 2 {
                job["id"] = CHECKOUT.into();
            }
            if (mode.starts_with("asset_")
                || matches!(mode, "absent" | "absent_changed" | "untyped" | "late"))
                && seen.attempts == 1
            {
                return None;
            }
            seen.capability = data["request"]["capability"].as_str()?.into();
            if mode == "asset_post_untyped" {
                return json(422, json!({"message":"invalid_asset"}));
            }
            if mode == "asset_post_late" || mode == "asset_post_expired" {
                if mode == "asset_post_late" {
                    seen.submissions.push(data);
                }
                return json(422, json!({"error":{"code":"invalid_asset"}}));
            }
            seen.submissions.push(data);
            if matches!(mode, "lost" | "video" | "long" | "speech-lost")
                || (images && seen.attempts == 2)
            {
                return None;
            }
            job["status"] = "queued".into();
            job["capability"] = seen.capability.clone().into();
            json(202, job)
        }
        ("GET", p) if p.starts_with("/ai/jobs?") || p == format!("/ai/jobs/{job_id}") => {
            if let Some(key) = p.strip_prefix("/ai/jobs?requestKey=") {
                seen.lookups.push(key.into());
                if mode == "asset_lost_lookup" && seen.lookups.len() == 3 {
                    return None;
                }
                if !seen.submissions.iter().any(|s| s["requestKey"] == key) {
                    return json(
                        404,
                        if mode == "untyped" {
                            json!({})
                        } else {
                            json!({"error":{"code":"not_found"}})
                        },
                    );
                }
            }
            seen.gets += 1;
            job["capability"] = seen.capability.clone().into();
            if review {
                return json(200, job);
            }
            if mode == "failed" {
                job["status"] = "failed".into();
                job["chargedCredits"] = 80000.into();
                return json(200, job);
            }
            if seen.gets < completes_at {
                job["status"] = "running".into();
                return json(200, job);
            }
            let url = format!("{origin}{APP}/ai/jobs/{job_id}/result");
            job["resultUrl"] = url.clone().into();
            job["status"] = "succeeded".into();
            job["chargedCredits"] = 320000.into();
            if seen.capability == "speech.generate.v1" {
                job["outputs"] = json!([{"index":0,"kind":"audio","mimeType":"audio/wav","resultUrl":format!("{url}?index=0")}]);
                return json(200, job);
            }
            if mode == "long" {
                job["outputs"] = json!([{"index":0,"kind":"video","mimeType":"video/mp4","resultUrl":format!("{url}?index=0")}]);
                return json(200, job);
            }
            if mode == "video" {
                job["outputs"] = json!([{"index":0,"kind":"video","mimeType":"video/mp4","resultUrl":format!("{url}?index=0"),"extensionMode":"full","sourceDurationMs":4000}]);
                return json(200, job);
            }
            let outputs = if mode == "multiple" { 2 } else { 1 };
            job["outputs"]=Value::Array((0..outputs).map(|i|json!({"index":i,"kind":"image","mimeType":"image/png","resultUrl":if mode=="foreign"{"https://example.invalid/result".into()}else{format!("{url}?index={i}")}})).collect());
            json(200, job)
        }
        ("GET", p) if p.starts_with(&format!("/ai/jobs/{job_id}/result?index=")) => {
            seen.downloads += 1;
            if matches!(mode, "video" | "long") {
                return Some((200, "video/mp4", seen.video.clone()));
            }
            if seen.capability == "speech.generate.v1" {
                return Some((200, "audio/wav", silence()));
            }
            let mut bytes = png();
            if mode == "broken" && seen.downloads == 1 {
                bytes.truncate(6);
            }
            if p.ends_with("=1") || second {
                bytes = tiny_skia::Pixmap::new(3, 3).unwrap().encode_png().unwrap();
            }
            Some((200, "image/png", bytes))
        }
        _ => json(404, json!({})),
    }
}

fn read(stream: &TcpStream) -> std::io::Result<(String, String, Vec<u8>)> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut first = line.split_whitespace();
    let method = first.next().unwrap_or_default().to_owned();
    let route = first.next().unwrap_or_default().to_owned();
    let mut length = 0;
    let mut chunked = false;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(size) = lower.strip_prefix("content-length:") {
            length = size.trim().parse::<usize>().unwrap_or_default();
        }
        if lower.starts_with("transfer-encoding:") {
            chunked = true;
        }
    }
    let mut body = vec![];
    loop {
        if chunked {
            line.clear();
            reader.read_line(&mut line)?;
            length = usize::from_str_radix(line.trim(), 16).unwrap_or_default();
        }
        if length == 0 || length > 1024 * 1024 || body.len() > 1024 * 1024 {
            break;
        }
        let offset = body.len();
        body.resize(offset + length, 0);
        reader.read_exact(&mut body[offset..])?;
        if !chunked {
            break;
        }
        reader.read_exact(&mut [0; 2])?;
    }
    Ok((method, route, body))
}

fn make_video(path: &std::path::Path, color: &str, seconds: u32) {
    assert!(
        std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("color={color}:s=320x180:r=30:d={seconds}"),
                "-c:v",
                "h264_videotoolbox"
            ])
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
}
#[cfg(debug_assertions)]
pub(super) fn preview() -> Option<super::Account> {
    let mode = match std::env::var("EMOTION_STUDIO_AI_FIXTURE").ok()?.as_str() {
        "emotion-cut" => "emotion-cut",
        "emotion-restart" => "emotion-restart",
        "emotion-ability" => "emotion-ability",
        "emotion-review" => "emotion-review",
        "emotion-images" => "emotion-images",
        "emotion-servicecheck" => "emotion-servicecheck",
        "emotion-ready" => "emotion-ready",
        "emotion-length" => "emotion-length",
        "emotion-free" => "emotion-free",
        "emotion-low" => "emotion-low",
        "emotion-spent" => "emotion-spent",
        "emotion-question" => "emotion-question",
        "emotion-choices" => "emotion-choices",
        "emotion-offline" => "emotion-offline",
        "emotion-lost" => "emotion-lost",
        "emotion-paused" => "emotion-paused",
        "emotion-disabled" => "emotion-disabled",
        "short" => "short",
        "failed" => "failed",
        "absent" => "absent",
        "asset_expired" => "asset_expired",
        "speech" => "speech",
        "manual" => "manual",
        "trial" => "trial",
        "pro" => "pro",
        "billing_free" => "billing_free",
        "billing_pro" => "billing_pro",
        "lost" => "lost",
        "long" => "long",
        _ => return None,
    };
    let server = Mock::start(mode);
    if mode == "long" {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("result.mp4");
        make_video(&path, "blue", 5);
        server.log.lock().unwrap().video = std::fs::read(path).unwrap();
    }
    let mut account = fixture_account(&server);
    // The private server shuts down with the temporary session.
    let session = account.wallet.session.as_mut().unwrap();
    if matches!(mode, "emotion-cut" | "emotion-restart") {
        Arc::get_mut(session).unwrap().scope = "restart-simulator".into();
    }
    Arc::get_mut(session).unwrap().simulator = Some(server.log);
    Some(account)
}

#[cfg(test)]
pub(super) fn billing_fixture() -> (super::Account, impl Fn() -> Vec<Value>) {
    let server = Mock::start("billing_pro");
    let account = fixture_account(&server);
    (account, move || server.log.lock().unwrap().checkout.clone())
}

fn fixture_account(server: &Mock) -> super::Account {
    let session = server.session();
    let mut account = super::Account {
        state: super::State::In {
            email: "editor@example.invalid".into(),
        },
        ..Default::default()
    };
    let w = &mut account.wallet;
    w.access = Some(session.get("ai/access").unwrap());
    w.catalog = session.get("ai/catalog").unwrap();
    w.set_offers(session.get("billing/offers?providers=polar,dodo").ok());
    w.history = session.get("credits/entries?limit=20").unwrap();
    w.email = Some("editor@example.invalid".into());
    w.session = Some(session);
    account
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        account::{
            cloud::{Job, Quote, problem},
            wallet::{Access, Entry, storage},
        },
        ai::{
            delivery::register,
            inputs::{Input, Source},
            jobs::{Context, Phase, Record, estimate},
        },
        importer,
        projects::trust_key,
    };
    use emotion_ai_core::visual::{Catalog, Intent, Role};
    use emotion_library::Library;
    use emotion_project::{History, Project};

    fn context(mode: &'static str) -> (Mock, Context, Intent) {
        let mock = Mock::start(mode);
        let api = mock.session();
        let root = storage(&api).unwrap();
        let library = Library::open(root.join("library")).unwrap();
        let doc = Arc::new(Project::demo());
        let project = library.create(&doc).unwrap();
        let files = Arc::new(library.files(&project));
        let owner = trust_key(&library, &project).unwrap();
        let intent =
            serde_json::from_value(json!({"capability":"image.generate.v1","prompt":"A sunrise"}))
                .unwrap();
        (
            mock,
            Context {
                api,
                root: root.join("jobs"),
                owner,
                project,
                library,
                doc,
                files,
            },
            intent,
        )
    }
    fn pin(ctx: &mut Context) -> Input {
        let path = ctx.library.root().join("input.png");
        std::fs::write(&path, png()).unwrap();
        let asset = importer::import(&ctx.library, &ctx.project, ctx.doc.fps, &path, None).unwrap();
        let source = Source::Media(asset.id.clone());
        Arc::make_mut(&mut ctx.doc).assets.push(asset);
        Input {
            name: "Sky".into(),
            sound: false,
            preview: false,
            role: Role::Reference,
            video: false,
            source,
        }
    }
    #[test]
    fn shared_studio_contract_and_legacy_history() {
        let fx = fixture();
        let a: Access = serde_json::from_value(fx["access"].clone()).unwrap();
        assert_eq!(a.available_credits, 200000);
        let catalog: Catalog = serde_json::from_value(fx["catalog"].clone()).unwrap();
        assert_eq!(catalog.items[0].roles, vec![Role::First]);
        let quote: Quote = serde_json::from_value(fx["quote"].clone()).unwrap();
        assert_eq!(quote.refund_percent, 75);
        let review: Job = serde_json::from_value(fx["job"].clone()).unwrap();
        assert_eq!(review.status, "needs_review");
        assert_eq!(fx["checkout"]["status"], "pending");
        assert!(problem(409, fx["errors"][3].to_string().as_bytes()).contains("expired"));
        assert_eq!(
            serde_json::from_str::<emotion_ai_core::Task>(r#""image.generate.v1""#).unwrap(),
            emotion_ai_core::Task::Image
        );
        assert!(!emotion_ai_core::Task::ALL.contains(&emotion_ai_core::Task::Image));
        assert!(problem(402, fx["errors"][2].to_string().as_bytes()).contains("120,000"));
        assert!(problem(429, fx["errors"][1].to_string().as_bytes()).contains("2027-02-01"));
        assert!(problem(429, b"{}").contains("Too many"));
        let (server, ctx, _) = context("legacy");
        assert!(
            ctx.api
                .get::<Access>("ai/access")
                .unwrap_err()
                .contains("Personal tools")
        );
        assert_eq!(
            ctx.api
                .get::<Vec<Entry>>("credits/entries?limit=20")
                .unwrap()
                .len(),
            1
        );
        assert_eq!(ctx.api.get::<Value>("credits").unwrap()["balance"], 320000);
        assert!(server.log.lock().unwrap().submissions.is_empty());
    }
    #[test]
    fn scoped_sessions_deny_foreign_links_accounts_and_cancellation() {
        let (_server, ctx, _) = context("pro");
        let other = Mock::start("switch");
        let session = other.session();
        assert_ne!(ctx.api.scope, session.scope);
        let path = format!("{APP}/ai/jobs/{IMAGE}/result");
        for url in [
            format!("{}{path}", other.origin),
            format!("{}{path}?index=1", _server.origin),
            format!("{}@example.invalid/{path}", _server.origin),
            format!("{}{path}/../../me", _server.origin),
            format!(
                "{}{}",
                _server.origin,
                path.replace("emotion-studio", "another-app")
            ),
        ] {
            assert!(ctx.api.verify_result(IMAGE, 0, &url).is_err());
        }
        assert!(
            Session::verify(
                Server::new(&other.origin),
                Token::new(String::new()),
                "someone@example.invalid"
            )
            .is_err()
        );
        ctx.api.cancel();
        assert!(ctx.api.get::<Access>("ai/access").is_err());
        assert_eq!(other.log.lock().unwrap().downloads, 0);
    }
    #[test]
    fn refusal_precedes_upload_and_charge() {
        for (mode, reason) in [
            ("short", "120,000"),
            ("trial", "1 used"),
            ("free", "Upgrade"),
            ("expired", "Sign in"),
        ] {
            let (mock, mut ctx, intent) = context(mode);
            let inputs = [pin(&mut ctx)];
            let mut row = Record::new(&ctx, &intent, &inputs, true).unwrap();
            let err = row
                .create(&ctx, &intent, &inputs, None, |_| {})
                .unwrap_err();
            assert!(err.contains(reason), "{err}");
            let log = mock.log.lock().unwrap();
            assert_eq!(log.quotes.len(), 1);
            assert!(log.uploads.is_empty() && log.submissions.is_empty());
            assert_eq!(log.quotes[0]["plannedAssets"][0]["role"], "reference");
        }
    }
    #[test]
    fn same_quote_for_manual_and_chat_only_verified_assets_on_submit() {
        for manual in [false, true] {
            let (mock, mut ctx, intent) = context("pro");
            let inputs = [pin(&mut ctx)];
            let offer = manual.then(|| {
                estimate(
                    &ctx.api,
                    &intent,
                    Arc::new(ctx.materials(&inputs).unwrap()),
                    None,
                )
                .unwrap()
            });
            let mut r = Record::new(&ctx, &intent, &inputs, !manual).unwrap();
            r.create(&ctx, &intent, &inputs, offer.as_ref(), |_| {})
                .unwrap();
            assert_eq!(r.terms.as_ref().unwrap().required_credits, 320000);
            assert_eq!(r.phase, Phase::Queued);
            let wallet: Access = ctx.api.get("ai/access").unwrap();
            assert_eq!((wallet.held_credits, wallet.available_credits), (320000, 0));
            let outputs = r.check(&ctx).unwrap();
            assert_eq!(outputs.len(), 1);
            let wallet: Access = ctx.api.get("ai/access").unwrap();
            let history: Vec<Entry> = ctx.api.get("credits/entries?limit=20").unwrap();
            assert_eq!((wallet.held_credits, wallet.available_credits), (0, 0));
            assert_eq!(history.iter().map(|e| e.amount).sum::<i64>(), 0);
            assert_eq!(
                history.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(),
                ["settle", "hold", "grant"]
            );
            assert_eq!(history[0].job_id, r.job);
            assert_eq!(r.charged, Some(320000));
            assert!(r.create(&ctx, &intent, &inputs, None, |_| {}).is_err());
            let log = mock.log.lock().unwrap();
            assert_eq!(log.uploads, png());
            assert_eq!(log.submissions.len(), 1);
            let submitted = &log.submissions[0];
            assert_eq!(submitted["request"]["input"]["assets"][0]["assetId"], IMAGE);
            assert_eq!(submitted["requestKey"], r.key);
            assert_eq!(submitted["request"], log.quotes.last().unwrap()["request"]);
            assert!(!submitted.to_string().contains("Sky"));
        }
    }
    fn interrupted_reference(mode: &'static str) -> (Mock, Context, Record, Intent, [Input; 1]) {
        let (mock, mut ctx, _) = context(mode);
        let inputs = [pin(&mut ctx)];
        let intent: Intent = serde_json::from_value(json!({
            "capability":"image.edit.v1","prompt":"Paint the sky",
            "references":[{"reference":1,"role":"reference"}]
        }))
        .unwrap();
        let mut row = Record::new(&ctx, &intent, &inputs, false).unwrap();
        assert!(row.create(&ctx, &intent, &inputs, None, |_| {}).is_err());
        let mut row = ctx.records().unwrap().pop().unwrap();
        assert!(row.check(&ctx).is_err() && row.missing);
        (mock, ctx, row, intent, inputs)
    }

    #[test]
    fn reattaching_the_first_image_keeps_the_batch_identity_only_for_unchanged_inputs() {
        for replace in [false, true] {
            let (mock, mut ctx, _) = context("asset_expired");
            let inputs = [pin(&mut ctx)];
            let mut intent: Intent = serde_json::from_value(json!({
                "capability":"image.edit.v1","prompt":"Sunlight","count":2,
                "references":[{"reference":1,"role":"reference"}]
            }))
            .unwrap();
            let mut row = Record::new(&ctx, &intent, &inputs, true).unwrap();
            let original = row.fingerprint.clone();
            row.batch = Some(crate::ai::jobs::ImageBatch {
                root: row.key.clone(),
                number: 1,
                total: 2,
            });
            intent.count = Some(1);
            assert!(row.create(&ctx, &intent, &inputs, None, |_| {}).is_err());
            assert!(row.check(&ctx).is_err() && row.missing);
            assert!(row.send_missing(&ctx).is_err());
            let mut row = ctx.records().unwrap().pop().unwrap();
            assert_eq!(row.repair_intent(&ctx).unwrap(), intent);
            let mut inputs = inputs;
            if replace {
                let path = ctx.library.root().join("different.png");
                image::RgbImage::new(4, 4).save(&path).unwrap();
                let asset =
                    importer::import(&ctx.library, &ctx.project, ctx.doc.fps, &path, None).unwrap();
                inputs[0].source = Source::Media(asset.id.clone());
                Arc::make_mut(&mut ctx.doc).assets.push(asset);
            }
            let offer = estimate(
                &ctx.api,
                &intent,
                Arc::new(ctx.materials(&inputs).unwrap()),
                None,
            )
            .unwrap();
            row.create(&ctx, &intent, &inputs, Some(&offer), |_| {})
                .unwrap();
            assert_eq!(row.chat, !replace);
            assert_eq!(row.fingerprint == original, !replace);
            assert_eq!(mock.log.lock().unwrap().submissions.len(), 1);
        }
    }

    #[test]
    fn expired_reference_needs_explicit_reattachment_after_absence() {
        let (mock, ctx, mut row, intent, inputs) = interrupted_reference("asset_expired");
        let key = row.key.clone();
        assert!(row.send_missing(&ctx).is_err());
        let mut row = ctx.records().unwrap().pop().unwrap();
        assert!(row.check(&ctx).is_err());
        assert!(row.message().contains("Reattach"), "{}", row.message());
        assert!(row.send_missing(&ctx).is_err());
        assert_eq!(row.repair_intent(&ctx).unwrap(), intent);
        assert!(row.create(&ctx, &intent, &inputs, None, |_| {}).is_err());
        let offer = estimate(
            &ctx.api,
            &intent,
            Arc::new(ctx.materials(&inputs).unwrap()),
            None,
        )
        .unwrap();
        let mut changed = intent.clone();
        changed.prompt.push('!');
        assert!(
            row.create(&ctx, &changed, &inputs, Some(&offer), |_| {})
                .is_err()
        );
        {
            let log = mock.log.lock().unwrap();
            assert_eq!(
                (log.upload_count, log.attempts, log.submissions.len()),
                (1, 1, 0)
            );
        }
        row.create(&ctx, &intent, &inputs, Some(&offer), |_| {})
            .unwrap();
        assert_eq!(row.key, key);
        assert!(!row.reattach && !row.missing);
        assert!(
            row.create(&ctx, &intent, &inputs, Some(&offer), |_| {})
                .is_err()
        );
        let mut row = ctx.records().unwrap().pop().unwrap();
        let result = row.check(&ctx).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(row.check(&ctx).unwrap(), result);
        let entries: Vec<Entry> = ctx.api.get("credits/entries?limit=20").unwrap();
        for kind in ["hold", "settle"] {
            assert_eq!(
                entries
                    .iter()
                    .filter(|e| e.kind == kind && e.job_id == row.job)
                    .count(),
                1
            );
        }
        let log = mock.log.lock().unwrap();
        assert_eq!(
            (
                log.upload_count,
                log.attempts,
                log.submissions.len(),
                log.downloads
            ),
            (2, 2, 1, 1)
        );
        assert!(log.lookups.iter().all(|v| v == &key));
        let submitted = &log.submissions[0];
        assert_eq!(submitted["requestKey"], key);
        assert_ne!(submitted["request"]["input"]["assets"][0]["assetId"], IMAGE);
    }

    #[test]
    fn reattachment_keeps_the_key_on_new_prices_or_lost_local_inputs() {
        for mode in ["asset_price", "asset_stale", "asset_after_review"] {
            let (mock, ctx, mut row, intent, inputs) = interrupted_reference(mode);
            assert!(row.send_missing(&ctx).is_err());
            let offer = estimate(
                &ctx.api,
                &intent,
                Arc::new(ctx.materials(&inputs).unwrap()),
                None,
            )
            .unwrap();
            let key = row.key.clone();
            if mode == "asset_stale" {
                std::fs::remove_file(ctx.files.asset(&ctx.doc.assets[0])).unwrap();
            }
            if mode == "asset_after_review" {
                let mut log = mock.log.lock().unwrap();
                log.submissions.push(json!({"requestKey":key}));
                log.capability = "image.edit.v1".into();
            }
            let result = row.create(&ctx, &intent, &inputs, Some(&offer), |_| {});
            if mode == "asset_after_review" {
                result.unwrap();
                assert!(row.job.is_some());
            } else {
                let why = result.unwrap_err();
                assert!(
                    why.contains(if mode == "asset_price" {
                        "price"
                    } else {
                        "reference"
                    }) || why.contains("Reference"),
                    "{why}"
                );
                let mut restored = ctx.records().unwrap().pop().unwrap();
                assert!(restored.check(&ctx).is_err());
                assert_eq!(restored.key, key);
                assert_eq!(restored.repair_intent(&ctx).unwrap(), intent);
            }
            let log = mock.log.lock().unwrap();
            assert_eq!((log.upload_count, log.attempts), (1, 1));
        }
    }

    #[test]
    fn interrupted_lookup_and_untyped_failures_do_not_allow_reattachment() {
        for mode in ["asset_transient", "asset_untyped", "asset_lost_lookup"] {
            let (mock, ctx, mut row, _, _) = interrupted_reference(mode);
            assert!(row.send_missing(&ctx).is_err());
            let mut row = ctx.records().unwrap().pop().unwrap();
            assert!(!row.missing);
            assert!(row.repair_intent(&ctx).is_err());
            assert!(row.send_missing(&ctx).is_err());
            assert!(row.check(&ctx).is_err());
            assert_eq!(row.repair_intent(&ctx).is_ok(), mode == "asset_lost_lookup");
            let log = mock.log.lock().unwrap();
            assert_eq!(
                (log.upload_count, log.attempts, log.submissions.len()),
                (1, 1, 0)
            );
        }
    }

    #[test]
    fn reference_expiry_at_submission_reconciles_the_original_key() {
        for mode in [
            "asset_post_late",
            "asset_post_expired",
            "asset_post_untyped",
        ] {
            let (mock, ctx, mut row, intent, _) = interrupted_reference(mode);
            let key = row.key.clone();
            let result = row.send_missing(&ctx);
            let saved = ctx.records().unwrap().pop().unwrap();
            assert_eq!(saved.key, key);
            assert_eq!(result.is_ok(), mode == "asset_post_late");
            if mode == "asset_post_late" {
                assert!(saved.job.is_some() && !saved.reattach && !saved.missing);
            } else if mode == "asset_post_expired" {
                assert_eq!(saved.repair_intent(&ctx).unwrap(), intent);
            } else {
                assert!(saved.phase == Phase::Submitted && !saved.missing && !saved.reattach);
            }
            assert!(row.send_missing(&ctx).is_err());
            let log = mock.log.lock().unwrap();
            assert_eq!((log.upload_count, log.attempts), (1, 2));
            assert_eq!(
                log.submissions.len(),
                usize::from(mode == "asset_post_late")
            );
            assert!(log.lookups.iter().all(|v| v == &key));
        }
    }

    #[test]
    fn late_receipt_during_invalid_asset_takes_precedence_over_reattachment() {
        let (mock, ctx, mut row, _, _) = interrupted_reference("asset_late");
        row.send_missing(&ctx).expect("late job was accepted");
        assert!(row.job.is_some() && !row.missing && !row.reattach);
        assert!(row.repair_intent(&ctx).is_err());
        assert_eq!(row.check(&ctx).unwrap().len(), 1);
        let log = mock.log.lock().unwrap();
        assert_eq!(
            (log.attempts, log.upload_count, log.submissions.len()),
            (1, 1, 1)
        );
    }

    #[test]
    fn missing_post_requires_explicit_recovery_after_an_authenticated_lookup() {
        for mode in ["absent", "untyped", "absent_changed", "late"] {
            let (mock, ctx, intent) = context(mode);
            let mut row = Record::new(&ctx, &intent, &[], false).unwrap();
            assert!(row.create(&ctx, &intent, &[], None, |_| {}).is_err());
            let mut row = ctx.records().unwrap().pop().unwrap();
            for _ in 0..2 {
                assert!(row.check(&ctx).is_err());
                assert_eq!(mock.log.lock().unwrap().attempts, 1);
            }
            if mode != "untyped" {
                assert!(row.message().contains("No job found"), "{}", row.message());
            }
            let mut recovered = ctx.records().unwrap().pop().unwrap();
            assert_eq!(recovered.missing, mode != "untyped");
            if mode == "late" {
                let mut seen = mock.log.lock().unwrap();
                seen.submissions.push(json!({"requestKey":row.key}));
                seen.capability = "image.generate.v1".into();
            }
            let result = recovered.send_missing(&ctx);
            assert_eq!(result.is_ok(), matches!(mode, "absent" | "late"));
            assert!(recovered.send_missing(&ctx).is_err());
            if mode == "absent" {
                let mut saved = ctx.records().unwrap().pop().unwrap();
                assert_eq!(saved.key, row.key);
                assert_eq!(saved.check(&ctx).unwrap().len(), 1);
                assert_eq!(saved.charged, Some(320000));
                let entries: Vec<Entry> = ctx.api.get("credits/entries?limit=20").unwrap();
                assert_eq!(entries.iter().filter(|e| e.kind == "hold").count(), 1);
                assert_eq!(entries.iter().filter(|e| e.kind == "settle").count(), 1);
            }
            let seen = mock.log.lock().unwrap();
            assert_eq!(seen.attempts, if mode == "absent" { 2 } else { 1 });
            assert_eq!(
                seen.submissions.len(),
                usize::from(matches!(mode, "absent" | "late"))
            );
            if let Some(submit) = seen.submissions.first() {
                assert_eq!(submit["requestKey"], row.key);
            }
        }
    }

    #[test]
    fn restart_lookup_and_redelivery_do_not_rebill_or_cross_projects() {
        for mode in ["lost", "broken", "multiple", "foreign"] {
            let (mock, ctx, intent) = context(mode);
            let mut r = Record::new(&ctx, &intent, &[], true).unwrap();
            let result = r.create(&ctx, &intent, &[], None, |_| {});
            assert_eq!(result.is_err(), mode == "lost");
            let mut recovered = ctx.records().unwrap().pop().unwrap();
            let mut other = ctx.clone();
            other.project = ctx.library.create(&ctx.doc).unwrap();
            other.owner = trust_key(&ctx.library, &other.project).unwrap();
            assert!(recovered.check(&other).is_err());
            if mode == "foreign" {
                assert!(recovered.check(&ctx).is_err());
                assert_eq!(mock.log.lock().unwrap().downloads, 0);
                continue;
            }
            if mode == "broken" {
                assert!(recovered.check(&ctx).is_err());
            }
            let files = recovered.check(&ctx).unwrap();
            let downloads = mock.log.lock().unwrap().downloads;
            recovered = ctx.records().unwrap().pop().unwrap();
            assert_eq!(recovered.check(&ctx).unwrap(), files);
            assert_eq!(mock.log.lock().unwrap().downloads, downloads);
            assert_eq!(files.len(), if mode == "multiple" { 2 } else { 1 });
            let mut history = History::new(ctx.doc.clone());
            for _ in 0..2 {
                register(
                    &ctx.library,
                    &ctx.project,
                    &ctx.project,
                    &mut history,
                    None,
                    &files,
                )
                .unwrap();
            }
            recovered.phase = Phase::Imported;
            recovered.save(&ctx).unwrap();
            let mut done = ctx.records().unwrap().pop().unwrap();
            assert!(done.check(&ctx).is_err());
            assert_eq!(done.outputs.len(), files.len());
            let saved = ctx.library.load(&ctx.project).unwrap();
            assert_eq!(saved.assets.len(), files.len());
            assert_eq!(saved.clips, ctx.doc.clips);
            assert!(ctx.library.load(&other.project).unwrap().assets.is_empty());
            let log = mock.log.lock().unwrap();
            assert_eq!(log.submissions.len(), 1);
            if mode == "lost" {
                assert_eq!(log.lookups, vec![r.key]);
            }
        }
    }
    #[test]
    fn chat_service_check_is_automatic_and_never_a_user_approval() {
        let (mock, mut ctx, mut intent) = context("review");
        let input = pin(&mut ctx);
        intent.capability = emotion_ai_core::visual::Operation::EditImage;
        intent.references.push(emotion_ai_core::visual::Pin {
            reference: 1,
            role: Role::Reference,
        });
        let mut row = Record::new(&ctx, &intent, std::slice::from_ref(&input), true).unwrap();
        row.create(&ctx, &intent, &[input], None, |_| {}).unwrap();
        for _ in 0..2 {
            row = ctx.records().unwrap().pop().unwrap();
            assert!(row.check(&ctx).unwrap().is_empty());
            assert_eq!(row.phase, Phase::Review);
            assert_eq!(row.held, 320000);
            let report = row.report();
            assert_eq!(report["state"], "ServiceCheck");
            assert_eq!(report["approvalRequired"], false);
            assert!(report["next"].as_str().unwrap().contains("Never resubmit"));
            assert!(!report.to_string().contains("credits"));
            assert!(!row.message().contains("320,000"));
            assert!(row.send_missing(&ctx).is_err());
        }
        assert_eq!(mock.log.lock().unwrap().attempts, 1);
    }

    #[test]
    fn changed_price_review_partial_refund_and_slow_status() {
        for mode in ["increase", "review", "failed", "slow"] {
            let (mock, ctx, intent) = context(mode);
            let mut row = Record::new(&ctx, &intent, &[], false).unwrap();
            let result = row.create(&ctx, &intent, &[], None, |_| {});
            if mode == "increase" {
                assert!(result.is_err());
                assert!(mock.log.lock().unwrap().submissions.is_empty());
                continue;
            }
            result.unwrap();
            let mut files = row.check(&ctx).unwrap();
            match mode {
                "review" => {
                    assert_eq!(row.phase, Phase::Review);
                    assert!(row.message().contains("320,000"));
                }
                "failed" => {
                    assert_eq!(row.phase, Phase::Failed);
                    assert!(row.message().contains("240,000"));
                }
                _ => {
                    assert_eq!(row.phase, Phase::Running);
                    for _ in 1..20 {
                        files = row.check(&ctx).unwrap();
                    }
                    assert_eq!(files.len(), 1);
                }
            }
            assert_eq!(mock.log.lock().unwrap().submissions.len(), 1);
        }
    }

    #[test]
    fn video_recovers_by_key_then_only_explicit_edits_use_the_frozen_source() {
        let _encoder = crate::test_encoder();
        use crate::{
            local_tools::PlaceCall,
            request::{Attachment, Request},
            timeline_refs::Reference,
        };
        use emotion_project::{Author, Clip};
        let (mock, mut ctx, _) = context("video");
        let make = |name: &str, color: &str| {
            let path = ctx.library.root().join(name);
            make_video(&path, color, 7);
            path
        };
        let original = make("original.mp4", "red");
        mock.log.lock().unwrap().video = std::fs::read(make("extension.mp4", "blue")).unwrap();
        let mut doc = Project::new("Extension");
        let source =
            importer::import(&ctx.library, &ctx.project, doc.fps, &original, None).unwrap();
        doc.clips.push(Clip {
            id: "shot".into(),
            track: doc.tracks[0].id.clone(),
            label: "Shot".into(),
            start: 0,
            duration: 150,
            content: source.content(doc.size.pixels()).unwrap(),
            motion: [[0.; 2]; 2],
            fade: [0; 2],
        });
        doc.assets.push(source);
        doc.settle();
        ctx.library.save(&ctx.project, &doc).unwrap();
        ctx.doc = Arc::new(doc);
        let t = Reference::capture(
            &ctx.project,
            &ctx.doc,
            &["shot".into()].into(),
            Some(30..150),
            30,
        );
        let input = Input {
            source: Source::Timeline(Box::new(t.clone())),
            role: Role::Source,
            preview: false,
            sound: false,
            video: true,
            name: "Shot".into(),
        };
        let intent:Intent=serde_json::from_value(json!({"capability":"video.extend.v1","prompt":"Continue", "references":[{"reference":1,"role":"source"}]})).unwrap();
        let mut row = Record::new(&ctx, &intent, std::slice::from_ref(&input), true).unwrap();
        assert!(row.create(&ctx, &intent, &[input], None, |_| {}).is_err());
        let mut other = ctx.clone();
        other.project = ctx.library.create(&Project::new("Other")).unwrap();
        other.owner = trust_key(&ctx.library, &other.project).unwrap();
        let mut row = ctx.records().unwrap().pop().unwrap();
        assert!(row.check(&other).is_err());
        for _ in 0..19 {
            assert!(row.check(&ctx).unwrap().is_empty());
            row = ctx.records().unwrap().pop().unwrap();
            assert_eq!(row.phase, Phase::Running);
        }
        let files = row.check(&ctx).unwrap();
        assert_eq!(mock.log.lock().unwrap().gets, 20);
        assert_eq!(row.phase, Phase::Ready);
        assert_eq!(ctx.api.get::<Access>("ai/access").unwrap().held_credits, 0);
        let mut history = History::new(ctx.doc.clone());
        register(
            &ctx.library,
            &ctx.project,
            &ctx.project,
            &mut history,
            None,
            &files,
        )
        .unwrap();
        assert!(ctx.library.load(&other.project).unwrap().assets.is_empty());
        assert_eq!(mock.log.lock().unwrap().submissions.len(), 1);
        let imported = history.project().clone();
        assert_eq!(imported.clips, ctx.doc.clips);
        assert_eq!(imported.assets.len(), 2);
        row.phase = Phase::Imported;
        let mut request = Request {
            generation: Some(row.key.clone()),
            words: "Create only".into(),
            attachments: vec![Attachment::Timeline(Box::new(t))],
            picks: vec![],
            frame: 30,
        };
        let call = |action: &str| {
            serde_json::from_value::<PlaceCall>(
                json!({"operation":row.key,"media":files[0].id,"action":action,"clip":"shot"}),
            )
            .unwrap()
        };
        let scene: PlaceCall = serde_json::from_value(
            json!({"operation":row.key,"media":files[0].id,"action":"insert","frame":60}),
        )
        .unwrap();
        for words in [
            "Generate a video of a street and add audio at 2 seconds",
            "Generate a scene and insert the image at 2s",
            "Create a video and add the audio at 2 seconds",
        ] {
            request.words = words.into();
            assert!(
                scene
                    .authorize(&request, &row, &ctx.project, &imported)
                    .is_err(),
                "{words}"
            );
        }
        assert!(row.placed.is_empty() && row.pending_placement.is_none());
        assert_eq!(history.project(), &imported);
        let append = call("append");
        let replace = call("replace");
        for words in ["Create only", "Don’t append", "Đừng nối thêm"] {
            request.words = words.into();
            assert!(
                append
                    .authorize(&request, &row, &ctx.project, &imported)
                    .is_err()
            );
        }
        for (mode, offset) in [("full", 120), ("tail", 0)] {
            row.outputs[0].extension_mode = Some(mode.into());
            request.words = "Dùng kết quả và nối vào cuối clip".into();
            let p = append
                .authorize(&request, &row, &ctx.project, &imported)
                .unwrap()
                .prepare(&imported)
                .unwrap();
            history.edit("Append", Author::Agent, p.edits).unwrap();
            let clip = history.project().clip(&p.selection[0]).unwrap();
            assert_eq!(
                (clip.start, clip.duration, clip.content.from()),
                (150, 210 - offset, offset)
            );
            assert!(history.undo());
            assert_eq!(history.project(), &imported);
        }
        request.words = "Replace the selected section".into();
        let plan = replace
            .authorize(&request, &row, &ctx.project, &imported)
            .unwrap()
            .prepare(&imported)
            .unwrap();
        history.edit("Replace", Author::Agent, plan.edits).unwrap();
        let clip = history.project().clip(&plan.selection[0]).unwrap();
        assert_eq!(
            (clip.start, clip.duration, clip.content.asset()),
            (30, 120, Some(files[0].id.as_str()))
        );
        assert!(history.undo());
        assert_eq!(history.project(), &imported);
        let mut changed = (*imported).clone();
        changed.clips[0].start = 1;
        assert!(
            replace
                .authorize(&request, &row, &ctx.project, &changed)
                .is_err()
        );
        changed.clips[0].start = 0;
        changed.tracks[0].locked = true;
        assert!(
            replace
                .authorize(&request, &row, &ctx.project, &changed)
                .is_err()
        );
        let mut preview = row.clone();
        preview.preview = true;
        request.words = "Insert here".into();
        let insert: PlaceCall = serde_json::from_value(
            json!({"operation":row.key,"media":files[0].id,"action":"insert"}),
        )
        .unwrap();
        assert!(
            insert
                .authorize(&request, &preview, &ctx.project, &imported)
                .unwrap()
                .prepare(&imported)
                .is_err()
        );
        row.placed.push(files[0].id.clone());
        assert!(
            insert
                .authorize(&request, &row, &ctx.project, &imported)
                .is_err()
        );
    }

    #[test]
    fn partial_catalog_refresh_respects_revocations_and_keeps_checkout_messages() {
        let server = Mock::start("speech");
        let mut w = fixture_account(&server).wallet;
        assert!(w.speech_enabled());
        w.error = Some("Checkout failed".into());
        let mut access: crate::account::wallet::Access =
            w.session.as_ref().unwrap().get("ai/access").unwrap();
        access.enabled = false;
        w.update_catalog(Ok(access), Err("offline".into()));
        assert!(!w.speech_enabled());
        w.access.as_mut().unwrap().enabled = true;
        assert!(w.speech_enabled());
        w.update_catalog(Err("offline".into()), Ok(Default::default()));
        assert!(!w.speech_enabled());
        assert_eq!(w.error.as_deref(), Some("Checkout failed"));
    }

    #[test]
    fn manual_credits_enable_free_speech_only_with_service_access() {
        let server = Mock::start("manual");
        let mut w = fixture_account(&server).wallet;
        let a = w.access.as_ref().unwrap();
        assert_eq!(a.plan, "free");
        assert_eq!(a.manual_credits, 320000);
        assert_eq!(a.available_credits, a.manual_credits);
        assert_eq!(a.has_polar_credits, Some(false));
        assert!(w.speech_enabled());
        w.access.as_mut().unwrap().enabled = false;
        assert!(!w.speech_enabled());
        let a = w.access.as_mut().unwrap();
        a.enabled = true;
        a.manual_credits = 0;
        a.available_credits = 0;
        assert!(!w.speech_enabled());
    }

    #[test]
    fn speech_needs_an_active_source_and_uses_only_the_public_voice_and_text() {
        let (mock, ctx, _) = context("speech");
        let mut wallet = crate::account::wallet::Wallet::default();
        wallet.access = Some(ctx.api.get("ai/access").unwrap());
        wallet.session = Some(ctx.api.clone());
        assert!(!wallet.speech_enabled());
        wallet.catalog = ctx.api.get("ai/catalog").unwrap();
        assert!(wallet.speech_enabled());
        wallet.access.as_mut().unwrap().enabled = false;
        assert!(!wallet.speech_enabled());
        let intent:Intent=serde_json::from_value(json!({"capability":"speech.generate.v1","voice":"alloy","prompt":"Local speech check"})).unwrap();
        assert!(wallet.catalog.validate(&intent, false).is_ok());
        let mut bad = intent.clone();
        bad.voice = Some("@private".into());
        assert!(wallet.catalog.validate(&bad, false).is_err());
        assert!(wallet.catalog.validate(&intent, true).is_err());
        let mut row = Record::new(&ctx, &intent, &[], false).unwrap();
        row.create(&ctx, &intent, &[], None, |_| {}).unwrap();
        let mut saved = ctx.records().unwrap().pop().unwrap();
        let assets = saved.check(&ctx).unwrap();
        assert!(
            matches!(assets.as_slice(),[a] if matches!(a.media,emotion_project::Media::Audio{..}))
        );
        assert_eq!(saved.check(&ctx).unwrap(), assets);
        let log = mock.log.lock().unwrap();
        assert_eq!(log.downloads, 1);
        assert!(log.uploads.is_empty());
        assert_eq!(log.submissions.len(), 1);
        let speech = json!({"capability":"speech.generate.v1","input":{"voice":"alloy","text":"Local speech check"}});
        assert_eq!(log.submissions[0]["request"], speech);
        assert!(log.quotes.iter().all(|q| q["request"] == speech));
    }

    #[test]
    fn quoted_scene_commands_never_authorize_imported_media() {
        use crate::{local_tools::PlaceCall, request::Message};
        let (_mock, ctx, intent) = context("pro");
        let mut row = Record::new(&ctx, &intent, &[], true).unwrap();
        row.create(&ctx, &intent, &[], None, |_| {}).unwrap();
        let assets = row.check(&ctx).unwrap();
        let mut history = History::new(ctx.doc.clone());
        register(
            &ctx.library,
            &ctx.project,
            &ctx.project,
            &mut history,
            None,
            &assets,
        )
        .unwrap();
        let doc = history.project().clone();
        row.phase = Phase::Imported;
        let allowed = |words: &str, frame: Option<u32>| {
            let mut msg = Message::from(words);
            msg.0[0].generation = Some(row.key.clone());
            msg.0[0].frame = 24;
            let call: PlaceCall = serde_json::from_value(
                json!({"action":"insert","operation":row.key,"media":assets[0].id,"frame":frame}),
            )
            .unwrap();
            call.authorize(&msg.0[0], &row, &ctx.project, &doc)
        };
        for words in [
            "Generate an image of a slot with a sign saying ‘Please insert here’.",
            "Create an image captioned \"Please insert here\"",
            "Tạo ảnh có dòng chữ “Hãy chèn vào đây”",
            "Tạo ảnh có chữ «Chèn vào đây»",
            "Generate a sign saying please insert here",
            "Make a sign with the caption: Please insert here.",
            "Caption: Please insert here.",
            "Caption: Stop and insert here",
            "Generate a sign saying wait and insert here",
            "Tạo ảnh có dòng chữ dừng lại rồi chèn vào đây",
            "Make a sign saying ❝Wait and insert here❞",
            "Generate a sign: Don't insert it. Then insert here",
            "“Insert here”",
            "「Insert here」",
            "'Please insert here'",
            "Add the generated video here",
            "Insert the audio here",
            "Don't insert here",
            "Don’t insert here",
            "Đừng chèn vào đây",
            "Make a sign saying 'Insert here",
            "Insert ‘secret text’ here",
            "If you like it then insert here",
            "Generate a sign and insert here and insert here",
            "Generate an image and insert at 12s. Insert here.",
            "Generate an image. Never! Then insert here",
            "Chèn vào giây 12 rồi chèn vào đây",
        ] {
            assert!(allowed(words, None).is_err(), "{words}");
        }
        for words in [
            "Generate and insert at 12s",
            "Generate a sign saying ‘Please insert here’, then insert the image at 12 seconds.",
            "Generate a caption saying \"Don't insert here\" and insert it at 12s.",
            "Tạo ảnh có chữ «Đừng chèn» rồi chèn ảnh vào giây 12.",
            "Create a baker's sign and insert it at 12s",
            "Create a baker’s sign and insert it at 12s",
            "Generate a sign saying ‘The baker’s here’. Please insert it at 12s.",
            "Generate a writers’ sign and insert it at 12s",
            "Generate a writers' sign and insert it at 12s",
            "Generate a sign saying “Wait and insert here”, please insert it at 12s.",
            "Ta\u{323}o a\u{309}nh co\u{301} chu\u{31b}\u{303} “Đừng chèn”, rồi chèn ảnh vào giây 12",
        ] {
            assert!(allowed(words, Some(360)).is_ok(), "{words}");
            assert!(allowed(words, Some(0)).is_err(), "{words}");
            assert!(allowed(words, None).is_err(), "{words}");
        }
        assert!(row.placed.is_empty() && row.pending_placement.is_none());
        assert_eq!(history.project(), &doc);
        let plan = allowed("Generate and insert at 12s", Some(360))
            .unwrap()
            .prepare(&doc)
            .unwrap();
        history
            .edit("Insert", emotion_project::Author::Agent, plan.edits)
            .unwrap();
        assert_eq!(
            history.project().clip(&plan.selection[0]).unwrap().start,
            360
        );
        assert!(history.undo());
        assert_eq!(history.project(), &doc);
    }

    #[test]
    fn lost_placement_confirmation_reconciles_the_persisted_edit_only_once() {
        use crate::{
            agent_tools::{reconcile, reserve},
            local_tools::PlaceCall,
            request::Message,
        };
        let (_mock, ctx, intent) = context("pro");
        let mut row = Record::new(&ctx, &intent, &[], true).unwrap();
        row.create(&ctx, &intent, &[], None, |_| {}).unwrap();
        let assets = row.check(&ctx).unwrap();
        let mut history = History::new(ctx.doc.clone());
        register(
            &ctx.library,
            &ctx.project,
            &ctx.project,
            &mut history,
            None,
            &assets,
        )
        .unwrap();
        let original = history.project().clone();
        row.phase = Phase::Imported;
        let mut msg = Message::from("Generate and insert at 12 seconds");
        msg.0[0].generation = Some(row.key.clone());
        let media = &assets[0].id;
        let call: PlaceCall = serde_json::from_value(
            json!({"action":"insert","operation":row.key,"media":media,"frame":360}),
        )
        .unwrap();
        let place = call
            .authorize(&msg.0[0], &row, &ctx.project, &original)
            .unwrap();
        let plan = || place.prepare(&original).unwrap();
        reserve(&mut row, media, &original, plan()).unwrap();
        row.save(&ctx).unwrap();
        // A dropped native draft may already include unrelated edits.
        let mut native = row.clone();
        let clip = plan().selection[0].clone();
        native.pending_placement.as_mut().unwrap().native_clip = Some(clip.clone());
        let mut changed = (*original).clone();
        changed.title = "Later edit".into();
        assert!(reconcile(&mut native, &changed).unwrap());
        assert!(native.placed.is_empty());
        reserve(&mut native, media, &original, plan()).unwrap();
        native.pending_placement.as_mut().unwrap().native_clip = Some(clip);
        // No persisted document after a failed CLI temporary write.
        let mut row = ctx.records().unwrap().pop().unwrap();
        assert!(!reconcile(&mut row, &ctx.library.load(&ctx.project).unwrap()).unwrap());
        reserve(&mut row, media, &original, plan()).unwrap();
        history
            .edit("Insert", emotion_project::Author::Agent, plan().edits)
            .unwrap();
        ctx.library.save(&ctx.project, history.project()).unwrap();
        // Simulate a lost IPC acknowledgement and another request after restart.
        let mut row = ctx.records().unwrap().pop().unwrap();
        let disk = ctx.library.load(&ctx.project).unwrap();
        let mut published = disk.clone();
        published.title = "Another change after placement".into();
        native.save(&ctx).unwrap();
        let mut native = ctx.records().unwrap().pop().unwrap();
        assert!(reconcile(&mut native, &published).unwrap());
        assert_eq!(native.placed, std::slice::from_ref(media));
        assert!(reserve(&mut native, media, &original, plan()).is_err());
        assert!(reconcile(&mut row, &disk).unwrap());
        assert!(!reconcile(&mut row, &disk).unwrap());
        assert!(reserve(&mut row, media, &original, plan()).is_err());
        assert_eq!(disk.uses(media).count(), 1);
        assert!(history.undo());
        assert_eq!(history.project(), &original);
        assert!(original.asset(media).is_some());
    }

    #[test]
    fn topup_rejected_on_resume_does_not_block_a_new_purchase() {
        use crate::account::wallet::{Action, checkout, payment};
        for mode in ["before_403", "before_422", "before_busy"] {
            let (mock, ctx, _) = context(mode);
            let path = ctx.root.join("checkout.json");
            assert!(checkout(&ctx.api, &path, Action::TopUp, 5).is_err());
            assert!(payment(&ctx.api, &path).unwrap().pending());
            assert!(checkout(&ctx.api, &path, Action::Resume, 0).is_err());
            let pending = payment(&ctx.api, &path).unwrap().pending();
            assert_eq!(pending, mode == "before_busy", "{mode}");
            if pending {
                assert!(checkout(&ctx.api, &path, Action::Pro, 0).is_err());
                checkout(&ctx.api, &path, Action::Resume, 0).unwrap();
            } else {
                checkout(&ctx.api, &path, Action::Pro, 0).unwrap();
            }
            let l = mock.log.lock().unwrap();
            assert_eq!(l.checkout[0], l.checkout[1]);
            assert_eq!(l.checkout[0] == l.checkout[2], pending);
        }
    }

    #[test]
    fn explicit_insert_time_and_captured_playhead_are_binding() {
        use crate::{local_tools::PlaceCall, request::Message};
        let (_mock, ctx, intent) = context("pro");
        let mut row = Record::new(&ctx, &intent, &[], true).unwrap();
        row.create(&ctx, &intent, &[], None, |_| {}).unwrap();
        let assets = row.check(&ctx).unwrap();
        row.phase = Phase::Imported;
        let mut msg = Message::from("Generate and insert at 12 seconds");
        let r = &mut msg.0[0];
        r.generation = Some(row.key.clone());
        r.frame = 23;
        let valid = |words: &str, frame: Option<u32>, fps: u32| {
            let mut r = r.clone();
            r.words = words.to_owned();
            let mut doc = (*ctx.doc).clone();
            doc.fps = fps;
            doc.assets.extend(assets.iter().cloned());
            let call:PlaceCall=serde_json::from_value(json!({"action":"insert","operation":row.key,"media":row.outputs[0].media,"frame":frame})).unwrap();
            call.authorize(&r, &row, &ctx.project, &doc).is_ok()
        };
        for words in [
            "Generate and insert at 12 seconds",
            "Insert the result at 12s",
            "Tạo ảnh rồi chèn vào giây 12",
        ] {
            assert!(!valid(words, Some(0), 30));
            assert!(!valid(words, None, 30));
            assert!(valid(words, Some(360), 30));
            assert!(valid(words, Some(300), 25));
        }
        assert!(valid("Insert here", None, 30));
        assert!(valid("Insert it at the playhead", Some(23), 30));
        assert!(!valid("Insert it at the playhead", Some(360), 30));
        assert!(!valid("Insert at 12s then at 30s", Some(360), 30));
        let mut doc = (*ctx.doc).clone();
        doc.assets.extend(assets);
        let call: PlaceCall = serde_json::from_value(json!({
            "action":"insert","operation":row.key,"media":row.outputs[0].media,"frame":360
        }))
        .unwrap();
        assert!(call.authorize(r, &row, &ctx.project, &doc).is_ok());
        row.batch = Some(crate::ai::jobs::ImageBatch {
            root: row.key.clone(),
            number: 1,
            total: 2,
        });
        assert!(call.authorize(r, &row, &ctx.project, &doc).is_err());
    }

    #[test]
    fn checkout_is_pending_on_early_return_and_reuses_the_same_intent() {
        use crate::account::wallet::{Action, checkout, payment};
        for mode in ["declined", "missing_checkout"] {
            let (mock, ctx, _) = context(mode);
            let path = ctx.root.join("checkout.json");
            assert!(checkout(&ctx.api, &path, Action::TopUp, 5).is_err());
            if mode == "declined" {
                assert!(!path.exists());
                continue;
            }
            assert!(payment(&ctx.api, &path).unwrap().pending());
            checkout(&ctx.api, &path, Action::Resume, 0).unwrap();
            let log = mock.log.lock().unwrap();
            assert_eq!(log.checkout[0], log.checkout[1]);
            assert_eq!(log.checkout[1]["units"], 5);
        }
        let (mock, ctx, _) = context("pro");
        let path = ctx.root.join("checkout.json");
        checkout(&ctx.api, &path, Action::Pro, 0).unwrap();
        assert!(payment(&ctx.api, &path).unwrap().pending());
        assert!(!std::fs::read_to_string(&path).unwrap().contains("https://"));
        checkout(&ctx.api, &path, Action::Resume, 0).unwrap();
        assert!(!payment(&ctx.api, &path).unwrap().pending());
        assert!(!path.exists());
        let log = mock.log.lock().unwrap();
        assert_eq!(log.checkout.len(), 2);
        assert_eq!(log.checkout[0], log.checkout[1]);
        assert!(log.submissions.is_empty());
    }
}
