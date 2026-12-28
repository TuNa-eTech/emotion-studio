//! User attachments and pictures returned by look use the same wire format.
use std::borrow::Cow;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::Picture;

/// A caption always travels immediately before its picture.
pub fn append(parts: &mut Vec<Value>, label: &str, picture: &Picture) -> Result<(), String> {
    if picture.bytes.len() > 2 * 1024 * 1024
        || !matches!(
            picture.mime.as_str(),
            "image/jpeg" | "image/png" | "image/webp"
        )
    {
        return Err("Use PNG, JPEG or WebP pictures of at most 2 MiB each.".into());
    }
    let data = STANDARD.encode(&picture.bytes);
    let url = format!("data:{};base64,{data}", picture.mime);
    parts.push(json!({"type":"text", "text":label}));
    parts.push(json!({"type":"image_url", "image_url":{"url":url}}));
    Ok(())
}

/// The person's words and the snapshot are one part, ahead of all captions.
pub fn user(
    mut text: String,
    pictures: &[(String, Picture)],
    vision: bool,
    limit: usize,
) -> Result<Value, String> {
    if pictures.is_empty() {
        return Ok(Value::String(text));
    }
    if !vision {
        let labels = pictures
            .iter()
            .map(|(label, _)| label.replace(['\r', '\n'], " "))
            .collect::<Vec<_>>()
            .join(", ");
        text.push_str("\nThe model cannot see these pictures: ");
        text.push_str(&labels);
        return Ok(Value::String(text));
    }
    if pictures.len() > limit {
        return Err(format!("Attach at most {limit} pictures to one message."));
    }
    let mut parts = vec![json!({"type":"text", "text":text})];
    for (label, picture) in pictures {
        append(&mut parts, label, picture)?;
    }
    Ok(Value::Array(parts))
}

fn parts(message: &Value) -> Option<&[Value]> {
    if message["role"] != "user" {
        return None;
    }
    message["content"].as_array().map(Vec::as_slice)
}

pub fn count(message: &Value) -> usize {
    parts(message).map_or(0, |parts| parts.len() / 2)
}

/// Look sends just caption-picture pairs. A person's attachment has an
/// extra text part in front, which must survive both saving and shortening.
pub fn look_only(message: &Value) -> bool {
    matches!(parts(message), Some([_, second, ..]) if second["type"] == "image_url")
}

pub fn text_only(message: &Value) -> Option<Cow<'_, Value>> {
    match parts(message) {
        None => Some(Cow::Borrowed(message)),
        Some(_) if look_only(message) => None,
        Some([prompt, ..]) => Some(Cow::Owned(json!({"role":"user", "content":prompt["text"]}))),
        Some([]) => None,
    }
}
