//! Templates in an agent's turn. Studio owns the shared catalog and publishes checked CLI fills.
//! Emotion edits its own draft. A new template only ever goes to the review.

use std::path::Path;
use std::sync::Arc;

use emotion_ai_core::{Answer, digest};
use emotion_project::template::{Plan, Values};
use emotion_project::{Project, Scenes};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{describe, draft, list, make, show};
use crate::ai::{bridge, delivery};
use crate::studio::Studio;
use crate::tools;
use crate::watch::Watcher;

const CHANGED: &str = "The project changed. Read it again before you continue.";
const USAGE: &str = "studio template facts | save JSON | list | show ID | fill JSON | measure ID. \
                     JSON can come on standard input with --stdin. See studio skill video-template.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fill {
    template: String,
    #[serde(default)]
    dry: bool,
    slots: Values,
}

/// What a turn put on the timeline from a template.
pub struct Turn {
    /// The document the turn began with. Its identity tells one turn from the next.
    before: Arc<Project>,
    /// What to review the agent's document against: the template's fonts are no invention.
    allowed: Arc<Project>,
    /// The empty timeline it went on, to fill it again.
    base: Project,
    after: Project,
}

/// Whether two documents show the same video. Media and texts beside it do not matter.
pub fn same_video(a: &Project, b: &Project) -> bool {
    a.size == b.size
        && a.background == b.background
        && a.tracks == b.tracks
        && a.clips == b.clips
        && a.groups == b.groups
        && a.scenes == b.scenes
}

fn revision(doc: &Project) -> Answer<String> {
    let scenes: Vec<_> = doc.scenes.iter().map(|(n, c)| (n, c.as_ref())).collect();
    let bytes = serde_json::to_vec(&(doc, scenes)).map_err(|_| CHANGED)?;
    Ok(digest(&bytes))
}

/// The filled document in a reply. Scenes are files of their own and not in its JSON.
fn handed(reply: &Value) -> Answer<Project> {
    let broken = |_| "Invalid video template reply".to_owned();
    let mut doc: Project = serde_json::from_value(reply["filled"].clone()).map_err(broken)?;
    let code: std::collections::BTreeMap<String, String> =
        serde_json::from_value(reply["scenes"].clone()).map_err(broken)?;
    doc.scenes = code
        .into_iter()
        .map(|(k, v)| (k, v.into()))
        .collect::<Scenes>();
    Ok(doc)
}

fn text(reply: &Value) -> String {
    let words = |key: &str| reply[key].as_str().unwrap_or_default();
    match words("next") {
        "" => words("report").into(),
        next => format!("{}\n{next}", words("report")),
    }
}

/// `studio template …` in the agent's process.
pub fn command(args: &[&str], folder: &Path) -> Answer<String> {
    match args {
        ["facts" | "list"] | ["show" | "save" | "fill" | "measure", _] => {
            let reply = bridge::command(&[&["template"], args].concat(), folder)?;
            Ok(text(&parse(&reply)?))
        }
        _ => Err(USAGE.into()),
    }
}

fn parse(reply: &str) -> Answer<Value> {
    serde_json::from_str(reply).map_err(|_| "Invalid Studio reply".into())
}

/// The same for Emotion, on its own thread. `None` is for Studio.
pub fn answer(args: &[&str], folder: &Path, doc: &Project) -> Option<Answer<String>> {
    let library = || super::library(folder);
    Some(match args {
        ["template", "facts"] => library().map(|(library, id)| describe(&library, &id, doc)),
        ["template", "list"] => library().and_then(|(library, _)| list(&library.templates())),
        ["template", "show", id] => {
            library().and_then(|(library, _)| show(&library.templates(), id, false))
        }
        _ => return None,
    })
}

/// The old video at each slot, for an agent that cannot open files.
pub fn samples(folder: &Path, id: &str) -> Vec<(String, emotion_harness::Picture)> {
    let Ok((library, _)) = super::library(folder) else {
        return Vec::new();
    };
    let store = library.templates();
    let Ok(version) = store.load(id) else {
        return Vec::new();
    };
    let slots = version.template.slots.iter();
    slots
        .filter_map(|slot| {
            let path = store.sample(id, version.revision, &slot.id)?;
            Some((slot.name.clone(), crate::emotion::jpeg(&path).ok()?))
        })
        .collect()
}

/// Puts a filled template into Emotion's draft.
pub fn apply(draft: &mut Project, reply: &Value) -> Answer<String> {
    if reply["before"] != revision(draft)? {
        return Err(CHANGED.into());
    }
    *draft = handed(reply)?;
    Ok(text(reply))
}

impl Studio {
    /// What the agent's document is reviewed against.
    pub(crate) fn known(&self, before: &Arc<Project>) -> Arc<Project> {
        let turn = self.templates.turn.as_ref();
        let turn = turn.filter(|t| Arc::ptr_eq(&t.before, before));
        turn.map_or_else(|| before.clone(), |t| t.allowed.clone())
    }

