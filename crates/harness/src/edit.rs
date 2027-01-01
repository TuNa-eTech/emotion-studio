use crate::tools::{Output, ids, string};
use emotion_project::{Edit, Project};
use serde_json::{Value, json};

fn distance(a: &str, b: &str) -> usize {
    let width = b.chars().count();
    let mut row: Vec<_> = (0..=width).collect();
    for (i, x) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, y) in b.chars().enumerate() {
            let old = row[j + 1];
            row[j + 1] = (prev + usize::from(x != y)).min(old.min(row[j]) + 1);
            prev = old;
        }
    }
    row[width]
}

fn unknown(field: &str, allowed: &Value) -> String {
    let best = allowed.as_object().and_then(|o| {
        o.keys()
            .min_by_key(|k| distance(&field.chars().take(80).collect::<String>(), k))
    });
    format!(
        "Unknown field {field}. Try {}.",
        best.map_or("a document field", String::as_str)
    )
}

// Serde otherwise silently ignores misspellings, also inside a replacement array.
fn fields(input: &Value, actual: &Value) -> Result<(), String> {
    if let Some(map) = input.as_object() {
        for (k, v) in map {
            // It knows its own fields, and leaves out those that are as usual.
            if k == "style" && map.contains_key("text") {
                continue;
            }
            if let Some(real) = actual.get(k) {
                fields(v, real)?
            } else if !matches!(k.as_str(), "groups" if v == &json!([]))
                && !(v.is_null() && matches!(k.as_str(), "font" | "source_duration"))
            {
                return Err(unknown(k, actual));
            }
        }
    } else if let Some(list) = input.as_array() {
        for (i, v) in list.iter().enumerate() {
            fields(v, &actual[i])?
        }
    }
    Ok(())
}

fn merge(dst: &mut Value, patch: &Value) -> Result<(), String> {
    for (key, value) in patch.as_object().ok_or("Supply fields as an object.")? {
        if key == "content"
            && let Some(content) = value.as_object()
            && content.len() == 1
            && content.keys().all(|kind| dst[key].get(kind).is_none())
        {
            dst[key] = value.clone();
        } else if key == "style" && (value.is_object() || value.is_null()) {
            restyle(dst, value.as_object())
        } else if value.is_object() && dst[key].is_object() {
            merge(&mut dst[key], value)?
        } else if value.is_null() && !matches!(key.as_str(), "cover" | "font" | "source_duration") {
            if dst.get(key).is_none() {
                return Err(unknown(key, dst));
            }
            dst.as_object_mut()
                .ok_or("Expected fields to merge into an object.")?
                .remove(key);
        } else {
            dst[key] = value.clone()
        }
    }
    Ok(())
}

/// Changes some of how text is set. A null brings back what is usual.
fn restyle(text: &mut Value, patch: Option<&serde_json::Map<String, Value>>) {
    let Some((text, patch)) = text.as_object_mut().zip(patch) else {
        if let Some(text) = text.as_object_mut() {
            text.remove("style");
        }
        return;
    };
    let style = text.entry("style").or_insert_with(|| json!({}));
    let Some(style) = style.as_object_mut() else {
        return;
    };
    for (key, value) in patch {
        match (style.get_mut(key).and_then(Value::as_object_mut), value) {
            (_, Value::Null) => {
                style.remove(key);
            }
            (Some(old), Value::Object(new)) => old.extend(new.clone()),
            _ => {
                style.insert(key.clone(), value.clone());
            }
        }
    }
}

fn set(item: &mut Value, patch: &Value) -> Result<(), String> {
    for (k, v) in patch.as_object().ok_or("Supply fields as an object.")? {
        if k == "id" {
            return Err("IDs are fixed. Copy the clip instead.".into());
        }
        if item.get(k).is_none()
            && let Some(content) = item["content"].as_object()
        {
            let kind = content
                .keys()
                .next()
                .ok_or("Specify one content kind.")?
                .clone();
            let body = &item["content"][&kind];
            if body.get(k).is_none()
                && !matches!(
                    (kind.as_str(), k.as_str()),
                    ("Text", "font" | "style") | ("Scene", "source_duration")
                )
            {
                let mut allowed = item.clone();
                if let Some(fields) = body.as_object() {
                    allowed
                        .as_object_mut()
                        .expect("content belongs to a document object")
                        .extend(fields.clone())
                }
                return Err(unknown(k, &allowed));
            }
            merge(&mut item["content"][&kind], &json!({k:v}))?;
        } else {
            merge(item, &json!({k:v}))?
        }
    }
    Ok(())
}

