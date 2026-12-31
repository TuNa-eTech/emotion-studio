//! Read-only observations for the brand-kit-from-video skill. The host owns
//! the approved packet and its images. A response is never a Kit or an Edit.
use serde::{Deserialize, Deserializer};
use std::collections::HashSet;

#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
enum Schema {
    #[serde(rename = "brand-video.v1")]
    V1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Create,
    Inspect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Color,
    Mark,
    Note,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Measure {
    Fill,
    Size,
    Center,
    Width,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Sample {
    pub id: String,
    pub at_ms: u64,
    pub scene: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    key: String,
    kind: Kind,
    role: String,
    measure: Vec<Measure>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Input {
    #[serde(rename = "schema")]
    _schema: Schema,
    session: String,
    revision: u64,
    mode: Mode,
    language: String,
    intent: String,
    range_ms: [u64; 2],
    samples: Vec<Sample>,
    // Absence allows discovery on the first turn. Explicit null must not.
    #[serde(default, deserialize_with = "present")]
    targets: Option<Vec<Target>>,
    #[serde(default, deserialize_with = "present")]
    name: Option<String>,
}

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// Validated input, immutable throughout one review. The host must invalidate
/// this packet on a scope change, even when a provider repeats its session ID.
pub struct Packet(Input);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    #[serde(rename = "schema")]
    _schema: Schema,
    session: String,
    revision: u64,
    name: String,
    items: Vec<Observation>,
    #[serde(deserialize_with = "Option::deserialize")]
    question: Option<Question>,
    missing: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub text: String,
    pub options: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub sample: String,
    #[serde(rename = "box")]
    pub bounds: [f64; 4],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub key: String,
    pub kind: Kind,
    pub role: String,
    pub measure: Vec<Measure>,
    pub evidence: Vec<Evidence>,
    pub reason: String,
    pub caution: String,
}

/// Includes unresolved candidates. There is no default selection or write action.
pub struct Review {
    pub mode: Mode,
    pub name: String,
    pub items: Vec<Observation>,
    pub question: Option<Question>,
    pub missing: Vec<String>,
}

fn id(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

// Plain display text only. Never interpret even valid strings as paths,
// commands, markup, links or media references.
fn text(s: &str, limit: usize) -> bool {
    !s.trim().is_empty()
        && s.len() <= limit
        && !s.contains(['<', '>', '\\', '`'])
        && !s.chars().any(char::is_control)
        && !s.contains("://")
        && !s
            .split(|c: char| c.is_whitespace() || "([{=\"'".contains(c))
            .any(|word| {
                let w = word.to_ascii_lowercase();
                [
                    "/",
                    "./",
                    "../",
                    "~/",
                    "file:",
                    "data:",
                    "javascript:",
                    "www.",
                    "mailto:",
                ]
                .iter()
                .any(|prefix| w.starts_with(prefix))
            })
        && !s
            .split(|c: char| !c.is_ascii_hexdigit())
            .any(|part| part.len() >= 64)
        && !s
            .split('#')
            .skip(1)
            .any(|rest| rest.chars().take_while(char::is_ascii_hexdigit).count() >= 3)
}

fn check_item(key: &str, role: &str, kind: Kind, measures: &[Measure]) -> Result<()> {
    use Measure::*;
    let allowed: &[Measure] = match kind {
        Kind::Text => &[Fill, Size, Center],
        Kind::Color => &[Fill],
        Kind::Mark => &[Width, Center],
        Kind::Note => &[],
    };
    let mut seen = HashSet::new();
    if !id(key)
        || !text(role, 128)
        || measures.is_empty() != allowed.is_empty()
        || measures
            .iter()
            .any(|m| !allowed.contains(m) || !seen.insert(m))
    {
        return Err("Invalid role, key or measurement.");
    }
    Ok(())
}

// Serde also accepts positional arrays for structs and tagged objects for
// unit variants. Keep JSON object boundaries explicit without losing duplicate
// field errors (deserializing through Value alone would lose those).
fn record(value: &serde_json::Value) -> bool {
    value.as_object().is_some_and(|fields| {
        fields.iter().all(|(name, v)| match name.as_str() {
            "schema" | "mode" | "kind" => v.is_string(),
            "samples" | "targets" | "items" | "evidence" => {
                v.as_array().is_some_and(|a| a.iter().all(record))
            }
            "question" => v.is_null() || record(v),
            "measure" => v
                .as_array()
                .is_some_and(|a| a.iter().all(serde_json::Value::is_string)),
            _ => true,
        })
    })
}

fn decode<T: serde::de::DeserializeOwned>(raw: &str) -> Result<T> {
    if raw.len() >= 64 * 1024 || !raw.trim_start().starts_with('{') {
        return Err("Expected one JSON object under 64 KiB.");
    }
    let error = "Invalid brand-video.v1 structure.";
    let parsed = serde_json::from_str(raw).map_err(|_| error)?;
    if !record(&serde_json::from_str(raw).map_err(|_| error)?) {
        return Err(error);
    }
    Ok(parsed)
}

impl Packet {
    pub fn parse(raw: &str) -> Result<Self> {
        let input: Input = decode(raw)?;
        let [start, end] = input.range_ms;
        if !id(&input.session)
            || input.revision == 0
            || input.revision > 1 && input.name.is_none()
            || input.name.as_ref().is_some_and(|n| !text(n, 128))
            || !id(&input.language)
            || input.intent.trim().is_empty()
            || input.intent.len() > 8192
            || start >= end
            || !(1..=12).contains(&input.samples.len())
        {
            return Err("Check the request, source range and sample count.");
        }
        let mut ids = HashSet::new();
        for s in &input.samples {
            if !id(&s.id)
                || !ids.insert(&s.id)
                || !id(&s.scene)
                || !(start..end).contains(&s.at_ms)
                || s.width == 0
                || s.height == 0
            {
                return Err("Invalid sample or source time.");
            }
        }
        if let Some(targets) = &input.targets {
            let mut keys = HashSet::new();
            for t in targets {
                check_item(&t.key, &t.role, t.kind, &t.measure)?;
                if !keys.insert(&t.key) || keys.len() > 32 {
                    return Err("Check the allowed item keys.");
                }
            }
        } else if input.revision > 1 {
            return Err("Specify the items still open for revision.");
        }
        Ok(Self(input))
    }

    pub fn samples(&self) -> &[Sample] {
        &self.0.samples
    }

    /// Validate against the approved request, never metadata echoed by the agent.
    pub fn review(&self, raw: &str) -> Result<Review> {
        let r: Reply = decode(raw)?;
        if r.session != self.0.session || r.revision != self.0.revision {
            return Err("Review expired.");
        }
        if !text(&r.name, 128)
            || self.0.name.as_ref().is_some_and(|n| *n != r.name)
            || r.items.len() > 32
            || r.missing.len() > 12
            || r.missing.iter().any(|s| !text(s, 512))
            || r.items.is_empty() && r.missing.is_empty()
        {
            return Err("Check the name, item count and missing evidence.");
        }
        let mut keys = HashSet::new();
        for item in &r.items {
            check_item(&item.key, &item.role, item.kind, &item.measure)?;
            if !keys.insert(item.key.as_str())
                || !text(&item.reason, 512)
                || !item.caution.is_empty() && !text(&item.caution, 512)
            {
                return Err("Duplicate item or invalid explanation.");
            }
            if let Some(targets) = &self.0.targets
                && !targets.iter().any(|t| {
                    t.key == item.key
                        && t.kind == item.kind
                        && t.role == item.role
                        && item.measure.iter().all(|m| t.measure.contains(m))
                })
            {
                return Err("Item outside approved scope.");
            }
            let mut used = HashSet::new();
            if item.evidence.is_empty()
                || item.evidence.iter().any(|e| {
                    let [x, y, w, h] = e.bounds;
                    !used.insert(&e.sample)
                        || !self.samples().iter().any(|s| s.id == e.sample)
                        || !(x >= 0. && y >= 0. && w > 0. && h > 0. && x + w <= 1. && y + h <= 1.)
                })
            {
                return Err("Select an in-frame region on each approved sample.");
            }
        }
        if let Some(q) = &r.question {
            let mut choices = HashSet::new();
            if !text(&q.text, 512)
                || q.options.len() < 2
                || q.options
                    .iter()
                    .any(|key| !keys.contains(key.as_str()) || !choices.insert(key))
            {
                return Err("Link the question to distinct candidates.");
            }
        }
        Ok(Review {
            mode: self.0.mode,
            name: r.name,
            items: r.items,
            question: r.question,
            missing: r.missing,
        })
    }
}
pub mod local;
