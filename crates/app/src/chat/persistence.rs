//! Keep the original slots so that indexes still refer to the same conversations.
use super::{Agent, BTreeMap, Conversation, Deserialize, Request, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Entry {
    Known(Box<Conversation>),
    Unknown(Value),
}

impl Default for Entry {
    fn default() -> Self {
        Self::Known(Box::default())
    }
}

impl Entry {
    pub(super) fn known(&self) -> Option<&Conversation> {
        match self {
            Self::Known(chat) => Some(chat),
            Self::Unknown(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chats {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workflows: Vec<crate::workflow::Workflow>,
    pub(super) all: Vec<Entry>,
    pub(super) open: usize,
    #[serde(default, skip_serializing)]
    waiting: Vec<Request>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
    #[serde(skip)]
    recovery: Option<PathBuf>,
}

impl Default for Chats {
    fn default() -> Self {
        Self {
            all: vec![Entry::default()],
            open: 0,
            workflows: vec![],
            waiting: vec![],
            extra: BTreeMap::new(),
            recovery: None,
        }
    }
}

impl Chats {
    pub const FILE: &str = "chat.json";

    pub fn keep_cli_sessions(&mut self, belongs: impl Fn(Agent, &str) -> bool) {
        for entry in &mut self.all {
            if let Entry::Known(chat) = entry {
                chat.sessions.retain(|&agent, session| {
                    agent == Agent::Emotion || belongs(agent, &session.id)
                });
            }
        }
    }

    fn read_file(folder: &Path) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        crate::file_access::open_file(&folder.join(Self::FILE))?.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    pub fn load(folder: &Path) -> Self {
        match Self::read_file(folder) {
            Ok(bytes) => {
                if let Ok(chats) = Self::parse(&bytes) {
                    return chats;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(e) => tracing::warn!(%e,"cannot read conversations"),
        }
        Self {
            recovery: Some(folder.to_owned()),
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub fn read(json: Option<Vec<u8>>) -> Self {
        json.and_then(|bytes| Self::parse(&bytes).ok())
            .unwrap_or_default()
    }

    fn parse(bytes: &[u8]) -> serde_json::Result<Self> {
        let mut chats: Self = serde_json::from_slice(bytes)?;
        if !matches!(chats.all.get(chats.open), Some(Entry::Known(_))) {
            chats.open = chats
                .all
                .iter()
                .rposition(|c| c.known().is_some())
                .unwrap_or_else(|| {
                    chats.all.push(Entry::default());
                    chats.all.len() - 1
                });
        }
        let old = std::mem::take(&mut chats.waiting);
        chats.now_mut().waiting.extend(old);
        Ok(chats)
    }

    pub fn hidden(&self) -> usize {
        self.all.iter().filter(|e| e.known().is_none()).count()
    }

    pub fn encode(&mut self) -> io::Result<Vec<u8>> {
        let json = serde_json::to_vec(self)?;
        // Do not queue a replacement until the original is safely out of its way.
        if let Some(folder) = &self.recovery {
            let cache = folder.join(".cache");
            if !cache.exists() {
                fs::create_dir(&cache)?;
            }
            if cache.is_symlink() {
                return Err(io::Error::other("linked project cache"));
            }
            let mut backup = tempfile::NamedTempFile::new_in(&cache)?;
            backup.write_all(&Self::read_file(folder)?)?;
            backup.as_file().sync_all()?;
            backup.persist(cache.join("chat.json.bak"))?;
            self.recovery = None;
        }
        Ok(json)
    }
}

pub(super) fn agent<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Agent, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).unwrap_or_default())
}

pub(super) fn models<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(
    d: D,
) -> Result<BTreeMap<Agent, T>, D::Error> {
    let saved = BTreeMap::<String, Value>::deserialize(d)?;
    Ok(saved
        .into_iter()
        .filter_map(|(name, model)| {
            Some((
                serde_json::from_value(Value::String(name)).ok()?,
                serde_json::from_value(model).ok()?,
            ))
        })
        .collect())
}
