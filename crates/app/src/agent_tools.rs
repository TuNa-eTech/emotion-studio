//! Agent calls reuse the editor's tool definitions and validation. Project writes
//! happen in the agent's CLI process, under its normal workspace permissions.
use crate::{
    ai::bridge,
    chat::Item,
    chat_local::Draft,
    local_tools::{self, Op},
    request::{Attachment, Message, Pick},
    studio::Studio,
    tools,
    workflow::{Operation, checked_steps},
};
use emotion_ai_core::{Answer, digest};
use emotion_project::Project;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    steps: Vec<Operation>,
    #[serde(default)]
    request: Option<usize>,
    #[serde(default)]
    frame: Option<u32>,
    #[serde(default)]
    clips: Option<Vec<String>>,
    #[serde(default)]
    text: String,
}

fn describe(op: Op, access: &crate::chat_local::Options) -> Value {
    use Op::*;
    let setup = access.setup(op);
    let (action, requires) = match op {
        Check | Missing | Inspect | Still | Compare | Notes => ("inspect", "project context"),
        Export => ("review", "export destination in Studio"),
        Sync => ("review", "two imported recordings with sound"),
        Transcribe | AudioFx | Clean => ("review", "one imported recording with sound"),
        Cutout => ("review", "one still image clip"),
        Speak | Prompt | Eleven => ("review", "text"),
        Cameras => (
            "edit",
            "two video clips on different tracks spanning the frame",
        ),
        Split => ("edit", "frame inside selected clip"),
        Title | Board => ("edit", "text"),
        Captions => ("edit", "text in SRT or WebVTT"),
        Insert => ("edit", "pinned media"),
        Preset => ("edit", "pinned preset"),
        TrimIn | TrimOut => ("edit", "one clip"),
        Move | Duplicate | Music | Gain | Mute | FadeIn | FadeOut => ("edit", "target clips"),
    };
    let mut item = json!({"id":op.id(),"name":op.label(),"description":op.detail(),
        "default_value":op.initial(),"setup":setup,"configured":setup.is_none(),
        "action":action,"requires":requires});
    let range = op.value_range();
    if range.start() != range.end() {
        item["value_range"] = json!([range.start(), range.end()]);
    }
    if op == Captions {
        item["styles"] = json!(
            local_tools::CAPTION_STYLES
                .iter()
                .map(|s| s.name)
                .collect::<Vec<_>>()
        );
    }
    item
}

fn draft(input: &str, message: &Message, project: &str, doc: &Project) -> Answer<Draft> {
    let call: Call =
        serde_json::from_str(input).map_err(|_| "Invalid call. See studio tools list.")?;
    let steps = checked_steps(&call.steps)?;
    if steps.iter().any(|s| s.op == Op::Eleven) {
        return Err("Use studio ai generate with provider elevenlabs.".into());
    }
    let index = match (call.request, message.0.len()) {
        (Some(i), _) => i,
        (None, 1) => 1,
        _ => return Err("Specify the one-based request number.".into()),
    };
    let mut request = message
        .0
        .get(index.checked_sub(1).ok_or("Invalid request number")?)
        .ok_or("Invalid request number")?
        .clone();
    let at = call.frame.unwrap_or(request.frame);
    if let Some(clips) = call.clips {
        if clips.is_empty()
            || clips.len() > 256
            || request
                .attachments
                .iter()
                .any(|a| a.time().is_some() || matches!(a, Attachment::Track { .. }))
        {
            return Err(
                "Use the pinned target directly, or supply 1–256 clip IDs without a pin.".into(),
            );
        }
        request.picks = clips
            .iter()
            .map(|id| {
                doc.clip(id)
                    .map(|c| Pick::new(c, None, None))
                    .ok_or("Unknown clip")
            })
            .collect::<Result<_, _>>()?;
    }
    let range = request
        .attachments
        .iter()
        .find_map(Attachment::time)
        .and_then(|t| t.range.clone());
    // Never hand private, unpinned notes to an agent.
    let notes = request
        .attachments
        .iter()
        .filter_map(|a| match a {
            Attachment::Mark(note) => Some(note.text.clone()),
            _ => None,
        })
        .collect();
    request.words = call.text;
    request
        .attachments
        .retain(|a| !matches!(a, Attachment::Tool(_)));
    Ok(Draft {
        project: project.into(),
        steps,
        request,
        at,
        range,
        notes,
    })
}

