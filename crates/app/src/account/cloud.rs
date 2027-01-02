//! One authenticated origin and app. No caller supplies an absolute request URL.
//! The token lives here for this signed-in session only, never in a workflow.
use super::{Saved, Server, Token, UNEXPECTED, UNREACHABLE};
use emotion_ai_core::{Answer, digest};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const PREFIX: &str = "/v1/me/apps/emotion-studio";
pub const SIGN_IN: &str = "Sign in again with the same Emotion account to continue.";
pub const NEED_CREDITS: &str = "Upgrade to Pro or use granted credits for Emotion generation.";
pub const LEGACY: &str =
    "Emotion generation isn’t available on this server. Personal tools are still available.";
const INVALID: &str = "Couldn’t verify the result. Check its status again.";
pub(crate) const MAX_RESULT: u64 = 512 * 1024 * 1024;

pub fn key() -> String {
    uuid::Uuid::new_v4().to_string()
}
pub fn checked(id: &str) -> Answer<&str> {
    if uuid::Uuid::parse_str(id).is_ok() && id.len() == 36 {
        Ok(id)
    } else {
        Err(UNEXPECTED.into())
    }
}

pub fn credits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn problem(status: u16, body: &[u8]) -> String {
    let parsed = serde_json::from_slice::<Value>(body).unwrap_or_default();
    let e = &parsed["error"];
    let amount = |field: &str| e[field].as_u64().map(credits).unwrap_or_else(|| "—".into());
    match (status, e["code"].as_str().unwrap_or_default()) {
        (401, _) => SIGN_IN.into(),
        (403, "trial_disabled") => {
            "Trial is unavailable. Upgrade to Pro or use personal tools.".into()
        }
        (403, "plan_required") => NEED_CREDITS.into(),
        (402, _) => format!(
            "Needs {} credits. You have {} and need {} more.",
            amount("requiredCredits"),
            amount("availableCredits"),
            amount("shortfallCredits")
        ),
        (429, "trial_quota_exhausted") => format!(
            "Trial {} limit reached. {} used, {} held, {} allowed. {}",
            match e["kind"].as_str() {
                Some("video") => "video",
                Some("image") => "image",
                _ => "audio",
            },
            amount("used"),
            amount("held"),
            amount("limit"),
            e["resetsAt"]
                .as_str()
                .and_then(|s| s.get(..10))
                .map_or(String::new(), |s| format!("Resets {s}."))
        ),
        (429, _) => "Too many requests. Check the status later.".into(),
        (409, "quote_expired") => "Quote expired. Refresh the price before creating.".into(),
        (409, "request_key_conflict") => {
            "This request has different inputs. Check the original job.".into()
        }
        (422, "invalid_asset") => "A reference changed or expired. Attach it again.".into(),
        (422, _) => "These options aren’t supported. Check quality and references.".into(),
        (404, _) => LEGACY.into(),
        (503, _) => "Generation paused. Existing results can still be checked.".into(),
        _ => UNEXPECTED.into(),
    }
}