fn fresh(doc: &Value, kind: &str) -> String {
    (1usize..)
        .map(|n| format!("{kind}-{n}"))
        .find(|id| {
            locate(doc, id).is_none()
                && !doc["assets"]
                    .as_array()
                    .expect("project assets serialize as an array")
                    .iter()
                    .any(|asset| asset["id"] == *id)
        })
        .expect("a finite document has a free ID")
}

fn locate(doc: &Value, id: &str) -> Option<(&'static str, usize)> {
    ["/clips", "/tracks", "/cover/layers"]
        .into_iter()
        .find_map(|path| {
            doc.pointer(path)?
                .as_array()?
                .iter()
                .position(|x| x["id"] == id)
                .map(|i| (path, i))
        })
}

fn add(doc: &mut Value, project: &Project, entry: &Value) -> Result<(), String> {
    let kind = string(entry, "kind")?;
    let mut item = entry["fields"].clone();
    let map = item.as_object_mut().ok_or("Add needs fields.")?;
    map.entry("id").or_insert_with(|| json!(fresh(doc, kind)));
    let path = match kind {
        "track" => {
            let id = map["id"].clone();
            map.entry("name").or_insert(id);
            "/tracks"
        }
        "clip" | "layer" => {
            let size: emotion_project::Size =
                serde_json::from_value(doc["size"].clone()).map_err(|e| e.to_string())?;
            let mut duration = project.fps.saturating_mul(3);
            let mut label = "Clip".to_string();
            if let Some(id) = map.remove("asset") {
                let asset = project
                    .asset(id.as_str().ok_or("Use an asset ID.")?)
                    .ok_or("Unknown asset. Read assets.")?;
                if !item["content"].is_null() {
                    return Err("Give asset or content once.".into());
                }
                let content = asset.content(size.pixels());
                item["content"] = json!(
                    content.ok_or("This asset is a font or a document, which no clip can show.")?
                );
            }
            if let Some((name, body)) = item["content"].as_object().and_then(|o| o.iter().next()) {
                // A clip with several lines has a name of one.
                let words = body["text"].as_str().unwrap_or(name).split_whitespace();
                label = words.collect::<Vec<_>>().join(" ");
                if let Some(id) = body["asset"].as_str()
                    && let Some(asset) = project.asset(id)
                {
                    let mut full = json!(asset.content(size.pixels()));
                    if full.get(name).is_some() {
                        merge(&mut full[name], body)?;
                        duration = asset.media.frames().map_or(duration, |n| {
                            n.saturating_sub(full[name]["from"].as_u64().unwrap_or(0) as u32)
                        });
                        label = asset.name.clone();
                        item["content"] = full;
                    }
                }
            }
            if kind == "clip" {
                let mut defaults = json!({
                    "start": 0, "duration": duration, "motion": [[0,0],[0,0]],
                    "fade": [0,0], "label": label, "track": doc["tracks"][0]["id"]
                });
                merge(&mut defaults, &item)?;
                item = defaults;
                "/clips"
            } else {
                if doc["cover"].is_null() {
                    doc["cover"] = json!({"frame":0,"layers":[]})
                }
                "/cover/layers"
            }
        }
        _ => return Err("Use clip, track or layer.".into()),
    };
    if doc
        .pointer(path)
        .and_then(Value::as_array)
        .is_some_and(|list| list.iter().any(|old| old["id"] == item["id"]))
    {
        return Err("Duplicate ID. Omit id to choose a free one.".into());
    }
    let list = doc
        .pointer_mut(path)
        .and_then(Value::as_array_mut)
        .ok_or("Expected a list.")?;
    let pos = match entry.get("position") {
        Some(v) => {
            v.as_u64()
                .filter(|n| *n <= list.len() as u64)
                .ok_or("Position must be between zero and the list length.")? as usize
        }
        None => list.len(),
    };
    list.insert(pos, item);
    Ok(())
}