impl Studio {
    pub(crate) fn agent_tools(&mut self, args: &[&str], body: &str) -> Answer<Value> {
        if args == ["list"] {
            let items: Vec<_> = Op::ALL
                .iter()
                .copied()
                .filter(|op| *op != Op::Eleven)
                .map(|op| describe(op, &self.chat.choice.access))
                .collect();
            return Ok(json!({
                "tools":items,
                "run":"studio tools run JSON",
                "input":{"steps":[{"id":"gain","value":75}],"clips":["clip-id"]},
                "optional":"clips (omit for pinned or selected targets), frame (default playhead), request (1-based), text (exact content only). Step options: value, ripple, whole, voice.",
                "units":"Gain/music in percent. Time in frames. Notes are limited to attached comments.",
                "limits":"1-32 steps. value_range inclusive. ripple for trim only, voice for speak only. Caption style indices start at zero.",
                "results":"inspected returns details. applied is already saved. awaiting_review waits in Chat. On error check state before correcting inputs.",
                "audio":"Use studio ai list for generation, provider transcription and alignment. Local music adjusts volume only."
            }));
        }
        if args != ["run"] {
            return Err("Use studio tools list or studio tools run JSON.".into());
        }
        let working = self.chat.working.as_ref().ok_or("No active turn")?;
        let chat = self.chat.chats.now();
        let Some(Item::You(message)) = chat.items.get(working.asked) else {
            return Err("No active request".into());
        };
        let doc = self.history.project();
        let d = draft(body, message, &self.projects.open, doc)?;
        let plan = local_tools::prepare(doc, &d, |id| self.media.is_missing(id))?;
        if plan.export || !plan.jobs.is_empty() {
            if !chat.pending.contains(&d) {
                if chat.pending.len() >= 32 {
                    return Err("Review pending tool requests first.".into());
                }
                self.chat.chats.now_mut().pending.push(d);
                self.save_chats();
            }
            return Ok(json!({"status":"awaiting_review","details":plan.lines}));
        }
        if plan.edits.is_empty() {
            return Ok(
                json!({"status":"inspected","details":plan.lines,"frames_to_render_with_studio_still":plan.frames}),
            );
        }
        Ok(json!({"edit":d,"before":revision(doc)?}))
    }
}

fn revision(doc: &Project) -> Answer<String> {
    Ok(digest(
        &serde_json::to_vec(doc).map_err(|_| "Cannot verify project")?,
    ))
}

pub fn command(args: &[&str], folder: &Path) -> Answer<String> {
    let reply = bridge::command(args, folder)?;
    let result: Value = serde_json::from_str(&reply).map_err(|_| "Invalid tool response")?;
    let Some(edit) = result.get("edit") else {
        return Ok(reply);
    };
    let draft: Draft = serde_json::from_value(edit.clone()).map_err(|_| "Invalid tool draft")?;
    apply(
        folder,
        &draft,
        result["before"]
            .as_str()
            .ok_or("Missing document revision")?,
    )
}

