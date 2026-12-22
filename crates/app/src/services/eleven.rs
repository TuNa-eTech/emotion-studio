//! Only public catalog metadata and the chosen voice belong in preferences.
use super::{REJECTED, client, failure};
use crate::chat_local::Options;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub languages: usize,
    pub vietnamese: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Speech {
    pub models: Vec<Model>,
    // The first selected model is active, including in the one-use chat review.
    pub selected: Vec<String>,
    pub voice_name: String,
}

impl Speech {
    pub fn model(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|m| m.id == id)
    }
    pub fn select(&mut self, id: &str, active: bool) {
        if self.model(id).is_none() {
            return;
        }
        let selected = self.selected.iter().any(|v| v == id);
        if selected && self.selected.len() == 1 {
            return;
        }
        self.selected.retain(|v| v != id);
        if active {
            self.selected.insert(0, id.into())
        } else if !selected {
            self.selected.push(id.into())
        }
    }
}

#[derive(Deserialize)]
struct RawModel {
    model_id: String,
    name: Option<String>,
    #[serde(default)]
    can_do_text_to_speech: bool,
    languages: Option<Vec<Language>>,
}
#[derive(Deserialize)]
struct Language {
    language_id: String,
}

#[derive(Clone, Deserialize)]
pub struct Voice {
    pub voice_id: String,
    pub name: Option<String>,
}
impl Voice {
    pub fn label(&self) -> &str {
        self.name
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(&self.voice_id)
    }
}
#[derive(Deserialize)]
struct Page {
    voices: Vec<Voice>,
    #[serde(default)]
    has_more: bool,
    next_page_token: Option<String>,
}
pub struct Catalog {
    pub models: Vec<Model>,
    pub voices: Vec<Voice>,
    pub warning: Option<String>,
}

pub fn valid_id(s: &str) -> bool {
    (4..=128).contains(&s.len())
        && s.bytes()
            .all(|v| v.is_ascii_alphanumeric() || matches!(v, b'_' | b'-'))
}

impl Options {
    pub fn model_name(&self) -> &str {
        self.speech
            .model(self.voice_model())
            .map_or_else(|| self.voice_model(), |m| &m.name)
    }
    pub fn voice_name(&self) -> &str {
        if self.speech.voice_name.is_empty() {
            &self.voice
        } else {
            &self.speech.voice_name
        }
    }
    pub fn use_voice(&mut self, voice: &Voice) {
        self.voice.clone_from(&voice.voice_id);
        self.speech.voice_name = voice.label().to_owned();
    }
    pub fn apply_catalog(&mut self, catalog: &Catalog, replacing: bool) {
        let previous = self.voice_model().to_owned();
        let s = &mut self.speech;
        s.models.clone_from(&catalog.models);
        s.selected.retain(|id| s.models.iter().any(|m| &m.id == id));
        if s.selected.is_empty() {
            let default = s
                .model(&previous)
                .or_else(|| s.model("eleven_multilingual_v2"))
                .unwrap_or(&s.models[0]);
            s.selected.push(default.id.clone());
        }
        if let Some(voice) = catalog.voices.iter().find(|v| v.voice_id == self.voice) {
            self.use_voice(voice)
        } else if replacing
            || self.voice.is_empty()
            || (catalog.warning.is_none() && !s.voice_name.is_empty())
        {
            self.voice.clear();
            self.speech.voice_name.clear();
            if let Some(first) = catalog.voices.first() {
                self.use_voice(first)
            }
        }
        self.eleven = true;
    }
}

fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, String> {
    serde_json::from_slice(body)
        .map_err(|_| "Unexpected response from ElevenLabs. Refresh to try again.".into())
}

fn catalog(
    mut request: impl FnMut(&str, Option<&str>) -> Result<Vec<u8>, String>,
) -> Result<Catalog, String> {
    // Public catalog responses alone do not establish that a key is valid.
    request("v1/user", None)?;
    let raw: Vec<RawModel> = decode(&request("v1/models", None)?)?;
    let mut models = Vec::new();
    for m in raw {
        if !m.can_do_text_to_speech
            || !valid_id(&m.model_id)
            || models.iter().any(|v: &Model| v.id == m.model_id)
        {
            continue;
        }
        let languages = m.languages.unwrap_or_default();
        models.push(Model {
            name: m
                .name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| m.model_id.clone()),
            id: m.model_id,
            languages: languages.len(),
            vietnamese: languages.iter().any(|l| l.language_id == "vi"),
        })
    }
    if models.is_empty() {
        return Err("No text-to-speech models available. Check Models read access.".into());
    }
    let mut items = Catalog {
        models,
        voices: vec![],
        warning: None,
    };
    let mut cursor = None;
    let mut seen = std::collections::HashSet::new();
    loop {
        let page: Page =
            match request("v2/voices", cursor.as_deref()).and_then(|bytes| decode(&bytes)) {
                Ok(page) => page,
                Err(e) if e == REJECTED => return Err(e),
                Err(e) => {
                    items.warning = Some(format!(
                        "Could not load all voices. {e} You can enter a Voice ID."
                    ));
                    break;
                }
            };
        for v in page.voices {
            if valid_id(&v.voice_id) && !items.voices.iter().any(|old| old.voice_id == v.voice_id) {
                items.voices.push(v)
            }
        }
        if !page.has_more {
            break;
        }
        cursor = page
            .next_page_token
            .filter(|c| !c.is_empty() && seen.insert(c.clone()));
        if cursor.is_none() || seen.len() >= 20 {
            items.warning =
                Some("Showing a partial list. Enter a Voice ID for any missing voice.".into());
            break;
        }
    }
    items
        .voices
        .sort_by_cached_key(|v| v.label().to_lowercase());
    Ok(items)
}