#[derive(Deserialize)]
struct Me {
    id: String,
    email: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Upload {
    id: String,
    part_size: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Uploaded {
    asset_id: String,
    mime_type: String,
    size_bytes: u64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    pub quote_id: String,
    pub required_credits: u64,
    pub available_credits: u64,
    pub refund_percent: u8,
    pub quality: String,
    pub expires_at: String,
    #[serde(default)]
    pub preflight: bool,
}
impl Quote {
    pub fn same_terms(&self, q: &Self) -> bool {
        self.required_credits == q.required_credits
            && self.quality == q.quality
            && self.refund_percent == q.refund_percent
    }
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    pub index: usize,
    pub mime_type: String,
    pub result_url: String,
    pub kind: String,
    pub extension_mode: Option<String>,
    pub source_duration_ms: Option<u32>,
    pub size_bytes: Option<u64>,
    pub sha256: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub capability: String,
    pub status: String,
    pub held_credits: u64,
    pub charged_credits: Option<u64>,
    pub result_url: Option<String>,
    #[serde(default)]
    pub outputs: Vec<Output>,
}

/// Only a typed 422 invalid_asset permits reattaching an expired reference.
pub enum Admission<T> {
    Accepted(T),
    InvalidAsset,
}

pub struct Session {
    server: Server,
    token: Token,
    pub scope: String,
    active: AtomicBool,
    #[cfg(any(test, debug_assertions))]
    pub(super) sandbox: Option<tempfile::TempDir>,
    #[cfg(debug_assertions)]
    pub(super) simulator: Option<std::sync::Arc<std::sync::Mutex<super::simulator::Log>>>,
}
impl Session {
    pub fn connect(email: &str) -> Answer<Arc<Self>> {
        let server = Server::chosen();
        let saved = Saved::read(&server).ok_or(SIGN_IN)?;
        Self::verify(server, Token::new(saved.token), email)
    }
    pub(super) fn verify(server: Server, token: Token, email: &str) -> Answer<Arc<Self>> {
        let user: Me = decode(
            server
                .agent
                .get(format!("{}/v1/me", server.origin))
                .header("Authorization", format!("Bearer {}", token.as_str()))
                .call(),
        )?;
        if user.id.is_empty() || (!email.is_empty() && user.email != email) {
            return Err(SIGN_IN.into());
        }
        let scope = digest(format!("{}{PREFIX}\n{}", server.origin, user.id).as_bytes());
        Ok(Arc::new(Self {
            server,
            token,
            scope,
            active: AtomicBool::new(true),
            #[cfg(any(test, debug_assertions))]
            sandbox: None,
            #[cfg(debug_assertions)]
            simulator: None,
        }))
    }
    pub fn cancel(&self) {
        self.active.store(false, Ordering::Release);
    }
    fn auth(&self) -> Answer<Token> {
        if !self.active.load(Ordering::Acquire) {
            return Err(SIGN_IN.into());
        }
        Ok(Token::new(format!("Bearer {}", self.token.as_str())))
    }
    fn url(&self, route: &str) -> String {
        format!("{}{PREFIX}/{route}", self.server.origin)
    }
    pub(super) fn get<T: DeserializeOwned>(&self, route: &str) -> Answer<T> {
        decode(
            self.server
                .agent
                .get(self.url(route))
                .header("Authorization", self.auth()?.as_str())
                .call(),
        )
    }
    pub(super) fn post<T: DeserializeOwned>(&self, route: &str, data: &Value) -> Answer<T> {
        decode(
            self.server
                .agent
                .post(self.url(route))
                .header("Authorization", self.auth()?.as_str())
                .send_json(data),
        )
    }
    pub fn quote(&self, body: &Value) -> Answer<Quote> {
        match self.quote_assets(body)? {
            Admission::Accepted(quote) => Ok(quote),
            Admission::InvalidAsset => {
                Err("A reference changed or expired. Attach it again.".into())
            }
        }
    }
    pub fn quote_assets(&self, body: &Value) -> Answer<Admission<Quote>> {
        // Speech quotes have no uploads or holds. A transient gateway failure
        // can be retried before dispatch, never retry the job POST here.
        let speech = body["request"]["capability"] == "speech.generate.v1";
        let mut reply = self.admit::<Quote>("ai/quotes", body);
        for delay in [1, 2, 4] {
            if !speech || !matches!(&reply, Err((true, message)) if message != SIGN_IN) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(delay));
            reply = self.admit("ai/quotes", body);
        }
        let Admission::Accepted(quote) = reply.map_err(|(_, message)| message)? else {
            return Ok(Admission::InvalidAsset);
        };
        checked(&quote.quote_id)?;
        if quote.required_credits == 0
            || quote.refund_percent > 100
            || quote.quality.is_empty()
            || quote.preflight != (body["preflight"] == true)
        {
            return Err(UNEXPECTED.into());
        }
        if quote.required_credits > quote.available_credits {
            return Err(format!(
                "Needs {} credits. You have {} and need {} more.",
                credits(quote.required_credits),
                credits(quote.available_credits),
                credits(quote.required_credits - quote.available_credits)
            ));
        }
        Ok(Admission::Accepted(quote))
    }
    pub fn submit(&self, body: &Value) -> Result<Admission<Job>, (bool, String)> {
        self.admit("ai/jobs", body)
    }
    /// True on ambiguous failure. Keep the key and only query the original intent.
    pub(super) fn submit_once<T: DeserializeOwned>(
        &self,
        route: &str,
        body: &Value,
    ) -> Result<T, (bool, String)> {
        match self.admit(route, body)? {
            Admission::Accepted(value) => Ok(value),
            Admission::InvalidAsset => Err((true, UNEXPECTED.into())),
        }
    }
    fn admit<T: DeserializeOwned>(
        &self,
        route: &str,
        body: &Value,
    ) -> Result<Admission<T>, (bool, String)> {
        let auth = self.auth().map_err(|e| (true, e))?;
        let reply = self
            .server
            .agent
            .post(self.url(route))
            .header("Authorization", auth.as_str())
            .send_json(body);
        let mut refused = false;
        let mut invalid_asset = false;
        let response = decode_status(reply, |status, code| {
            invalid_asset = status == 422 && code == "invalid_asset";
            // A checkout reservation may already exist on a conflict. Only
            // authenticated admission refusals can retire a pending key.
            refused = if route.starts_with("billing/checkouts") {
                matches!(
                    (status, code),
                    (403, "plan_required") | (422, "invalid_state") | (400, "bad_request")
                )
            } else {
                // An untyped response or a transient session/rate failure
                // cannot prove that the original key was never accepted.
                !code.is_empty()
                    && (matches!(status, 400 | 402 | 403 | 409 | 413 | 422)
                        || (status == 429 && code == "trial_quota_exhausted"))
            };
        });
        if invalid_asset {
            Ok(Admission::InvalidAsset)
        } else {
            response.map(Admission::Accepted).map_err(|e| (!refused, e))
        }
    }
    pub fn lookup(&self, request_key: &str, job: Option<&str>) -> Answer<Option<Job>> {
        let route = if let Some(id) = job {
            format!("ai/jobs/{}", checked(id)?)
        } else {
            format!("ai/jobs?requestKey={}", checked(request_key)?)
        };
        let mut absent = false;
        let result = decode_status(
            self.server
                .agent
                .get(self.url(&route))
                .header("Authorization", self.auth()?.as_str())
                .call(),
            |status, code| {
                absent = job.is_none() && status == 404 && code == "not_found";
            },
        );
        if absent { Ok(None) } else { result.map(Some) }
    }
    pub fn upload(&self, path: &Path, mime: &str, size: u64) -> Answer<String> {
        let mut file = std::fs::File::open(path).map_err(|_| INVALID)?;
        let file_name = match mime {
            "image/png" => "frame.png",
            "image/jpeg" => "frame.jpg",
            "video/mp4" => "clip.mp4",
            _ => return Err(INVALID.into()),
        };
        let start: Upload = self.post(
            "ai/uploads",
            &json!({"fileName":file_name,"mimeType":mime,"sizeBytes":size}),
        )?;
        let route = format!("ai/uploads/{}", checked(&start.id)?);
        let send = || -> Answer<String> {
            if !(1..=64 * 1024 * 1024).contains(&start.part_size) {
                return Err(UNEXPECTED.into());
            }
            let mut remaining = size as usize;
            let mut part = 1;
            while remaining > 0 {
                let mut buf = vec![0; remaining.min(start.part_size)];
                file.read_exact(&mut buf).map_err(|_| INVALID)?;
                let _: Value = decode(
                    self.server
                        .agent
                        .put(self.url(&format!("{route}/parts/{part}")))
                        .header("Content-Type", "application/octet-stream")
                        .header("Authorization", self.auth()?.as_str())
                        .send(&buf[..]),
                )?;
                remaining -= buf.len();
                part += 1;
            }
            let asset: Uploaded = self.post(&format!("{route}/complete"), &json!({}))?;
            if asset.mime_type != mime || asset.size_bytes != size {
                return Err(INVALID.into());
            }
            checked(&asset.asset_id)?;
            Ok(asset.asset_id)
        };
        let mut send = send;
        let answer = send();
        if answer.is_err()
            && let Ok(auth) = self.auth()
        {
            let _ = self
                .server
                .agent
                .delete(self.url(&route))
                .header("Authorization", auth.as_str())
                .call();
        }
        answer
    }

    pub fn verify_result(&self, job: &str, index: usize, url: &str) -> Answer<String> {
        let base = self.url(&format!("ai/jobs/{}/result", checked(job)?));
        let indexed = format!("{base}?index={index}");
        if url != indexed && !(index == 0 && url == base) {
            return Err(INVALID.into());
        }
        Ok(indexed)
    }
    pub fn download(&self, job: &str, output: &Output, path: &Path) -> Answer<()> {
        use sha2::{Digest, Sha256};
        let indexed = self.verify_result(job, output.index, &output.result_url)?;
        let mut response = self
            .server
            .agent
            .get(indexed)
            .header("Authorization", self.auth()?.as_str())
            .config()
            .timeout_global(Some(std::time::Duration::from_secs(180)))
            .build()
            .call()
            .map_err(|_| UNREACHABLE)?;
        if response.status().as_u16() == 401 {
            return Err(SIGN_IN.into());
        }
        if response.status().as_u16() != 200
            || response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.split(';').next())
                != Some(output.mime_type.as_str())
        {
            return Err(INVALID.into());
        }
        let expected = response
            .headers()
            .get("content-length")
            .and_then(|h| h.to_str().ok()?.parse::<u64>().ok());
        let space = "Couldn’t save the download. Check available disk space.";
        let mut staged =
            tempfile::NamedTempFile::new_in(path.parent().ok_or(INVALID)?).map_err(|_| space)?;
        let mut input = response.body_mut().as_reader();
        let mut hash = Sha256::new();
        let mut total = 0u64;
        let mut buf = vec![0; 65536];
        loop {
            let n = input.read(&mut buf).map_err(|_| INVALID)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > MAX_RESULT {
                return Err(INVALID.into());
            }
            hash.update(&buf[..n]);
            staged.write_all(&buf[..n]).map_err(|_| space)?;
        }
        if total == 0
            || expected.is_some_and(|n| n != total)
            || output.size_bytes.is_some_and(|n| n != total)
            || output
                .sha256
                .as_ref()
                .is_some_and(|s| s != &format!("{:x}", hash.finalize()))
        {
            return Err(INVALID.into());
        }
        staged.as_file().sync_all().map_err(|_| space)?;
        staged.persist_noclobber(path).map_err(|_| space)?;
        Ok(())
    }
}