    /// New media changed the document the turn began with.
    pub(crate) fn rebase_template(&mut self, old: &Arc<Project>, allowed: Arc<Project>) {
        let Some(working) = &self.chat.working else {
            return;
        };
        if let Some(turn) = &mut self.templates.turn
            && Arc::ptr_eq(&turn.before, old)
        {
            turn.before = working.before.clone();
            turn.allowed = allowed;
        }
    }

    pub(crate) fn template_command(
        &mut self,
        args: &[&str],
        body: &str,
        current: Option<&Project>,
    ) -> Answer<Value> {
        if self.chat.working.is_none() || !self.projects.verify_trust_folder() {
            return Err(CHANGED.into());
        }
        match args {
            ["facts"] => {
                let doc = self.agent_document(current)?;
                let facts = describe(self.projects.library(), &self.projects.open, &doc);
                Ok(json!({"report": facts}))
            }
            ["list"] => Ok(json!({"report": list(&self.projects.library().templates())?})),
            ["show", id] => {
                // Sample file paths belong to the shared store outside the CLI sandbox.
                let slots = show(&self.projects.library().templates(), id, false)?;
                Ok(json!({"report": slots}))
            }
            ["save"] => self.propose_template(body, current),
            ["fill"] => self.fill_template(body, current),
            ["filled"] if current.is_some() => self.template_filled(),
            _ => Err(USAGE.into()),
        }
    }

    /// The CLI names a clip or asset in the reviewed project. Studio keeps
    /// the runtime private and decodes off the UI thread.
    pub(crate) fn measure_template_source(
        &mut self,
        id: &str,
        turn: std::sync::Weak<tempfile::TempDir>,
        reply: std::sync::mpsc::Sender<Answer<String>>,
    ) -> Answer<()> {
        let folder = self.projects.verified_folder().ok_or(CHANGED)?;
        let identity = crate::file_access::directory_id(&folder).map_err(|_| CHANGED)?;
        let project = self.agent_document(None)?;
        let what = json!({"id": id, "what": ["pauses", "loudness", "cuts"]});
        let runtimes = &self.chat.choice.access.runtimes;
        let ffmpeg = crate::models::runtime::binary(runtimes, "ffmpeg").filter(|p| p.is_file());
        std::thread::Builder::new()
            .name("template-measure".into())
            .spawn(move || {
                let stopped = || {
                    turn.strong_count() == 0
                        || crate::file_access::directory_id(&folder).ok().as_ref()
                            != Some(&identity)
                };
                let report = crate::emotion::analysis::measure(
                    &folder,
                    &project,
                    &what,
                    ffmpeg.as_deref(),
                    stopped,
                );
                let _ = reply.send(report.map(|report| json!({"report": report}).to_string()));
            })
            .map(|_| ())
            .map_err(|_| "Cannot start media analysis.".into())
    }

    fn agent_document(&self, current: Option<&Project>) -> Answer<Project> {
        match current {
            Some(draft) => Ok(draft.clone()),
            None => {
                let folder = self.projects.library().folder(&self.projects.open);
                let working = self.chat.working.as_ref().ok_or("No active turn")?;
                crate::watch::review(&folder, Some(&self.known(&working.before)))
                    .map_err(|problems| tools::list(&problems))
            }
        }
    }

    /// Opens the review. Nothing is saved, whatever the person allows an agent to do.
    fn propose_template(&mut self, body: &str, current: Option<&Project>) -> Answer<Value> {
        let plan: Plan =
            serde_json::from_str(body).map_err(|e| format!("Cannot read the choices: {e}."))?;
        let doc = self.agent_document(current)?;
        let (template, report) = draft(&self.projects.files(), &doc, &plan);
        if template.is_none() {
            return Ok(json!({"status": "refused", "report": report.text("Not ready.")}));
        }
        let words = report.text("Fits together.");
        self.review_proposal(doc, &plan)?;
        Ok(json!({
            "status": "awaiting_review",
            "report": words,
            "next": "Waiting for review in Studio. It is not saved until the person agrees."
        }))
    }

