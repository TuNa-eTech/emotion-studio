//! Only this boundary speaks provider HTTP. No agent-supplied hosts or headers.
pub(super) mod eleven;
mod gemini;
use base64::{Engine, engine::general_purpose::STANDARD};
pub use eleven::legacy_speech;
use emotion_ai_core::*;
use serde_json::{Value, json};
use std::time::Duration;

pub const ALL: &[&dyn Adapter] = &[&eleven::Eleven, &gemini::Gemini];
pub fn find(id: &str) -> Answer<&'static dyn Adapter> {
    ALL.iter()
        .copied()
        .find(|a| a.id() == id)
        .ok_or("Unsupported provider".into())
}

fn client() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(240)))
        .build()
        .into()
}
fn decode(data: &[u8]) -> Answer<Value> {
    serde_json::from_slice(data).map_err(|_| "Malformed provider response. Check history.".into())
}
fn bytes(data: &Value) -> Answer<Vec<u8>> {
    STANDARD
        .decode(data.as_str().ok_or("No generated media")?)
        .map_err(|_| "Invalid media data".into())
}
fn read(mut res: ureq::http::Response<ureq::Body>) -> Answer<(Output, Vec<u8>)> {
    if !res.status().is_success() {
        return Err(format!("Provider returned HTTP {}", res.status().as_u16()));
    }
    let header = |name: &str| res.headers().get(name).and_then(|v| v.to_str().ok());
    let mut out = Output {
        request_id: header("request-id").unwrap_or_default().into(),
        ..Output::default()
    };
    if let Some(n) = header("character-cost").and_then(|v| v.parse().ok()) {
        out.usage.insert("character-cost".into(), n);
    }
    let body = res
        .body_mut()
        .with_config()
        .limit(64_000_000)
        .read_to_vec()
        .map_err(|_| "Cannot read output. Check provider history before resubmitting.")?;
    Ok((out, body))
}