fn decode<T: DeserializeOwned>(reply: super::Reply) -> Answer<T> {
    decode_status(reply, |_, _| {})
}
fn decode_status<T: DeserializeOwned>(
    reply: super::Reply,
    rejected: impl FnOnce(u16, &str),
) -> Answer<T> {
    let mut reply = reply.map_err(|_| UNREACHABLE)?;
    let status = reply.status().as_u16();
    let data = reply
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| UNEXPECTED)?;
    if !(200..300).contains(&status) {
        let error = serde_json::from_slice::<Value>(&data).unwrap_or_default();
        rejected(status, error["error"]["code"].as_str().unwrap_or_default());
        return Err(problem(status, &data));
    }
    serde_json::from_slice(&data).map_err(|_| UNEXPECTED.into())
}

use emotion_harness::{
    Stop,
    wire::{self, Trouble},
};
use std::time::Duration;

fn accepted(reply: super::Reply) -> Result<ureq::Body, Trouble> {
    let response = reply.map_err(|_| Trouble::Lost)?;
    if response.status().is_success() {
        return Ok(response.into_body());
    }
    let status = response.status().as_u16();
    // A missing or invalid error envelope does not prove the call never ran.
    let mut refusal: wire::Refusal = response
        .into_body()
        .with_config()
        .limit(65536)
        .read_json()
        .map_err(|_| Trouble::Lost)?;
    if status == 401 {
        refusal.error.code = wire::Code::Unauthorized;
    }
    if status != 404 && refusal.error.code == wire::Code::NotFound {
        return Err(Trouble::Lost);
    }
    refusal.error.message.clear();
    refusal.error.details.retain(|k, v| match k.as_str() {
        "limit" | "requiredCredits" | "availableCredits" => v.is_u64(),
        "resetsAt" => v.as_str().is_some_and(|s| {
            s.len() <= 35
                && s.bytes()
                    .all(|c| c.is_ascii_digit() || b"-:TZ.+".contains(&c))
        }),
        _ => false,
    });
    Err(Trouble::Refused(refusal.error))
}
fn record<T: DeserializeOwned>(reply: super::Reply) -> Result<T, Trouble> {
    accepted(reply)?
        .with_config()
        .limit(1024 * 1024)
        .read_json()
        .map_err(|_| Trouble::Lost)
}
fn segment(value: &str) -> Result<&str, Trouble> {
    checked(value).map_err(|_| Trouble::Lost)
}