    fn fill_template(&mut self, body: &str, current: Option<&Project>) -> Answer<Value> {
        let call: Fill =
            serde_json::from_str(body).map_err(|e| format!("Cannot read the slots: {e}."))?;
        let doc = self.agent_document(current)?;
        let base = self.without_fill(&doc)?;
        let library = self.projects.library().clone();
        let store = library.templates();
        let files = self.projects.files();
        let made = make(&store, &call.template, &base, Some(&files), &call.slots)?;
        let Some(filled) = made.project.filter(|_| !call.dry) else {
            let first = match made.report.stops() {
                true => "Not applied.",
                false => "Fits. Not applied yet.",
            };
            return Ok(json!({"status": "checked", "report": made.report.text(first)}));
        };
        let open = self.projects.open.clone();
        store.bring(&library, &call.template, &made.version.template, &open)?;
        let new: Vec<_> = filled
            .assets
            .iter()
            .filter(|a| doc.asset(&a.id).is_none())
            .cloned()
            .collect();
        // The files come first and stay when the fill is undone, like any other media.
        self.deliver_template(&new)?;
        let mut allowed = filled.clone();
        for track in &mut allowed.tracks {
            track.locked = false;
        }
        // Only the media changed on the way.
        let mut expected = doc;
        expected.assets.clone_from(&filled.assets);
        let before = revision(&expected)?;
        let mut result = json!({
            "status": "applied",
            "report": made.report.text("Applied."),
            "next": "The timeline is new. Read it again before other edits."
        });
        if current.is_none() {
            // Keep the CLI away from the save journal and generated scene index.
            let folder = self.projects.verified_folder().ok_or(CHANGED)?;
            let _guard = emotion_harness::publication(&folder).map_err(|_| CHANGED)?;
            let checked = crate::watch::review(&folder, Some(&expected)).map_err(|_| CHANGED)?;
            if revision(&checked)? != before || !filled.review(&allowed).is_empty() {
                return Err(CHANGED.into());
            }
            emotion_library::save_project(&folder, &filled)
                .map_err(|_| "Could not save the video in the project folder.")?;
            // Studio can confirm its own checked write before replying. Start
            // the watcher against the final locks immediately.
            self.take(filled.clone());
            self.follow_fill(filled.clone(), base, filled)?;
            return Ok(result);
        }
        self.follow_fill(allowed, base, filled.clone())?;
        let code: std::collections::BTreeMap<_, _> = filled
            .scenes
            .iter()
            .map(|(name, code)| (name, code.as_ref()))
            .collect();
        result["before"] = json!(before);
        result["filled"] = json!(filled);
        result["scenes"] = json!(code);
        Ok(result)
    }

    /// The document with the timeline it had before this turn filled a template, if nothing was
    /// changed since.
    fn without_fill(&self, doc: &Project) -> Answer<Project> {
        let working = self.chat.working.as_ref().ok_or("No active turn")?;
        let turn = self.templates.turn.as_ref();
        let turn =
            turn.filter(|t| Arc::ptr_eq(&t.before, &working.before) && same_video(doc, &t.after));
        Ok(match turn {
            Some(turn) => Project {
                title: doc.title.clone(),
                assets: doc.assets.clone(),
                folders: doc.folders.clone(),
                cover: doc.cover.clone(),
                post: doc.post.clone(),
                ..turn.base.clone()
            },
            None => doc.clone(),
        })
    }

    fn deliver_template(&mut self, assets: &[emotion_project::Asset]) -> Answer<()> {
        self.finish_writing();
        self.save();
        self.projects.saver.flush();
        let working = self.chat.working.as_ref().ok_or("No active turn")?;
        let old = working.before.clone();
        let mut allowed = self.known(&old);
        let library = self.projects.library().clone();
        let open = self.projects.open.clone();
        let working = self.chat.working.as_mut().ok_or("No active turn")?;
        delivery::register_as(
            "Template media",
            &library,
            &open,
            &mut self.history,
            &mut working.before,
            &mut allowed,
            assets,
        )?;
        self.rebase_template(&old, allowed);
        let fps = self.history.project().fps;
        let files = self.projects.files();
        for asset in assets {
            self.media.importer.prepare(asset, &files, fps);
        }
        Ok(())
    }

    /// Reads the agent's document against `allowed` from here on.
    fn follow_fill(&mut self, allowed: Project, base: Project, after: Project) -> Answer<()> {
        let folder = self.projects.library().folder(&self.projects.open);
        let waker = self.chat.waker();
        let working = self.chat.working.as_mut().ok_or("No active turn")?;
        let allowed = Arc::new(allowed);
        emotion_library::keep_before(&folder, &allowed)
            .map_err(|_| "Could not prepare the project folder.")?;
        if !working.watcher.finished() {
            let folder = folder.canonicalize().unwrap_or(folder);
            working.watcher = Watcher::spawn(folder, allowed.clone(), waker);
        }
        self.templates.turn = Some(Turn {
            before: working.before.clone(),
            allowed,
            base,
            after,
        });
        self.show_document();
        Ok(())
    }

    /// The agent wrote it. From here the template's locked tracks are as safe as any other.
    fn template_filled(&mut self) -> Answer<Value> {
        let doc = self
            .projects
            .library()
            .load(&self.projects.open)
            .map_err(|e| e.to_string())?;
        let working = self.chat.working.as_ref().ok_or("No active turn")?;
        let Some(turn) = self
            .templates
            .turn
            .as_ref()
            .filter(|t| Arc::ptr_eq(&t.before, &working.before) && same_video(&doc, &t.after))
        else {
            return Ok(json!({"status": "checked"}));
        };
        let (base, after) = (turn.base.clone(), turn.after.clone());
        if doc.review(&turn.allowed).is_empty() {
            self.take(doc);
        }
        self.follow_fill(after.clone(), base, after)?;
        Ok(json!({"status": "checked"}))
    }
}

#[cfg(test)]
mod tests;
