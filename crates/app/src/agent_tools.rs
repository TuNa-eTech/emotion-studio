//! Agent calls reuse the editor's tool definitions and validation. Project writes
//! happen in the agent's CLI process, under its normal workspace permissions.
use crate::{
    ai::{
        bridge,
        jobs::{PlacementGrant, Record},
    },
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

fn requirements(op: Op) -> (&'static str, &'static str) {
    use Op::*;
    match op {
        Check | Missing | Inspect | Still | Compare | Notes => ("inspect", "project context"),
        Export => ("automatic", "export destination in Studio"),
        Sync => ("automatic", "two imported recordings with sound"),
        Transcribe | AudioFx | Clean => ("automatic", "one imported recording with sound"),
        Cutout => ("automatic", "one still image clip"),
        Speak | Prompt | Eleven => ("automatic", "text"),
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
    }
}
fn describe(op: Op, access: &crate::chat_local::Options) -> Value {
    use Op::*;
    let (action, requires) = requirements(op);
    let setup = access.setup(op);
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
    let mut steps = checked_steps(&call.steps)?;
    if let [step] = steps.as_mut_slice()
        && step.op == Op::Insert
    {
        step.frame = call.frame;
    }
    if steps.iter().any(|s| matches!(s.op, Op::Eleven | Op::Speak)) {
        return Err("Use studio ai generate with speech.generate.v1.".into());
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

// A placement stays reserved until the publisher has saved it.
// Its acknowledgement is a hint. The on-disk document proves the transaction.
pub(crate) fn reconcile(record: &mut Record, disk: &Project) -> Answer<bool> {
    let Some(grant) = record.pending_placement.as_ref() else {
        return Ok(false);
    };
    if let Some(clip) = &grant.native_clip {
        if disk.uses(&grant.media).any(|c| c.id == *clip) {
            record.placed.push(grant.media.clone());
        }
        record.pending_placement = None;
        return Ok(true);
    }
    let actual = revision(disk)?;
    if actual == grant.after {
        record.placed.push(grant.media.clone());
        record.pending_placement = None;
        return Ok(true);
    }
    if actual != grant.before {
        return Err(
            "The project changed during placement. Inspect the timeline before editing.".into(),
        );
    }
    Ok(false)
}
pub(crate) fn reserve(
    record: &mut Record,
    media: &str,
    before: &Project,
    plan: local_tools::Plan,
) -> Answer<()> {
    let mut after = before.clone();
    prepare_write(&mut after, &plan)?;
    let grant = PlacementGrant {
        native_clip: None,
        media: media.to_owned(),
        before: revision(before)?,
        after: revision(&after)?,
    };
    if grant.before == grant.after
        || record.placed.contains(&grant.media)
        || record
            .pending_placement
            .as_ref()
            .is_some_and(|p| p != &grant)
    {
        return Err("This output already has a different or completed placement.".into());
    }
    record.pending_placement = Some(grant);
    Ok(())
}
impl Studio {
    pub(crate) fn settle_placements(&mut self) {
        if !self.ai.managed.rows.iter().any(|r| {
            r.pending_placement
                .as_ref()
                .is_some_and(|g| g.native_clip.is_some())
        }) {
            return;
        }
        let Ok(ctx) = self.cloud_context() else {
            return;
        };
        let Ok(disk) = tools::load(&ctx.library.folder(&ctx.project)) else {
            return;
        };
        for row in &mut self.ai.managed.rows {
            if row
                .pending_placement
                .as_ref()
                .is_some_and(|g| g.native_clip.is_some())
                && reconcile(row, &disk) == Ok(true)
            {
                let _ = row.save(&ctx);
            }
        }
    }
    fn place_generation(&mut self, body: &str, current: Option<&Project>) -> Answer<Value> {
        let call: local_tools::PlaceCall =
            serde_json::from_str(body).map_err(|_| "Invalid placement request.")?;
        let asked = self.chat.working.as_ref().ok_or("No active turn")?.asked;
        let Some(Item::You(message)) = self.chat.chats.now().items.get(asked) else {
            return Err("No active request".into());
        };
        let request = message
            .0
            .iter()
            .find(|r| r.generation.as_ref() == Some(&call.operation))
            .ok_or("Unknown operation in this turn.")?;
        let ctx = self.cloud_context()?;
        let mut record = self
            .ai
            .managed
            .row(&call.operation)
            .ok_or("Check the generation status first.")?
            .clone();
        let disk = tools::load(&ctx.library.folder(&ctx.project))?;
        if current.is_some()
            && record
                .pending_placement
                .as_ref()
                .is_some_and(|g| g.native_clip.is_some())
        {
            return Err("Placement already pending.".into());
        }
        if reconcile(&mut record, &disk)? {
            record.save(&ctx)?;
            self.ai.managed.remember(record.clone());
        }
        if current.is_none() && *ctx.doc != disk {
            return Err("Wait for Studio to reload the edited project.".into());
        }
        let doc = current.unwrap_or(&disk);
        let placement = call.authorize(request, &record, &ctx.project, doc)?;
        if self.media.is_missing(&call.media) {
            return Err("Locate the file first.".into());
        }
        let plan = placement.prepare(doc)?;
        let clip = plan.selection.first().cloned();
        reserve(&mut record, &call.media, doc, plan)?;
        if current.is_some()
            && let Some(grant) = record.pending_placement.as_mut()
        {
            grant.native_clip = clip;
        }
        let before = plan_revision(doc, current.is_some())?;
        record.save(&ctx)?;
        self.ai.managed.remember(record);
        Ok(json!({"placement":placement,"before":before,"operation":call.operation}))
    }
    pub(crate) fn agent_tools(
        &mut self,
        args: &[&str],
        body: &str,
        current: Option<&Project>,
    ) -> Answer<Value> {
        if let ["placed", key] = args {
            let ctx = self.cloud_context()?;
            let mut record = self
                .ai
                .managed
                .row(key)
                .ok_or("Missing placement.")?
                .clone();
            let disk = tools::load(&ctx.library.folder(&ctx.project))?;
            if reconcile(&mut record, &disk)? {
                record.save(&ctx)?;
                self.ai.managed.remember(record);
            }
            return Ok(json!({"status":"checked"}));
        }
        if args == ["place"] {
            return self.place_generation(body, current);
        }
        if args == ["list"] {
            let items: Vec<_> = Op::ALL
                .iter()
                .copied()
                .filter(|op| !matches!(op, Op::Eleven | Op::Speak))
                .map(|op| describe(op, &self.chat.choice.access))
                .collect();
            return Ok(json!({
                "tools":items,
                "generation":"studio ai visual for Emotion Image Gen and Emotion Video Gen. Use studio tools place JSON only if asked to place a returned Media ID.",
                "run":"studio tools run JSON",
                "input":{"steps":[{"id":"gain","value":75}],"clips":["clip-id"]},
                "optional":"clips (omit for pinned or selected targets), frame (default playhead), request (1-based), text (exact content only). Step options: value, ripple, whole.",
                "units":"Gain/music in percent. Time in frames. Notes are limited to attached comments.",
                "limits":"1-32 steps. value_range inclusive. ripple for trim only. Caption style indices start at zero.",
                "results":"inspected returns details. applied is already saved. queued runs after the turn. On error check state before correcting inputs.",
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
        let doc = current.unwrap_or_else(|| self.history.project());
        let d = draft(body, message, &self.projects.open, doc)?;
        let plan = local_tools::prepare(doc, &d, |id| self.media.is_missing(id))?;
        if !plan.export && !plan.jobs.is_empty() {
            if let Some(reason) = plan
                .jobs
                .iter()
                .find_map(|op| self.chat.choice.access.setup(*op))
            {
                return Err(reason);
            }
            let jobs = &mut self.chat.local.agent_jobs;
            if !jobs.contains(&d) {
                if jobs.len() >= 32 {
                    return Err("Too many queued tools.".into());
                }
                jobs.push_back(d);
            }
            return Ok(
                json!({"status":"queued","details":plan.lines,"next":"Studio runs this automatically after the turn. Do not repeat or ask for approval."}),
            );
        }
        if plan.export {
            self.chat.local.agent_export = true;
            return Ok(
                json!({"status":"queued", "next":"Studio opens the export destination after the turn. Do not repeat."}),
            );
        }
        if plan.edits.is_empty() {
            return Ok(
                json!({"status":"inspected","details":plan.lines,"frames_to_render_with_studio_still":plan.frames}),
            );
        }
        Ok(json!({"edit":d,"before":plan_revision(doc,current.is_some())?}))
    }
}

pub(crate) fn operations() -> String {
    Op::ALL
        .iter()
        .copied()
        .filter(|o| !matches!(o, Op::Eleven | Op::Speak))
        .map(|op| {
            let (action, input) = requirements(op);
            let range = op.value_range();
            let value = if range.start() == range.end() {
                String::new()
            } else {
                format!(
                    " {}..={}, default {}",
                    range.start(),
                    range.end(),
                    op.initial()
                )
            };
            format!("{} ({action}, {input}{value})", op.id())
        })
        .collect::<Vec<_>>()
        .join(", ")
}
pub(crate) fn apply_draft(doc: &mut Project, result: &Value) -> Answer<Value> {
    if result["before"] != plan_revision(doc, true)? {
        return Err("Draft changed. Inspect it again.".into());
    }
    let plan = if let Some(value) = result.get("placement") {
        let placement: local_tools::Placement =
            serde_json::from_value(value.clone()).map_err(|_| "Invalid placement")?;
        placement.prepare(doc)?
    } else {
        let draft: Draft =
            serde_json::from_value(result["edit"].clone()).map_err(|_| "Invalid tool draft")?;
        local_tools::prepare(doc, &draft, |_| false)?
    };
    let mut next = doc.clone();
    prepare_write(&mut next, &plan)?;
    *doc = next;
    Ok(
        json!({"status":"draft","details":plan.lines,"selection":plan.selection,"frames":plan.frames}),
    )
}

// Scene sources are separate files and do not appear in project.json.
fn plan_revision(doc: &Project, native: bool) -> Answer<String> {
    if !native || doc.scenes.is_empty() {
        return revision(doc);
    }
    let scenes: Vec<_> = doc
        .scenes
        .iter()
        .map(|(name, source)| (name, source.as_ref()))
        .collect();
    Ok(digest(
        &serde_json::to_vec(&(doc, scenes)).map_err(|_| "Cannot verify draft")?,
    ))
}
fn revision(doc: &Project) -> Answer<String> {
    Ok(digest(
        &serde_json::to_vec(doc).map_err(|_| "Cannot verify project")?,
    ))
}

pub fn command(args: &[&str], folder: &Path) -> Answer<String> {
    let reply = bridge::command(args, folder)?;
    let result: Value = serde_json::from_str(&reply).map_err(|_| "Invalid tool response")?;
    if let Some(generated) = result.get("placement") {
        let placement: local_tools::Placement =
            serde_json::from_value(generated.clone()).map_err(|_| "Invalid placement")?;
        let operation = result["operation"].as_str().ok_or("Missing operation")?;
        let saved = write_plan(
            folder,
            result["before"].as_str().ok_or("Missing revision")?,
            |doc| placement.prepare(doc),
        )?;
        // A lost confirmation cannot turn an applied edit into a failed one.
        let _ = bridge::command(&["tools", "placed", operation], folder);
        return Ok(saved);
    }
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

pub(crate) fn apply(folder: &Path, draft: &Draft, before: &str) -> Answer<String> {
    write_plan(folder, before, |doc| {
        local_tools::prepare(doc, draft, |_| false)
    })
}
fn prepare_write(doc: &mut Project, plan: &local_tools::Plan) -> Answer<()> {
    if plan.export || !plan.jobs.is_empty() || plan.edits.is_empty() {
        return Err("Only reversible project edits can be applied directly.".into());
    }
    let initial = doc.clone();
    for edit in &plan.edits {
        doc.apply(edit.clone()).map_err(|e| e.to_string())?;
    }
    doc.settle();
    if !doc.review(&initial).is_empty() {
        return Err("The edit violates project constraints.".into());
    }
    Ok(())
}
const CHANGED: &str = "Project changed. Read project.json again before continuing.";

fn write_plan(
    folder: &Path,
    before: &str,
    prepare: impl FnOnce(&Project) -> Answer<local_tools::Plan>,
) -> Answer<String> {
    if folder.join("project.json").is_symlink() {
        return Err(CHANGED.into());
    }
    let mut doc = tools::load(folder)?;
    if revision(&doc)? != before {
        return Err(CHANGED.into());
    }
    let plan = prepare(&doc)?;
    let initial = doc.clone();
    prepare_write(&mut doc, &plan)?;
    replace(folder, &initial, &doc)?;
    Ok(
        json!({"status":"applied","details":plan.lines,"selection":plan.selection,
        "frames_to_render_with_studio_still":plan.frames})
        .to_string(),
    )
}

/// Writes an edit from the agent's process, unless the document is no longer `initial`.
pub(crate) fn replace(folder: &Path, initial: &Project, doc: &Project) -> Answer<()> {
    let path = folder.join("project.json");
    // These tools edit only project.json. Studio refreshes the protected
    // scene index and crate files when it saves the completed turn.
    if doc.scenes != initial.scenes {
        return Err("This tool cannot edit scene files.".into());
    }
    let io = "Could not save the edit in the project folder.";
    let mut tmp = tempfile::NamedTempFile::new_in(folder).map_err(|_| io)?;
    serde_json::to_writer_pretty(&mut tmp, doc).map_err(|_| io)?;
    tmp.as_file().sync_all().map_err(|_| io)?;
    let _guard = emotion_harness::publication(folder).map_err(|_| io)?;
    // Leave interrupted multi-file saves to Studio's recovery path.
    if !matches!(folder.join(".studio-save").symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        || path.is_symlink()
        || tools::load(folder)? != *initial
    {
        return Err(CHANGED.into());
    }
    tmp.persist(path).map_err(|_| io)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use emotion_library::Library;

    #[test]
    fn cli_edits_leave_the_scene_index_for_studio() {
        let root = tempfile::tempdir().unwrap();
        let lib = Library::open(root.path()).unwrap();
        let id = lib.create(&Project::demo()).unwrap();
        let folder = lib.folder(&id);
        let index = folder.join("src/scenes/mod.rs");
        let original = std::fs::read_to_string(&index).unwrap();
        // The CLI added a scene earlier in this turn. Its index is read-only.
        std::fs::write(folder.join("src/scenes/opening.rs"), "// intro").unwrap();
        let doc = tools::load(&folder).unwrap();
        let msg = Message::from("Split the title");
        let edit = draft(
            r#"{"steps":[{"id":"split"}],"clips":["title"],"frame":75}"#,
            &msg,
            &id,
            &doc,
        )
        .unwrap();
        let before = revision(&doc).unwrap();
        let journal = folder.join(".studio-save");
        std::fs::write(&journal, "pending").unwrap();
        assert!(apply(&folder, &edit, &before).is_err());
        assert_eq!(tools::load(&folder).unwrap(), doc);
        assert_eq!(std::fs::read_to_string(&journal).unwrap(), "pending");
        std::fs::remove_file(journal).unwrap();
        apply(&folder, &edit, &before).unwrap();
        let next = lib.load(&id).unwrap();
        assert_eq!(next.clip("title").unwrap().end(), 75);
        assert_eq!(next.scenes, doc.scenes);
        assert_eq!(std::fs::read_to_string(&index).unwrap(), original);

        // Studio's normal end-of-turn save publishes the generated index.
        lib.save(&id, &next).unwrap();
        assert!(
            std::fs::read_to_string(index)
                .unwrap()
                .contains("pub mod opening;")
        );
        assert_eq!(lib.load(&id).unwrap(), next);
    }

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
        let plan = json!({"edit":d,"before":before});
        let mut stale = doc.clone();
        stale.scenes.insert("sample".into(), "old".into());
        assert!(apply_draft(&mut stale, &plan).is_err());
        let mut native = doc.clone();
        apply_draft(&mut native, &plan).unwrap();
        let changed = native.clone();
        assert!(apply_draft(&mut native, &plan).is_err());
        assert_eq!(native, changed);
        let result = apply(&folder, &d, &before).unwrap();
        assert!(result.contains("applied"));
        let next = tools::load(&folder).unwrap();
        assert_eq!(native, next);
        assert_eq!(next.clips.len(), doc.clips.len() + 1);
        assert_eq!(next.clip("title").unwrap().end(), 75);
        assert!(apply(&folder, &d, &before).is_err());
        let speak = draft(
            r#"{"steps":[{"id":"speak"}],"text":"Hello"}"#,
            &msg,
            &id,
            &next,
        );
        assert!(speak.is_err());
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
        assert_eq!(describe(Op::Export, &access)["action"], "automatic");
    }
}

#[cfg(test)]
mod generated_turn {
    use super::*;
    use crate::watch::Watcher;
    use emotion_library::Library;
    use emotion_project::{Author, History};
    use std::sync::Arc;

    #[test]
    fn running_turn_can_use_new_media_once_and_undo_keeps_it() {
        let root = tempfile::tempdir().unwrap();
        let lib = Library::open(root.path()).unwrap();
        let doc = Project::demo();
        let id = lib.create(&doc).unwrap();
        let other = lib.create(&doc).unwrap();
        let folder = lib.folder(&id);
        let path = root.path().join("Generated.png");
        tiny_skia::Pixmap::new(64, 64)
            .unwrap()
            .save_png(&path)
            .unwrap();
        let asset = crate::importer::import(&lib, &id, doc.fps, &path, None).unwrap();
        let mut before = Arc::new(doc.clone());
        let mut history = History::new(before.clone());
        let watcher = Watcher::spawn(folder.clone(), before.clone(), None);
        let mut edited = doc.clone();
        edited.title = "Edited before generation".into();
        lib.save(&id, &edited).unwrap();
        history.take("Agent", Author::Agent, &before, edited);
        assert!(
            crate::ai::delivery::register(
                &lib,
                &other,
                &id,
                &mut history,
                Some(&mut before),
                std::slice::from_ref(&asset)
            )
            .is_err()
        );
        assert_eq!(lib.load(&other).unwrap(), doc);
        let mut watcher = watcher;
        for _ in 0..2 {
            crate::ai::delivery::register(
                &lib,
                &id,
                &id,
                &mut history,
                Some(&mut before),
                std::slice::from_ref(&asset),
            )
            .unwrap();
            watcher = Watcher::spawn(folder.clone(), before.clone(), None);
        }
        let live = history.project();
        assert_eq!(live.assets.len(), doc.assets.len() + 1);
        assert_eq!(live.clips, doc.clips);
        let mut msg = Message::from("Generate and insert at 12 seconds");
        msg.0[0].attachments.push(Attachment::Asset {
            id: asset.id.clone(),
            name: asset.name.clone(),
        });
        let at = doc.fps * 12;
        let d = draft(
            &json!({"steps":[{"id":"insert"}],"frame":at}).to_string(),
            &msg,
            &id,
            live,
        )
        .unwrap();
        let old = revision(live).unwrap();
        apply(&folder, &d, &old).unwrap();
        assert!(apply(&folder, &d, &old).is_err());
        let after = watcher.finish().expect("first final read").unwrap();
        assert!(after.uses(&asset.id).any(|c| c.start == at));
        history.take("Agent", Author::Agent, &before, after);
        assert!(history.undo());
        assert_eq!(history.project().title, doc.title);
        assert_eq!(history.project().clips, doc.clips);
        assert!(history.project().asset(&asset.id).is_some());
        assert!(lib.files(&id).asset(&asset).is_file());
    }
}
