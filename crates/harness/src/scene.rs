use crate::tools::{Output, string};
use emotion_project::{Content, Project, is_scene_name};
use serde_json::Value;

pub fn lines(s: &str, a: &Value) -> String {
    s.lines()
        .enumerate()
        .filter(|(i, _)| {
            (*i as u64) >= a["from"].as_u64().unwrap_or(1).saturating_sub(1)
                && (*i as u64) < a["to"].as_u64().unwrap_or(u64::MAX)
        })
        .map(|(i, l)| format!("{}: {l}", i + 1))
        .collect::<Vec<_>>()
        .join("\n")
}

fn uses(p: &Project, name: &str) -> String {
    p.clips
        .iter()
        .filter(|c| matches!(&c.content,Content::Scene{scene,..} if scene==name))
        .map(|c| format!("{} ({})", c.label, c.id))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn read(p: &Project, a: &Value) -> Result<String, String> {
    if a.get("name").is_none() {
        return Ok(p
            .scenes
            .keys()
            .map(|s| format!("{s}: {}", uses(p, s)))
            .collect::<Vec<_>>()
            .join("\n"));
    }
    Ok(lines(
        p.scenes
            .get(string(a, "name")?)
            .ok_or("Unknown scene. Omit name to list.")?,
        a,
    ))
}

fn replace(source: &str, old: &str, new: &str, all: bool) -> Result<String, String> {
    let mut ranges: Vec<_> = source
        .match_indices(old)
        .map(|(i, _)| i..i + old.len())
        .collect();
    if ranges.is_empty() {
        let compact = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        let offsets: Vec<_> = source
            .char_indices()
            .filter(|(_, c)| !c.is_whitespace())
            .flat_map(|(i, c)| i..i + c.len_utf8())
            .collect();
        let needle = compact(old);
        if !needle.is_empty() {
            ranges = compact(source)
                .match_indices(&needle)
                .map(|(i, _)| offsets[i]..offsets[i + needle.len() - 1] + 1)
                .collect()
        }
    }
    if ranges.is_empty() {
        let i = source
            .lines()
            .enumerate()
            .max_by_key(|(_, l)| {
                old.split_whitespace()
                    .take(64)
                    .filter(|w| l.contains(w))
                    .count()
            })
            .map_or(1, |(i, _)| i + 1);
        return Err(format!(
            "No match. Copy exact text near:\n{}",
            lines(
                source,
                &serde_json::json!({"from":i.saturating_sub(2),"to":i+2})
            )
        ));
    }
    if !all && ranges.len() != 1 {
        return Err("More than one match. Include surrounding text or set all true.".into());
    }
    let mut result = source.to_owned();
    for r in ranges.into_iter().rev() {
        result.replace_range(r, new)
    }
    Ok(result)
}

pub fn edit(project: &mut Project, args: &Value) -> Result<Output, String> {
    let name = string(args, "name")?;
    if !is_scene_name(name) {
        return Err("Use a valid Rust scene name without extension.".into());
    }
    match string(args, "op")? {
        "create" => {
            if project.scenes.contains_key(name) {
                return Err("Already exists. Use replace.".into());
            }
            project
                .scenes
                .insert(name.into(), string(args, "source")?.into());
        }
        "replace" => {
            let source = project
                .scenes
                .get_mut(name)
                .ok_or("Unknown scene. List with read_scene.")?;
            let changed = replace(
                source,
                string(args, "old")?,
                args["new"].as_str().ok_or("Give new text.")?,
                args["all"] == true,
            )?;
            if changed == source.as_ref() {
                return Ok(Output::Reply("No change.".into()));
            }
            *source = changed.into();
        }
        "delete" => {
            project.scenes.remove(name).ok_or("Unknown scene.")?;
            return Ok(Output::Edited(format!(
                "Deleted {name}. Still used by: {}",
                uses(project, name)
            )));
        }
        _ => return Err("Use create, replace or delete.".into()),
    }
    Ok(Output::Edited(format!("Edited scene {name}.")))
}