fn target(document: &Value, id: &str, kind: Option<&str>) -> Result<(&'static str, usize), String> {
    let mut targets = [
        ("clip", "/clips"),
        ("track", "/tracks"),
        ("layer", "/cover/layers"),
    ]
    .into_iter()
    .filter_map(|(candidate, path)| {
        if kind.is_some_and(|kind| kind != candidate) {
            return None;
        }
        document
            .pointer(path)?
            .as_array()?
            .iter()
            .position(|item| item["id"] == id)
            .map(|index| (path, index))
    });
    let found = targets
        .next()
        .ok_or_else(|| format!("Unknown ID {id}. Read the outline."))?;
    if targets.next().is_some() {
        return Err(format!(
            "Ambiguous ID {id}. Specify kind clip, track or layer."
        ));
    }
    Ok(found)
}

// Let the same edits as in the editor prune group membership and dissolve
// singletons, including when a whole track takes its clips with it.
fn remove(
    document: &mut Value,
    path: &str,
    index: usize,
    id: &str,
    with_clips: bool,
) -> Result<(), String> {
    if path == "/cover/layers" {
        document["cover"]["layers"]
            .as_array_mut()
            .ok_or("Expected cover layers.")?
            .remove(index);
        return Ok(());
    }
    let mut project: Project =
        serde_json::from_value(document.take()).map_err(|error| error.to_string())?;
    let edit = if path == "/tracks" {
        if !with_clips && project.clips.iter().any(|clip| clip.track == id) {
            return Err("Move the clips first or explicitly set with_clips true.".into());
        }
        Edit::RemoveTrack { track: id.into() }
    } else {
        Edit::Remove { clip: id.into() }
    };
    project.apply(edit).map_err(|error| error.to_string())?;
    *document = json!(project);
    Ok(())
}

fn copy_clip(document: &mut Value, entry: &Value, index: usize) -> Result<(), String> {
    let mut copy = document["clips"][index].clone();
    if !entry["fields"].is_null() {
        set(&mut copy, &entry["fields"])?;
    }
    copy["id"] = entry
        .get("new_id")
        .cloned()
        .unwrap_or_else(|| json!(fresh(document, "clip")));
    let clips = document["clips"]
        .as_array_mut()
        .ok_or("Expected a list of clips.")?;
    if clips.iter().any(|old| old["id"] == copy["id"]) {
        return Err("Duplicate ID. Omit new_id to choose a free one.".into());
    }
    clips.push(copy);
    Ok(())
}

fn shift(document: &mut Value, entry: &Value) -> Result<(), String> {
    let by = entry["by"]
        .as_i64()
        .ok_or("Give a signed frame count in by.")?;
    let selected = if entry.get("ids").or(entry.get("id")).is_some() {
        ids(entry)?
    } else {
        vec![]
    };
    for id in &selected {
        target(document, id, Some("clip"))?;
    }
    if entry.get("track").is_some() {
        target(document, string(entry, "track")?, Some("track"))?;
    }
    let from = match entry.get("from") {
        None if !selected.is_empty() => 0,
        Some(frame) => frame.as_u64().ok_or("Give from in frames.")?,
        _ => return Err("Give clip IDs or a starting frame in from.".into()),
    };
    for clip in document["clips"]
        .as_array_mut()
        .ok_or("Expected a list of clips.")?
    {
        let start = clip["start"].as_u64().ok_or("Invalid start.")?;
        if start >= from
            && (selected.is_empty() || selected.iter().any(|id| clip["id"] == *id))
            && entry
                .get("track")
                .is_none_or(|track| *track == clip["track"])
        {
            clip["start"] = json!(
                start
                    .checked_add_signed(by)
                    .ok_or("Shift would go before zero or beyond the timeline.")?
            );
        }
    }
    Ok(())
}

