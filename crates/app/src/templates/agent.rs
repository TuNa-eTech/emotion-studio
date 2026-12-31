//! Templates in an agent's turn. Studio checks a fill, copies the template's files and hands the
//! document back. The agent's own process writes it, under the permissions it works with. A new
//! template only ever goes to the review.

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
        ["facts"] => {
            let (library, id) = super::library(folder)?;
            Ok(describe(&library, &id, &tools::load(folder)?))
        }
        ["list"] => list(&super::library(folder)?.0.templates()),
        ["show", id] => show(&super::library(folder)?.0.templates(), id, true),
        ["measure", id] => {
            let reply: Value = parse(&bridge::command(&["template", "measure"], folder)?)?;
            let ffmpeg = reply["ffmpeg"].as_str().map(Path::new);
            let what = json!({"id": id, "what": ["pauses", "loudness", "cuts"]});
            let project = tools::load(folder)?;
            crate::emotion::analysis::measure(folder, &project, &what, ffmpeg, || false)
        }
        ["save", _] => {
            let reply = bridge::command(&[&["template"], args].concat(), folder)?;
            Ok(text(&parse(&reply)?))
        }
        ["fill", _] => {
            let reply = parse(&bridge::command(&[&["template"], args].concat(), folder)?)?;
            if reply.get("filled").is_none() {
                return Ok(text(&reply));
            }
            write(folder, &reply)?;
            // A lost confirmation cannot turn a filled template into a failed one.
            let _ = bridge::command(&["template", "filled"], folder);
            Ok(text(&reply))
        }
        _ => Err(USAGE.into()),
    }
}

/// Puts a filled template into the project file, if that is still what Studio filled.
fn write(folder: &Path, reply: &Value) -> Answer<()> {
    let doc = handed(reply)?;
    let (library, id) = super::library(folder)?;
    let there = library.load(&id).map_err(|_| CHANGED)?;
    if reply["before"] != revision(&there)? || folder.join("project.json").is_symlink() {
        return Err(CHANGED.into());
    }
    emotion_library::save_project(folder, &doc)
        .map_err(|_| "Could not save the video in the project folder.".into())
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
        match args {
            ["measure"] => {
                let runtimes = &self.chat.choice.access.runtimes;
                let ffmpeg = crate::models::runtime::binary(runtimes, "ffmpeg");
                Ok(json!({"ffmpeg": ffmpeg.filter(|p| p.is_file())}))
            }
            ["save"] => self.propose_template(body, current),
            ["fill"] => self.fill_template(body, current),
            ["filled"] => self.template_filled(),
            _ => Err(USAGE.into()),
        }
    }

    fn agent_document(&self, current: Option<&Project>) -> Answer<Project> {
        match current {
            Some(draft) => Ok(draft.clone()),
            None => {
                let library = self.projects.library();
                library.load(&self.projects.open).map_err(|e| e.to_string())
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
        if current.is_none() && library.load(&open).ok().as_ref() != Some(&expected) {
            return Err(CHANGED.into());
        }
        self.follow_fill(allowed, base, filled.clone())?;
        let code: std::collections::BTreeMap<_, _> = filled
            .scenes
            .iter()
            .map(|(name, code)| (name, code.as_ref()))
            .collect();
        Ok(json!({
            "status": "applied",
            "filled": filled,
            "scenes": code,
            "before": before,
            "report": made.report.text("Applied."),
            "next": "The timeline is new. Read it again before other edits."
        }))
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
