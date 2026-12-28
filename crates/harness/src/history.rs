//! One file per conversation. Images last only for the current turn.
use std::borrow::Cow;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::{fs, io};

use emotion_agent::Failure;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    pictures,
    session::{OMITTED, Session},
};

/// A fresh UUID for one submission. Only a confirmed missing call may reuse it.
pub fn key() -> String {
    Uuid::new_v4().to_string()
}

fn path(folder: &Path, id: &str) -> io::Result<PathBuf> {
    if id.is_empty() || id.len() > 80 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut dir = folder.to_owned();
    for part in [".cache", "emotion"] {
        dir.push(part);
        match fs::create_dir(&dir) {
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists && dir.symlink_metadata()?.is_dir() => {
            }
            result => result?,
        }
    }
    let path = dir.join(format!("{id}.json"));
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => Ok(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(path),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

pub fn load(folder: &Path, id: &str) -> Result<Session, Failure> {
    read(folder, id, false)
}
pub fn read(folder: &Path, id: &str, resume: bool) -> Result<Session, Failure> {
    let bytes = path(folder, id)
        .and_then(fs::read)
        .map_err(|_| Failure::SessionGone)?;
    let mut session: Session = serde_json::from_slice(&bytes).map_err(|_| Failure::SessionGone)?;
    session.project.scenes.clone_from(&session.scenes);
    if session.version != 1 || session.project.check().is_err() {
        return Err(Failure::SessionGone);
    }
    let messages = &session.last;
    if messages.first().is_none_or(|m| m["role"] != "user") {
        return Err(Failure::SessionGone);
    }
    let mut pending = VecDeque::new();
    for m in messages {
        if let Some(id) = pending.pop_front() {
            if m["role"] != "tool" || m["tool_call_id"] != id || !m["content"].is_string() {
                return Err(Failure::SessionGone);
            }
            continue;
        }
        match m["role"].as_str() {
            Some("user") if m["content"].is_string() => {}
            Some("assistant") if crate::wire::valid_message(m) => {
                if let Some(calls) = m["tool_calls"].as_array() {
                    for call in calls {
                        pending.push_back(call["id"].as_str().ok_or(Failure::SessionGone)?)
                    }
                }
            }
            _ => return Err(Failure::SessionGone),
        }
    }
    if !pending.is_empty() && !resume {
        return Err(Failure::SessionGone);
    }
    let repairs=pending.into_iter().map(|id|json!({"role":"tool","tool_call_id":id,"content":"Interrupted. Result unknown. Do not repeat this action. Inspect the current project."})).collect::<Vec<_>>();
    session.last.extend(repairs);
    Ok(session)
}

pub fn save(folder: &Path, id: &str, session: &Session) -> io::Result<()> {
    let path = path(folder, id)?;
    let file = tempfile::NamedTempFile::new_in(
        path.parent()
            .expect("the session file is inside the cache directory"),
    )?;
    use std::io::Write;
    (&file).write_all(&serde_json::to_vec(session)?)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}
// Preserve the tool envelope so each assistant call still has exactly one result.
pub fn shorten(messages: &mut Vec<Value>) {
    messages.retain_mut(|message| match pictures::text_only(message) {
        None => false,
        Some(Cow::Borrowed(_)) => true,
        Some(Cow::Owned(text)) => {
            *message = text;
            true
        }
    });
    let count = messages
        .iter()
        .filter(|m| m["role"] == "tool")
        .count()
        .div_ceil(2);
    for m in messages
        .iter_mut()
        .filter(|m| m["role"] == "tool")
        .take(count)
    {
        m["content"] = json!(OMITTED)
    }
}