fn apply(document: &mut Value, project: &Project, entry: &Value) -> Result<(), String> {
    let op = string(entry, "op")?;
    let patch = &entry["fields"];
    let allowed = match op {
        "set" => &["id", "ids", "fields", "kind"][..],
        "copy" => &["id", "fields", "new_id"],
        "remove" => &["id", "ids", "with_clips", "kind"],
        "add" => &["kind", "fields", "position"],
        "shift" => &["id", "ids", "by", "from", "track"],
        "cover" | "post" | "project" => &["fields"],
        _ => return Err("Expected set, add, copy, remove, shift, project, cover or post.".into()),
    };
    for field in entry.as_object().ok_or("Expected an edit object.")?.keys() {
        if field != "op" && !allowed.contains(&field.as_str()) {
            let nearest = allowed
                .iter()
                .min_by_key(|name| distance(field, name))
                .expect("each operation accepts fields");
            return Err(format!("Unknown field {field} for {op}. Try {nearest}."));
        }
    }
    if entry.get("id").is_some() && entry.get("ids").is_some() {
        return Err("Choose id or ids, not both.".into());
    }

    match op {
        "add" => add(document, project, entry)?,
        "set" | "remove" => {
            let kind = entry
                .get("kind")
                .map(|_| string(entry, "kind"))
                .transpose()?;
            for id in ids(entry)? {
                let (path, index) = target(document, id, kind)?;
                if op == "remove" {
                    remove(document, path, index, id, entry["with_clips"] == true)?;
                } else {
                    let items = document.pointer_mut(path).expect("target found this list");
                    set(&mut items[index], patch)?;
                }
            }
        }
        "copy" => {
            let (_, index) = target(document, string(entry, "id")?, Some("clip"))?;
            copy_clip(document, entry, index)?;
        }
        "shift" => shift(document, entry)?,
        "project" => {
            for key in ["version", "fps", "folders", "assets", "duration", "scenes"] {
                if patch.get(key).is_some() {
                    return Err(format!(
                        "{key} is fixed or managed by Studio. Use clip timing, existing assets or edit_scene."
                    ));
                }
            }
            merge(document, patch)?
        }
        "cover" | "post" => {
            if op == "cover" && patch.is_null() && entry.get("fields").is_some() {
                document["cover"] = Value::Null;
            } else {
                if document[op].is_null() {
                    document[op] = json!({"frame":0,"layers":[]});
                }
                merge(&mut document[op], patch)?;
            }
        }
        _ => unreachable!("operation checked above"),
    }
    Ok(())
}

fn checked_entry(document: &mut Value, project: &Project, entry: &Value) -> Result<(), String> {
    apply(document, project, entry)?;
    let next: Project = serde_json::from_value(document.clone())
        .map_err(|error| format!("{error}. Check fields against guide format."))?;
    let normalized = json!(next);
    fields(document, &normalized)?;
    *document = normalized;
    Ok(())
}

fn failed_entry(number: usize, entry: &Value, reason: &str) -> String {
    let op = entry["op"].as_str().unwrap_or("missing operation");
    let target = entry["id"]
        .as_str()
        .or_else(|| entry["ids"].as_str())
        .or_else(|| entry["fields"]["id"].as_str())
        .or_else(|| entry["track"].as_str())
        .or_else(|| entry["kind"].as_str());
    let description = if let Some(id) = target {
        format!("{op} {id}")
    } else if let Some(ids) = entry["ids"].as_array() {
        let names = ids.iter().filter_map(Value::as_str).collect::<Vec<_>>();
        format!("{op} {}", names.join(", "))
    } else {
        op.to_owned()
    };
    format!("Edit {number} ({description}): Nothing in this list was applied. {reason}")
}

pub fn edit(project: &mut Project, args: &Value) -> Result<Output, String> {
    let edits = args["edits"]
        .as_array()
        .filter(|entries| !entries.is_empty())
        .ok_or("Supply edits as a nonempty list.")?;
    let before = json!(project);
    let mut document = before.clone();
    for (index, entry) in edits.iter().enumerate() {
        checked_entry(&mut document, project, entry)
            .map_err(|reason| failed_entry(index + 1, entry, &reason))?;
    }
    if document == before {
        return Ok(Output::Reply("No change.".into()));
    }
    let mut next: Project = serde_json::from_value(document.clone())
        .expect("each edit was just deserialized as a project");
    next.scenes.clone_from(&project.scenes);
    next.settle();
    let changes = crate::changes::describe(&before, &document);
    *project = next;
    Ok(Output::Edited(changes))
}
