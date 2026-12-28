//! The same change record goes to the editing tool, the next turn and the
//! editor handoff. Report successive timeline items in document order.
use std::collections::{BTreeMap, BTreeSet};

use emotion_project::Project;
use serde_json::{Value, json};

use crate::tools::bound;

pub(crate) const RECORD_BYTES: usize = 2 * 1024;

/// Scene files live beside the document. Only their names belong in a summary.
pub fn summary(before: &Project, after: &Project) -> String {
    if before == after {
        return String::new();
    }
    let mut lines = Vec::new();
    let names = before
        .scenes
        .keys()
        .chain(after.scenes.keys())
        .collect::<BTreeSet<_>>();
    for name in names {
        match (before.scenes.get(name), after.scenes.get(name)) {
            (None, Some(_)) => lines.push(format!("Added scene {name}")),
            (Some(_), None) => lines.push(format!("Removed scene {name}")),
            (old, new) if old != new => lines.push(format!("Changed scene {name}")),
            _ => {}
        }
    }
    let document = describe(&json!(before), &json!(after));
    if !document.is_empty() {
        lines.push(document);
    }
    bound(lines.join("\n"), RECORD_BYTES)
}

pub fn describe(before: &Value, after: &Value) -> String {
    let mut added = Vec::new();
    let mut lines = Vec::new();
    for (key, kind) in [
        ("/clips", "clip"),
        ("/tracks", "track"),
        ("/cover/layers", "cover layer"),
        ("/assets", "asset"),
    ] {
        let old = items(before, key);
        let new = items(after, key);
        if old != new {
            objects(kind, old, new, &mut added, &mut lines);
        }
    }
    for key in [
        "post",
        "title",
        "size",
        "background",
        "groups",
        "folders",
        "fps",
    ] {
        fields(key, &before[key], &after[key], &mut lines);
    }
    for key in ["frame", "hide_text"] {
        fields(
            &format!("cover.{key}"),
            &before["cover"][key],
            &after["cover"][key],
            &mut lines,
        );
    }
    // Put every new ID first, even if lengthy details below must be truncated.
    added.extend(lines);
    added.join("\n")
}

fn items<'a>(project: &'a Value, key: &str) -> &'a [Value] {
    project
        .pointer(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn id(item: &Value) -> &str {
    item["id"].as_str().expect("document items have string IDs")
}

fn objects(
    kind: &str,
    old: &[Value],
    new: &[Value],
    added: &mut Vec<String>,
    lines: &mut Vec<String>,
) {
    let by_id = old
        .iter()
        .map(|item| (id(item), item))
        .collect::<BTreeMap<_, _>>();
    let current = new.iter().map(id).collect::<BTreeSet<_>>();
    let mut additions = Vec::new();
    let mut groups: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for item in new {
        let Some(previous) = by_id.get(id(item)) else {
            additions.push(id(item));
            continue;
        };
        if item != *previous {
            let mut delta = Vec::new();
            fields("", previous, item, &mut delta);
            groups.entry(delta.join(", ")).or_default().push(item);
        }
    }
    if !additions.is_empty() {
        added.push(format!("Added {kind} IDs: {}", additions.join(", ")));
    }
    let removed = old
        .iter()
        .map(id)
        .filter(|item| !current.contains(item))
        .collect::<Vec<_>>();
    if !removed.is_empty() {
        lines.push(format!("Removed {kind} IDs: {}", removed.join(", ")));
    }
    if matches!(kind, "track" | "cover layer")
        && old
            .iter()
            .map(id)
            .filter(|key| current.contains(key))
            .ne(new.iter().map(id).filter(|key| by_id.contains_key(key)))
    {
        lines.push(format!(
            "New {kind} order: {}",
            new.iter().map(id).collect::<Vec<_>>().join(", ")
        ));
    }
    for (change, items) in groups {
        let first = items[0];
        if items.len() == 1 {
            let label = first["label"]
                .as_str()
                .or_else(|| first["name"].as_str())
                .unwrap_or(kind);
            lines.push(format!("{label} {}: {change}", id(first)));
        } else {
            lines.push(format!(
                "{change} on {} {kind}s, {} to {}",
                items.len(),
                id(first),
                id(items[items.len() - 1])
            ));
        }
    }
}

/// Walk both sets of keys so removing an optional field is visible too.
fn fields(path: &str, old: &Value, new: &Value, out: &mut Vec<String>) {
    if old == new {
        return;
    }
    if let (Some(a), Some(b)) = (old.as_object(), new.as_object()) {
        for key in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
            let nested = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            fields(&nested, &old[key], &new[key], out);
        }
    } else if path == "start"
        && let (Some(a), Some(b)) = (old.as_i64(), new.as_i64())
    {
        out.push(format!("start {:+}", b - a));
    } else {
        out.push(format!("{path} {old} → {new}"));
    }
}