impl Session {
    pub fn agent_models(&self) -> Result<wire::Models, Trouble> {
        record(
            self.server
                .agent
                .get(self.url("agent/models"))
                .header(
                    "Authorization",
                    self.auth().map_err(|_| Trouble::Stopped)?.as_str(),
                )
                .call(),
        )
    }
    pub fn open_turn(&self, open: &wire::Open) -> Result<wire::Turn, Trouble> {
        record(
            self.server
                .agent
                .post(self.url("agent/turns"))
                .header(
                    "Authorization",
                    self.auth().map_err(|_| Trouble::Stopped)?.as_str(),
                )
                .send_json(open),
        )
    }
    pub fn agent_call(
        self: &Arc<Self>,
        id: &str,
        key: &str,
        call: &wire::Call,
        stop: &Stop<'_>,
        tell: &mut dyn FnMut(wire::Piece),
    ) -> Result<wire::Answer, Trouble> {
        let route = format!("agent/turns/{}/calls/{}", segment(id)?, segment(key)?);
        let api = self.clone();
        let call = call.clone();
        wire::connect(
            move || {
                let body = accepted(
                    api.server
                        .agent
                        .post(api.url(&route))
                        .config()
                        .timeout_global(Some(Duration::from_secs(660)))
                        .timeout_connect(Some(Duration::from_secs(15)))
                        .timeout_send_body(Some(Duration::from_secs(60)))
                        .timeout_recv_response(Some(Duration::from_secs(40)))
                        .build()
                        .header(
                            "Authorization",
                            api.auth().map_err(|_| Trouble::Stopped)?.as_str(),
                        )
                        .send_json(call),
                )?;
                Ok(body.into_reader())
            },
            stop,
            Duration::from_secs(30),
            tell,
        )
    }
    pub fn agent_fate(&self, id: &str, key: &str) -> Result<wire::Fate, Trouble> {
        let route = format!("agent/turns/{}/calls/{}", segment(id)?, segment(key)?);
        let fate: wire::Fate = record(
            self.server
                .agent
                .get(self.url(&route))
                .header(
                    "Authorization",
                    self.auth().map_err(|_| Trouble::Stopped)?.as_str(),
                )
                .call(),
        )?;
        if fate.key != key || fate.turn.id != id {
            return Err(Trouble::Lost);
        }
        Ok(fate)
    }
    pub fn finish_turn(&self, id: &str, outcome: wire::Outcome) -> Result<wire::Turn, Trouble> {
        let route = format!("agent/turns/{}/finish", segment(id)?);
        record(
            self.server
                .agent
                .post(self.url(&route))
                .header(
                    "Authorization",
                    self.auth().map_err(|_| Trouble::Stopped)?.as_str(),
                )
                .send_json(wire::Close { outcome }),
        )
    }
}