fn apply(folder: &Path, draft: &Draft, before: &str) -> Answer<String> {
    let changed = "Project changed. Read project.json again before continuing.";
    let mut doc = tools::load(folder)?;
    if revision(&doc)? != before {
        return Err(changed.into());
    }
    let plan = local_tools::prepare(&doc, draft, |_| false)?;
    if plan.export || !plan.jobs.is_empty() || plan.edits.is_empty() {
        return Err("Only reversible project edits can be applied directly.".into());
    }
    let initial = doc.clone();
    for edit in plan.edits {
        doc.apply(edit).map_err(|e| e.to_string())?;
    }
    doc.settle();
    if !doc.review(&initial).is_empty() {
        return Err("The edit violates project constraints.".into());
    }
    let io = "Could not save the edit in the project folder.";
    let mut tmp = tempfile::NamedTempFile::new_in(folder).map_err(|_| io)?;
    serde_json::to_writer_pretty(&mut tmp, &doc).map_err(|_| io)?;
    tmp.as_file().sync_all().map_err(|_| io)?;
    let path = folder.join("project.json");
    if path.is_symlink() || tools::load(folder)? != initial {
        return Err(changed.into());
    }
    tmp.persist(path).map_err(|_| io)?;
    Ok(
        json!({"status":"applied","details":plan.lines,"selection":plan.selection,
        "frames_to_render_with_studio_still":plan.frames})
        .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use emotion_library::Library;

    #[test]
    fn edits_same_project_document_and_rejects_stale_or_unapproved_work() {
        let root = tempfile::tempdir().unwrap();
        let lib = Library::open(root.path()).unwrap();
        let id = lib.create(&Project::demo()).unwrap();
        let folder = lib.folder(&id);
        let doc = tools::load(&folder).unwrap();
        let before = revision(&doc).unwrap();
        let mut msg = Message::from("Split here");
        msg.0[0].frame = 75;
        msg.0[0]
            .picks
            .push(Pick::new(doc.clip("title").unwrap(), None, None));
        let d = draft(r#"{"steps":[{"id":"split"}]}"#, &msg, &id, &doc).unwrap();
        let result = apply(&folder, &d, &before).unwrap();
        assert!(result.contains("applied"));
        let next = tools::load(&folder).unwrap();
        assert_eq!(next.clips.len(), doc.clips.len() + 1);
        assert_eq!(next.clip("title").unwrap().end(), 75);
        assert!(apply(&folder, &d, &before).is_err());
        let speak = draft(
            r#"{"steps":[{"id":"speak"}],"text":"Hello"}"#,
            &msg,
            &id,
            &next,
        )
        .unwrap();
        assert!(apply(&folder, &speak, &revision(&next).unwrap()).is_err());
        assert_eq!(tools::load(&folder).unwrap(), next);
    }

    #[test]
    fn explicit_request_and_workflow_allowlist_are_required() {
        let mut msg = Message::from("first");
        msg.0.extend(Message::from("second").0);
        msg.0[1].frame = 30;
        let doc = Project::demo();
        for invalid in [
            r#"{"steps":[{"id":"inspect"}]}"#,
            r#"{"request":1,"steps":[{"id":"shell"}]}"#,
            r#"{"request":1,"steps":[{"id":"elevenlabs"}]}"#,
            r#"{"request":1,"steps":[{"id":"gain","value":999}]}"#,
            r#"{"request":1,"steps":[{"id":"speak"}],"approved":true}"#,
            r#"{"request":1,"steps":[{"id":"inspect"}],"clips":["unknown"]}"#,
        ] {
            assert!(draft(invalid, &msg, "project", &doc).is_err(), "{invalid}");
        }
        let d = draft(
            r#"{"request":2,"steps":[{"id":"inspect"}],"clips":["title"]}"#,
            &msg,
            "project",
            &doc,
        )
        .unwrap();
        assert_eq!(d.at, 30);
        assert_eq!(d.request.picks[0].clip, "title");
        assert!(d.request.words.is_empty());
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::*;
    #[test]
    fn discovery_exposes_valid_inputs_even_for_operations_hidden_in_chat() {
        let access = crate::chat_local::Options::default();
        for &op in Op::ALL.iter().filter(|&&op| op != Op::Eleven) {
            let info = describe(op, &access);
            assert!(op.value_range().contains(&op.initial()), "{}", op.id());
            assert_eq!(info["configured"], info["setup"].is_null());
            assert_eq!(info["id"], op.id());
            assert!(info["requires"].is_string());
        }
        assert_eq!(describe(Op::Gain, &access)["value_range"], json!([0, 200]));
        assert_eq!(describe(Op::Split, &access)["action"], "edit");
        assert_eq!(describe(Op::Export, &access)["action"], "review");
    }
}