pub fn load(key: &str) -> Result<Catalog, String> {
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("Enter a valid ElevenLabs API key.".into());
    }
    let agent = client();
    catalog(|path, cursor| {
        let mut get = agent
            .get(format!("https://api.elevenlabs.io/{path}"))
            .header("xi-api-key", key);
        if path == "v2/voices" {
            get = get.query("page_size", "100");
        }
        if let Some(token) = cursor {
            get = get.query("next_page_token", token)
        }
        let mut response = get
            .config()
            .http_status_as_error(false)
            .build()
            .call()
            .map_err(|_| "Could not reach ElevenLabs. Check your connection.".to_string())?;
        let status = response.status();
        if !status.is_success() {
            let problem = response
                .body_mut()
                .with_config()
                .limit(16_384)
                .read_json::<serde_json::Value>()
                .ok();
            let reason = problem
                .as_ref()
                .and_then(|v| v.pointer("/detail/status"))
                .and_then(|v| v.as_str());
            if reason == Some("missing_permissions") {
                // A scoped key may read models and voices without permission to read billing data.
                if path == "v1/user" {
                    return Ok(vec![]);
                }
                return Err(format!(
                    "Enable {} read access for this key.",
                    if path == "v1/models" {
                        "Models"
                    } else {
                        "Voices"
                    }
                ));
            }
            return Err(failure(ureq::Error::StatusCode(status.as_u16())));
        }
        if path == "v1/user" {
            return Ok(vec![]);
        }
        response
            .body_mut()
            .with_config()
            .limit(8_000_000)
            .read_to_vec()
            .map_err(|_| "Could not read the ElevenLabs catalog.".to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::{can_preview, validate};
    const MODELS:&[u8]=br#"[
        {"model_id":"converted","name":"Voice change","can_do_text_to_speech":false},
        {"model_id":"eleven_v3","name":"Eleven v3","can_do_text_to_speech":true,"languages":[{"language_id":"vi"},{"language_id":"en"}]},
        {"model_id":"eleven_flash_v2_5","can_do_text_to_speech":true},
        {"model_id":"eleven_v3","can_do_text_to_speech":true},
        {"model_id":"../bad","can_do_text_to_speech":true}
    ]"#;
    fn fixture() -> Catalog {
        catalog(|path,token|Ok(match (path,token) {
            ("v1/user",None)=>vec![],
            ("v1/models",None)=>MODELS.to_vec(),
            ("v2/voices",None)=>br#"{"voices":[{"voice_id":"voice2","name":"Bella"}],"has_more":true,"next_page_token":"next"}"#.to_vec(),
            ("v2/voices",Some("next"))=>br#"{"voices":[{"voice_id":"voice1","name":"Alice"},{"voice_id":"voice2","name":"Bella"}],"has_more":false}"#.to_vec(),
            _=>panic!("unexpected catalog request")
        })).unwrap()
    }
    #[test]
    fn only_valid_speech_models_and_paginated_unique_voices_are_listed() {
        let c = fixture();
        assert_eq!(c.models.len(), 2);
        assert!(c.models[0].vietnamese);
        assert_eq!(c.models[0].languages, 2);
        assert_eq!(c.voices.len(), 2);
        assert_eq!(c.voices[0].label(), "Alice");
    }
    #[test]
    fn multi_selection_drives_one_active_model_and_survives_refresh_and_restart() {
        let c = fixture();
        let mut opt: Options =
            serde_json::from_str(r#"{"eleven":true,"fast_voice":true,"voice":"voice2"}"#).unwrap();
        opt.apply_catalog(&c, false);
        assert_eq!(opt.voice_model(), "eleven_flash_v2_5");
        assert_eq!(opt.voice_name(), "Bella");
        opt.speech.select("eleven_v3", false);
        opt.speech.select("eleven_v3", true);
        opt.speech.select("unknown", true);
        opt.use_voice(&c.voices[0]);
        assert_eq!(opt.speech.selected, ["eleven_v3", "eleven_flash_v2_5"]);
        let mut opt: Options = serde_json::from_str(&serde_json::to_string(&opt).unwrap()).unwrap();
        opt.apply_catalog(&fixture(), false);
        assert_eq!(opt.speech.selected.len(), 2);
        assert_eq!(opt.model_name(), "Eleven v3");
        assert_eq!(opt.voice_name(), "Alice");
        assert!(can_preview(&opt, "Thử giọng"));
        assert!(!can_preview(&opt, " "));
        assert!(!can_preview(&opt, &"â".repeat(241)));
        opt.speech.select("eleven_v3", false);
        opt.speech.select("eleven_flash_v2_5", false);
        assert_eq!(opt.speech.selected, ["eleven_flash_v2_5"]);
        opt.eleven = false;
        assert!(!can_preview(&opt, "Thử"));
    }
    #[test]
    fn restricted_voice_read_allows_manual_id_and_partial_catalog() {
        let c = catalog(|path, _| match path {
            "v1/user" => Ok(vec![]),
            "v1/models" => Ok(MODELS.to_vec()),
            _ => Err("Voices read permission required".into()),
        })
        .unwrap();
        assert!(c.warning.is_some());
        let mut opt = Options::default();
        opt.apply_catalog(&c, true);
        assert!(validate(&opt).is_err());
        opt.voice = "voice3".into();
        assert!(validate(&opt).is_ok());
    }
    #[test]
    fn invalid_key_and_empty_or_unreadable_catalog_block_replacement() {
        assert!(
            catalog(|p, _| {
                assert_eq!(p, "v1/user");
                Err(REJECTED.into())
            })
            .is_err()
        );
        for body in ["[]", "{", "[{}]"] {
            assert!(catalog(|_, _| Ok(body.as_bytes().to_vec())).is_err());
        }
    }
}
