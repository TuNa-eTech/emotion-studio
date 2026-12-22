//! Project workflows are data, never shell commands or instructions to an agent.
//! No input text, pin, permission, key, model or path travels in the recipe.
use crate::{
    local_tools::{Op, Step},
    studio::Studio,
};
use rune::{FileDialogOptions, TextEdit, Tx};
use serde::{Deserialize, Serialize};
use std::{io::Read, path::Path};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workflow {
    pub version: u8,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub enabled: bool,
    steps: Vec<Operation>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Operation {
    id: String,
    #[serde(default)]
    value: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    voice: Option<String>,
    #[serde(default)]
    ripple: bool,
    #[serde(default)]
    whole: bool,
}

impl Workflow {
    fn create(name: &str, steps: &[Step]) -> Self {
        let description = steps
            .iter()
            .map(|s| s.op.label())
            .collect::<Vec<_>>()
            .join(" → ");
        let name = if name.trim().is_empty() {
            description.as_str()
        } else {
            name.trim()
        };
        Self {
            version: 1,
            name: name
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(52)
                .collect(),
            description,
            enabled: true,
            steps: steps
                .iter()
                .map(|s| Operation {
                    id: s.op.id().into(),
                    value: Some(s.value),
                    voice: s.voice.clone(),
                    ripple: s.ripple,
                    whole: s.whole,
                })
                .collect(),
        }
    }
    pub fn steps(&self) -> Result<Vec<Step>, String> {
        if self.version != 1
            || self.name.trim().is_empty()
            || self.name.chars().count() > 64
            || self.description.len() > 2048
            || !(1..=32).contains(&self.steps.len())
        {
            return Err("Expected a version 1 workflow with a name and 1–32 tools.".into());
        }
        checked_steps(&self.steps)
    }
}

pub(crate) fn checked_steps(entries: &[Operation]) -> Result<Vec<Step>, String> {
    if !(1..=32).contains(&entries.len()) {
        return Err("Choose 1–32 tools.".into());
    }
    entries
        .iter()
        .map(|entry| {
            let op = *Op::ALL
                .iter()
                .find(|op| op.id() == entry.id)
                .ok_or("Unregistered workflow operation.")?;
            let mut s = Step::new(op);
            s.value = entry.value.unwrap_or(s.value);
            if let Some(name) = &entry.voice {
                if op != Op::Speak || !crate::chat_jobs::valid_voice(name) {
                    return Err("Invalid voice name.".into());
                }
                s.voice = Some(name.clone());
            }
            let allowed = match op {
                Op::Captions => 0..=crate::local_tools::CAPTION_STYLES.len() as i32 - 1,
                Op::Gain | Op::Music => 0..=200,
                Op::Move => -36000..=36000,
                Op::FadeIn | Op::FadeOut | Op::TrimIn | Op::TrimOut | Op::Title | Op::Board => {
                    1..=36000
                }
                _ => 0..=0,
            };
            if !allowed.contains(&s.value)
                || entry.ripple && !matches!(op, Op::TrimIn | Op::TrimOut)
            {
                return Err(format!("Invalid parameter for {}", op.label()));
            }
            s.ripple = entry.ripple;
            s.whole = entry.whole;
            Ok(s)
        })
        .collect()
}

fn read_text(path: &Path, limit: u64) -> Result<String, String> {
    let mut s = String::new();
    if !path.is_file() {
        return Err("Choose a file.".into());
    }
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(limit + 1)
        .read_to_string(&mut s)
        .map_err(|_| "Choose a UTF-8 text file.")?;
    if s.len() as u64 > limit {
        return Err("File is too large.".into());
    }
    Ok(s)
}
impl Studio {
    pub fn save_workflow(&mut self) {
        let recipe = Workflow::create(&self.chat.composer.text, &self.chat.chats.now().steps);
        if recipe.steps.is_empty() {
            return self.local_error("Add tools in + → Tools before saving.");
        }
        self.register_workflow(recipe)
    }
    fn register_workflow(&mut self, recipe: Workflow) {
        if let Err(e) = recipe.steps() {
            return self.local_error(e);
        }
        let workflows = &mut self.chat.chats.workflows;
        if workflows.len() >= 64 {
            return self.local_error("Remove a workflow first (64 per project).");
        }
        if workflows.iter().any(|w| w.name == recipe.name) {
            return self.local_error("This name already exists. Use a new name in the composer.");
        }
        workflows.push(recipe);
        self.chat.local.workflows = true;
        self.save_chats();
    }
    pub fn load_workflow(&mut self, i: usize) {
        let Some(w) = self.chat.chats.workflows.get(i) else {
            return;
        };
        if !w.enabled {
            return;
        }
        let steps = match w.steps() {
            Ok(s) => s,
            Err(e) => return self.local_error(e),
        };
        let dest = &mut self.chat.chats.now_mut().steps;
        if steps.len() + dest.len() > 32 {
            return self.local_error("Too many steps in this draft.");
        }
        dest.extend(steps);
        self.chat.local.workflows = false;
        self.save_chats();
    }
    pub fn import_text(&mut self, captions: bool, tx: &mut Tx) {
        if captions && !self.chat.composer.text.trim().is_empty() {
            return self.local_error("Save the text in your draft before importing captions.");
        }
        let opts = if captions {
            FileDialogOptions::default().filter("Subtitles", &["srt", "vtt"])
        } else {
            FileDialogOptions::default().filter("Studio workflow", &["json"])
        };
        tx.open_files(opts, move |s: &mut Studio, answer, tx| {
            let path = match answer {
                Ok(Some(paths)) => paths,
                Ok(None) => return,
                Err(e) => return s.local_error(e.to_string()),
            };
            let Some(p) = path.first() else { return };
            let text = match read_text(p, if captions { 2_000_000 } else { 64_000 }) {
                Ok(v) => v,
                Err(e) => return s.local_error(e),
            };
            if captions {
                if let Err(e) = crate::local_tools::subtitles(&text, s.history.project().fps) {
                    return s.local_error(e);
                }
                if !s.chat.composer.text.trim().is_empty() {
                    return s.local_error("Draft changed while choosing captions.");
                }
                s.chat.composer = TextEdit::new(text);
                tx.focus("composer", false);
                s.save_chats()
            } else {
                match serde_json::from_str::<Workflow>(&text) {
                    Ok(mut w) => {
                        w.enabled = false;
                        s.register_workflow(w)
                    }
                    Err(_) => s.local_error("Invalid workflow JSON."),
                }
            }
        });
    }
    pub fn save_chat_text(&mut self, body: String, name: &str, tx: &mut Tx) {
        let opts = FileDialogOptions {
            file_name: Some(name.into()),
            ..Default::default()
        };
        tx.save_file(opts, move |s: &mut Studio, answer, _| {
            if let Ok(Some(path)) = answer {
                if path.exists() {
                    return s.local_error("Choose a new filename to avoid replacing a file.");
                }
                if let Err(e) = std::fs::write(path, &body) {
                    s.local_error(e.to_string())
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_style_and_voice_round_trip() {
        let mut voice = Step::new(Op::Speak);
        voice.voice = Some("Linh (Vietnamese (Vietnam))".into());
        let mut style = Step::new(Op::Captions);
        style.value = 2;
        for step in [voice, style] {
            let mut recipe = Workflow::create("Edit", std::slice::from_ref(&step));
            let saved = serde_json::to_string(&recipe).unwrap();
            assert_eq!(
                serde_json::from_str::<Workflow>(&saved)
                    .unwrap()
                    .steps()
                    .unwrap(),
                [step]
            );
            recipe.steps[0].voice = Some("bad\nname".into());
            assert!(recipe.steps().is_err());
        }
    }
    #[test]
    fn allow_registered_steps_only() {
        let recipe = Workflow::create("mix", &[Step::new(Op::Music), Step::new(Op::FadeIn)]);
        let raw = serde_json::to_string(&recipe).unwrap();
        assert_eq!(
            serde_json::from_str::<Workflow>(&raw)
                .unwrap()
                .steps()
                .unwrap()
                .len(),
            2
        );
        for invalid in [
            raw.replace("music", "shell"),
            raw.replace("35", "250"),
            raw.replace("\"version\":1", "\"version\":2"),
        ] {
            assert!(
                serde_json::from_str::<Workflow>(&invalid)
                    .unwrap()
                    .steps()
                    .is_err()
            );
        }
        assert!(
            serde_json::from_str::<Workflow>(
                &raw.replace("\"id\":", "\"command\":\"bad\",\"id\":")
            )
            .is_err()
        );
    }
}
