//! Serializable contracts shared by desktop, CLI, adapters and the queue. No secrets.
use serde::{Deserialize, Serialize};
pub mod visual;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub type Answer<T> = Result<T, String>;
pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum Task {
    #[serde(rename = "speech.generate.v1")]
    Speech,
    #[serde(rename = "dialogue.generate.v1")]
    Dialogue,
    #[serde(rename = "sound.generate.v1")]
    Sound,
    #[serde(rename = "music.generate.v1")]
    Music,
    // Read old journal entries without offering or dispatching these tasks.
    #[serde(rename = "image.generate.v1")]
    Image,
    #[serde(rename = "audio.analyze.v1")]
    Analyze,
    #[serde(rename = "audio.transcribe.v1")]
    Transcribe,
    #[serde(rename = "audio.align.v1")]
    Align,
}
impl Task {
    pub const ALL: [Self; 6] = [
        Self::Speech,
        Self::Dialogue,
        Self::Sound,
        Self::Music,
        Self::Transcribe,
        Self::Align,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::Speech => "Generate speech",
            Self::Dialogue => "Generate dialogue",
            Self::Sound => "Sound effects",
            Self::Music => "Generate music",
            Self::Image => "Generate image",
            Self::Analyze => "Analyze audio",
            Self::Transcribe => "Transcribe audio",
            Self::Align => "Align transcript",
        }
    }
    pub fn input_audio(self) -> bool {
        matches!(self, Self::Analyze | Self::Transcribe | Self::Align)
    }
    pub fn generates_audio(self) -> bool {
        matches!(
            self,
            Self::Speech | Self::Dialogue | Self::Sound | Self::Music
        )
    }
    pub fn schema(self) -> &'static str {
        match self {
            Self::Speech => "text, optional voice (voice ID or @alias), optional timing",
            Self::Dialogue => "turns: [{voice, text}, ...], optional timing",
            Self::Sound => "text, duration_ms 500..30000",
            Self::Music => "text, duration_ms 3000..600000",
            Self::Image => "text",
            Self::Analyze => "asset (project audio ID), text (question)",
            Self::Transcribe => "asset (project audio ID)",
            Self::Align => "asset (project audio ID), text (exact transcript)",
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Target {
    pub provider: String,
    pub connection: String,
    pub model: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub voice: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    pub text: String,
    pub voice: String,
    pub turns: Vec<Turn>,
    pub asset: String,
    pub duration_ms: u32,
    pub timing: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub capability: Task,
    pub input: Input,
    #[serde(default)]
    pub target: Target,
    #[serde(default)]
    pub at_ms: u32,
    #[serde(default)]
    pub after: Option<usize>,
    #[serde(default)]
    pub fresh: bool,
}
impl Request {
    pub fn validate(&self) -> Answer<()> {
        let i = &self.input;
        let t = self.capability;
        if !Task::ALL.contains(&t) {
            return Err("This task is no longer available.".into());
        }
        if i.text.len() > 32_000
            || i.turns.len() > 100
            || self.at_ms > 86_400_000
            || i.turns
                .iter()
                .any(|x| x.text.trim().is_empty() || x.text.len() > 8000 || x.voice.is_empty())
            || i.turns.iter().map(|x| x.text.len()).sum::<usize>() > 32_000
            || (t == Task::Dialogue) == i.turns.is_empty()
            || matches!(t, Task::Dialogue | Task::Transcribe) != i.text.trim().is_empty()
            || (t == Task::Speech) == i.voice.is_empty()
            || t.input_audio() == i.asset.is_empty()
            || (i.timing && !matches!(t, Task::Speech | Task::Dialogue))
            || match t {
                Task::Sound => !(500..=30000).contains(&i.duration_ms),
                Task::Music => !(3000..=600000).contains(&i.duration_ms),
                _ => i.duration_ms != 0,
            }
        {
            return Err(format!("{} needs {}", t.title(), t.schema()));
        }
        Ok(())
    }
    pub fn estimate(&self) -> String {
        let i = &self.input;
        match self.capability {
            Task::Sound | Task::Music => format!("{} ms", i.duration_ms),
            Task::Image => "1 image".into(),
            t if t.input_audio() => "1 audio upload".into(),
            _ => format!(
                "{} characters",
                i.text.chars().count()
                    + i.turns
                        .iter()
                        .map(|x| x.text.chars().count())
                        .sum::<usize>()
            ),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Offer {
    pub task: Task,
    pub model: String,
    pub timing: bool,
    pub max_speakers: usize,
}
impl Offer {
    pub fn new(task: Task, model: &str, timing: bool, max_speakers: usize) -> Self {
        Self {
            task,
            model: model.into(),
            timing,
            max_speakers,
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Catalog {
    pub offers: Vec<Offer>,
    pub voices: BTreeMap<String, String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Account {
    pub provider: String,
    pub id: String,
    pub label: String,
    pub catalog: Catalog,
    pub disabled: BTreeSet<Task>,
    pub enabled: bool,
    /// Revision of this connection, never derived from key material.
    pub revision: String,
    pub request_limit: u32,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Binding {
    pub connection: String,
    pub voice: String,
}
pub const EMOTION: &str = "emotion";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpeechSource {
    #[default]
    Auto,
    Emotion,
    Personal,
    Off,
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub accounts: Vec<Account>,
    pub speech_source: SpeechSource,
    /// Rebuilt from this session's verified catalog. Never restore authorization from disk.
    #[serde(skip)]
    pub managed: Option<Account>,
    pub defaults: BTreeMap<Task, Target>,
    pub projects: BTreeMap<String, BTreeMap<Task, Target>>,
    pub characters: BTreeMap<String, Binding>,
    pub project_limit: u32,
}
fn matches_target(t: &Target, a: &Account, o: &Offer) -> bool {
    (t.connection.is_empty() || t.connection == a.id)
        && (t.provider.is_empty() || t.provider == a.provider)
        && (t.model.is_empty() || t.model == o.model)
}

impl Config {
    pub fn account(&self, id: &str) -> Option<&Account> {
        self.managed
            .iter()
            .chain(&self.accounts)
            .find(|a| a.id == id)
    }
    /// Shared by the menu, discovery and submission. Never expose retired tasks.
    pub fn offers(&self, task: Task) -> impl Iterator<Item = (&Account, &Offer)> {
        self.managed
            .iter()
            .chain(&self.accounts)
            .filter(move |a| Task::ALL.contains(&task) && a.enabled && !a.disabled.contains(&task))
            .filter(move |a| {
                !matches!(task, Task::Speech | Task::Dialogue)
                    || match self.speech_source {
                        SpeechSource::Auto => true,
                        SpeechSource::Emotion => a.id == EMOTION,
                        SpeechSource::Personal => a.id != EMOTION,
                        SpeechSource::Off => false,
                    }
            })
            .flat_map(move |a| {
                a.catalog
                    .offers
                    .iter()
                    .filter(move |o| o.task == task)
                    .map(move |o| (a, o))
            })
    }

    fn preferences(&self, project: &str, task: Task) -> impl Iterator<Item = &Target> {
        self.projects
            .get(project)
            .and_then(|m| m.get(&task))
            .into_iter()
            .chain(self.defaults.get(&task))
    }

    /// Complete only unspecified narration. Preserve every explicit voice or account.
    pub fn select_voice(
        &self,
        project: &str,
        req: &mut Request,
        selected: (&str, &str),
    ) -> Answer<()> {
        if req.capability != Task::Speech || !req.input.voice.is_empty() {
            return Ok(());
        }
        let (a, _) = self
            .offers(Task::Speech)
            .filter(|(a, o)| {
                matches_target(&req.target, a, o)
                    && !a.catalog.voices.is_empty()
                    && (!req.input.timing || o.timing)
            })
            .min_by_key(|(a, o)| {
                self.preferences(project, Task::Speech)
                    .position(|t| matches_target(t, a, o))
                    .unwrap_or(usize::MAX)
            })
            .ok_or("No enabled speech model. Check Voice & Audio.")?;
        req.target.connection.clone_from(&a.id);
        req.input.voice = if selected.0 == a.id && a.catalog.voices.contains_key(selected.1) {
            selected.1.to_owned()
        } else {
            a.catalog.voices.first_key_value().unwrap().0.clone()
        };
        Ok(())
    }

    pub fn resolve(&self, project: &str, mut req: Request) -> Answer<(Request, String)> {
        req.validate()?;
        let task = req.capability;
        let mut pinned = req.target.connection.clone();
        for voice in std::iter::once(&mut req.input.voice)
            .chain(req.input.turns.iter_mut().map(|x| &mut x.voice))
        {
            if let Some(name) = voice.strip_prefix('@') {
                let b = self.characters.get(name).ok_or("Unknown character voice")?;
                if !pinned.is_empty() && pinned != b.connection {
                    return Err("Conflicting voice accounts".into());
                }
                pinned.clone_from(&b.connection);
                voice.clone_from(&b.voice);
            }
        }
        let voices: BTreeSet<_> = std::iter::once(req.input.voice.as_str())
            .chain(req.input.turns.iter().map(|x| x.voice.as_str()))
            .filter(|s| !s.is_empty())
            .collect();
        // Explicit targets and pinned characters are constraints, including on re-dispatch.
        // Defaults only rank compatible offers. Never relax a user-specified field.
        let mut choices = self
            .offers(task)
            .filter(|(a, o)| {
                matches_target(&req.target, a, o)
                    && (pinned.is_empty() || pinned == a.id)
                    && voices.iter().all(|v| a.catalog.voices.contains_key(*v))
                    && (!req.input.timing || o.timing)
                    && voices.len() <= o.max_speakers
            })
            .map(|(a, o)| {
                let priority = self
                    .preferences(project, task)
                    .position(|t| matches_target(t, a, o))
                    .unwrap_or(usize::MAX);
                (priority, a, o)
            })
            .collect::<Vec<_>>();
        choices.sort_by_key(|(priority, _, _)| *priority);
        let &(priority, a, o) = choices
            .first()
            .ok_or("No compatible enabled account, model or voice. Check Voice & Audio.")?;
        if !voices.is_empty()
            && choices
                .iter()
                .any(|(p, b, _)| *p == priority && b.id != a.id)
        {
            return Err("Ambiguous voice. Select a connection or pin a character.".into());
        }
        req.target = Target {
            provider: a.provider.clone(),
            connection: a.id.clone(),
            model: o.model.clone(),
        };
        Ok((req, a.revision.clone()))
    }
}

pub struct Audio {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}
#[derive(Default)]
pub struct Output {
    pub file: Option<(&'static str, Vec<u8>)>,
    pub text: String,
    pub captions: String,
    pub usage: BTreeMap<String, u64>,
    pub request_id: String,
}
pub trait Adapter: Sync {
    fn id(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn discover(&self, key: &str) -> Answer<Catalog>;
    fn validate(&self, req: &Request) -> Answer<()> {
        req.validate()
    }
    fn generate(&self, key: &str, req: &Request, audio: Option<Audio>) -> Answer<Output>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn account(id: &str, timing: bool) -> Account {
        Account {
            provider: "demo".into(),
            id: id.into(),
            label: "Same label".into(),
            enabled: true,
            revision: id.into(),
            disabled: Default::default(),
            request_limit: 0,
            catalog: Catalog {
                offers: vec![Offer::new(Task::Speech, "model", timing, 1)],
                voices: BTreeMap::from([("voice".into(), "Lan".into())]),
            },
        }
    }
    fn request() -> Request {
        serde_json::from_value(
            json!({"capability":"speech.generate.v1","input":{"voice":"voice","text":"Xin chào!"}}),
        )
        .unwrap()
    }
    #[test]
    fn voice_source_switches_live_and_never_persists_service_access() {
        let mut c = Config {
            accounts: vec![account("key", true)],
            managed: Some(account(EMOTION, false)),
            ..Default::default()
        };
        let chosen = |c: &Config| -> Answer<String> {
            let mut r = request();
            r.input.voice.clear();
            c.select_voice("p", &mut r, ("key", "voice"))?;
            Ok(c.resolve("p", r)?.0.target.connection)
        };
        assert_eq!(chosen(&c).unwrap(), EMOTION);
        c.defaults.insert(
            Task::Speech,
            Target {
                connection: "key".into(),
                ..Default::default()
            },
        );
        assert_eq!(chosen(&c).unwrap(), "key");
        c.speech_source = SpeechSource::Emotion;
        assert_eq!(chosen(&c).unwrap(), EMOTION);
        let mut personal = request();
        personal.target.connection = "key".into();
        assert!(c.resolve("p", personal.clone()).is_err());
        c.speech_source = SpeechSource::Personal;
        assert_eq!(chosen(&c).unwrap(), "key");
        c.accounts[0].enabled = false;
        assert!(chosen(&c).is_err());
        c.accounts[0].enabled = true;
        assert_eq!(chosen(&c).unwrap(), "key");
        c.speech_source = SpeechSource::Off;
        assert!(chosen(&c).is_err());
        assert!(c.resolve("p", personal).is_err());
        let saved: Config = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
        assert_eq!(saved.speech_source, SpeechSource::Off);
        assert!(saved.managed.is_none());
        let legacy: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.speech_source, SpeechSource::Auto);
    }

    #[test]
    fn unavailable_defaults_fall_back_but_explicit_choices_are_strict() {
        let mut c = Config::default();
        let mut a = account("a", false);
        a.provider = "gemini".into();
        let mut b = account("b", true);
        b.provider = "elevenlabs".into();
        c.accounts = vec![a, b];
        let dest = |id: &str| Target {
            connection: id.into(),
            ..Default::default()
        };
        c.projects
            .insert("p".into(), BTreeMap::from([(Task::Speech, dest("a"))]));
        c.defaults.insert(Task::Speech, dest("b"));
        let mut r = request();
        r.input.timing = true;
        assert_eq!(c.resolve("p", r.clone()).unwrap().0.target.connection, "b");
        r.target.provider = "gemini".into();
        assert!(c.resolve("p", r.clone()).is_err());
        r.input.timing = false;
        assert_eq!(
            c.resolve("other", r.clone()).unwrap().0.target.connection,
            "a"
        );
        c.accounts[0].enabled = false;
        assert!(c.resolve("p", r).is_err());
        c.defaults.clear();
        assert_eq!(c.resolve("p", request()).unwrap().0.target.connection, "b");
        assert_eq!(c.offers(Task::Speech).count(), 1);
        assert_eq!(c.offers(Task::Image).count(), 0);
    }

    #[test]
    fn routing_respects_scopes_character_and_required_features() {
        let mut c = Config {
            accounts: vec![account("a", false), account("b", true)],
            ..Default::default()
        };
        assert!(c.resolve("film", request()).is_err());
        let dest = |id: &str| Target {
            connection: id.into(),
            ..Default::default()
        };
        c.defaults.insert(Task::Speech, dest("a"));
        c.projects
            .insert("film".into(), BTreeMap::from([(Task::Speech, dest("b"))]));
        assert_eq!(
            c.resolve("another", request()).unwrap().0.target.connection,
            "a"
        );
        assert_eq!(
            c.resolve("film", request()).unwrap().0.target.connection,
            "b"
        );
        let mut r = request();
        r.target = dest("a");
        r.input.timing = true;
        assert!(c.resolve("film", r.clone()).is_err());
        c.characters.insert(
            "Lan".into(),
            Binding {
                connection: "b".into(),
                voice: "voice".into(),
            },
        );
        r.input.voice = "@Lan".into();
        assert!(c.resolve("film", r.clone()).is_err());
        r.target = Target::default();
        assert_eq!(
            c.resolve("another", r.clone()).unwrap().0.input.voice,
            "voice"
        );
        c.accounts[1].disabled.insert(Task::Speech);
        assert!(c.resolve("film", r).is_err())
    }
    #[test]
    fn strict_input_has_no_key_url_path_or_approval() {
        for key in ["api_key", "url", "approved", "file", "shell"] {
            let mut v = serde_json::to_value(request()).unwrap();
            v[key] = json!("no");
            assert!(serde_json::from_value::<Request>(v).is_err());
        }
        let mut r = request();
        r.input.asset = "id".into();
        assert!(r.validate().is_err());
        r.capability = Task::Sound;
        r.input = Input {
            text: "rain".into(),
            duration_ms: 499,
            ..Default::default()
        };
        assert!(r.validate().is_err());
        r.input.duration_ms = 500;
        assert!(r.validate().is_ok());
    }
}
