//! Managed generation has no provider target, model, credential or price override.
//! Task::Image remains read-only for the personal queue's legacy journal.
use crate::Answer;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    #[serde(rename = "speech.generate.v1")]
    Speech,
    #[serde(rename = "image.generate.v1")]
    Image,
    #[serde(rename = "image.edit.v1")]
    EditImage,
    #[serde(rename = "video.generate.v1")]
    Video,
    #[serde(rename = "video.edit.v1")]
    EditVideo,
    #[serde(rename = "video.extend.v1")]
    Extend,
}
impl Operation {
    pub fn video(self) -> bool {
        matches!(self, Self::Video | Self::EditVideo | Self::Extend)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Speech => "Voiceover",
            Self::Image => "Create image",
            Self::EditImage => "Edit image",
            Self::Video => "Create video",
            Self::EditVideo => "Edit video",
            Self::Extend => "Extend video",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    Reference,
    First,
    Last,
    Source,
    VideoReference,
}
impl Role {
    pub fn video(self) -> bool {
        matches!(self, Self::Source | Self::VideoReference)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Reference => "Reference",
            Self::First => "First frame",
            Self::Last => "Last frame",
            Self::Source => "Source",
            Self::VideoReference => "Video reference",
        }
    }
}

/// Only a one-based position in the user's frozen list. No paths, URLs or backend IDs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub reference: usize,
    pub role: Role,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Intent {
    pub capability: Operation,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<Pin>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub capability: String,
    pub quality: String,
    pub is_default: bool,
    pub aspect_ratios: Vec<String>,
    pub resolutions: Vec<String>,
    pub durations_ms: Vec<u32>,
    pub max_references: usize,
    #[serde(default = "one")]
    pub max_count: u32,
    #[serde(default)]
    pub roles: Vec<Role>,
    pub allow_audio: bool,
}
fn one() -> u32 {
    1
}
impl Item {
    pub fn op(&self) -> Option<Operation> {
        serde_json::from_value(self.capability.clone().into()).ok()
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Catalog {
    pub items: Vec<Item>,
}

// The current speech contract exposes these three stable voice IDs.
// Never read aliases, voice IDs or targets from a personal connection.
pub const VOICES: [&str; 3] = ["alloy", "echo", "nova"];

impl Catalog {
    /// The wire request needs a duration when the selected model publishes
    /// a duration list. Manual and Chat use the same first displayed choice.
    pub fn default_duration(&self, intent: &mut Intent) {
        if intent.capability.video() && intent.duration_ms.is_none() {
            intent.duration_ms = self
                .selected(intent)
                .and_then(|item| item.durations_ms.first().copied());
        }
    }

    pub fn speech(&self) -> Option<&Item> {
        let mut items = self
            .items
            .iter()
            .filter(|i| i.op() == Some(Operation::Speech) && i.is_default);
        let item = items.next()?;
        (items.next().is_none()
            && item.max_references == 0
            && item.roles.is_empty()
            && item.max_count == 1
            && !item.allow_audio
            && item.durations_ms.is_empty()
            && item.aspect_ratios.is_empty()
            && item.resolutions.is_empty())
        .then_some(item)
    }
    pub fn selected(&self, intent: &Intent) -> Option<&Item> {
        self.items.iter().find(|i| {
            i.op() == Some(intent.capability)
                && intent
                    .quality
                    .as_ref()
                    .map_or(i.is_default, |q| q == &i.quality)
        })
    }
    pub fn validate(&self, intent: &Intent, audio: bool) -> Answer<&Item> {
        let unsupported = "Choose a published quality and compatible options.";
        if intent.capability == Operation::Speech {
            let item = self.speech().ok_or(unsupported)?;
            if intent.prompt.trim().is_empty() || intent.prompt.encode_utf16().count() > 4096 {
                return Err("Enter 1–4,096 characters of narration.".into());
            }
            if audio
                || intent.voice.as_deref().is_none_or(|v| !VOICES.contains(&v))
                || intent.quality.is_some()
                || intent.duration_ms.is_some()
                || intent.resolution.is_some()
                || intent.aspect_ratio.is_some()
                || intent.count.is_some()
                || !intent.references.is_empty()
            {
                return Err(unsupported.into());
            }
            return Ok(item);
        }
        if intent.voice.is_some() {
            return Err(unsupported.into());
        }
        let item = self.selected(intent).ok_or(unsupported)?;
        if intent.prompt.trim().is_empty() || intent.prompt.chars().count() > 16000 {
            return Err("Describe what to generate in 1–16,000 characters.".into());
        }
        if (audio && !item.allow_audio)
            || intent.count.is_some_and(|n| n == 0 || n > item.max_count)
            || intent
                .duration_ms
                .is_some_and(|n| !item.durations_ms.contains(&n))
            || intent
                .resolution
                .as_ref()
                .is_some_and(|s| !item.resolutions.contains(s))
            || intent
                .aspect_ratio
                .as_ref()
                .is_some_and(|s| !item.aspect_ratios.contains(s))
            || intent.references.len() > item.max_references
            || intent
                .references
                .iter()
                .any(|p| p.reference == 0 || !item.roles.contains(&p.role))
        {
            return Err(unsupported.into());
        }
        let count = |role| intent.references.iter().filter(|p| p.role == role).count();
        let (first, last, source) = (count(Role::First), count(Role::Last), count(Role::Source));
        if first > 1
            || last > first
            || source > 1
            || (intent.capability != Operation::EditImage
                && source
                    != usize::from(matches!(
                        intent.capability,
                        Operation::EditVideo | Operation::Extend
                    )))
            || (intent.capability == Operation::EditImage && intent.references.is_empty())
        {
            return Err(
                "Check the source and frame roles. A last frame needs a first frame.".into(),
            );
        }
        Ok(item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn video_uses_the_first_published_duration_only_if_omitted() {
        let item = |quality, default, durations: &[u32]| {
            serde_json::json!({
                "capability":"video.generate.v1", "quality":quality, "isDefault":default,
                "aspectRatios":[], "resolutions":[], "durationsMs":durations,
                "maxReferences":0, "allowAudio":false
            })
        };
        let catalog: Catalog = serde_json::from_value(serde_json::json!({
            "items":[item("High", false, &[6000]), item("Standard", true, &[5000, 3000])]
        }))
        .unwrap();
        let mut intent: Intent = serde_json::from_value(serde_json::json!({
            "capability":"video.generate.v1","prompt":"Waves"
        }))
        .unwrap();
        catalog.default_duration(&mut intent);
        assert_eq!(intent.duration_ms, Some(5000));
        intent.duration_ms = Some(3000);
        catalog.default_duration(&mut intent);
        assert_eq!(intent.duration_ms, Some(3000));
        intent.quality = Some("High".into());
        catalog.default_duration(&mut intent);
        assert!(catalog.validate(&intent, false).is_err());
        intent.duration_ms = None;
        catalog.default_duration(&mut intent);
        assert_eq!(intent.duration_ms, Some(6000));
    }

    #[test]
    fn agent_cannot_override_billing_or_address_files() {
        let mut x = serde_json::json!({"capability":"video.generate.v1","prompt":"Waves"});
        for name in [
            "model",
            "provider",
            "price",
            "budget",
            "account",
            "requestKey",
            "paid",
            "includeAudio",
            "url",
            "assetId",
            "retries",
        ] {
            x[name] = "untrusted".into();
            assert!(serde_json::from_value::<Intent>(x.clone()).is_err());
            x.as_object_mut().unwrap().remove(name);
        }
        x["references"] = serde_json::json!([{"reference":1,"role":"first","file":"/private"}]);
        assert!(serde_json::from_value::<Intent>(x).is_err());
    }
}
