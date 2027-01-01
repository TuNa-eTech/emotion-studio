//! Fonts in an agent's turn. An agent has neither the network nor the folder of the media, so the
//! app gets a font for it and tells how to write in it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Weak, mpsc};
use std::time::{Duration, Instant};

use emotion_ai_core::Answer;
use emotion_project::{Asset, Content, Files, Media, Project};
use emotion_render::ProjectFont;
use serde_json::{Value, json};

use super::{Order, Source, Style, Wanted, catalog, google, names, numbers, of_brand, style};
use crate::ai::bridge;
use crate::chat::Note;
use crate::studio::Studio;
use crate::tools;

const USAGE: &str = "studio fonts | studio fonts search WORDS | studio fonts add \"FAMILY:400,700i\"… | studio fonts release CLIP_ID…";
/// How long the fonts of one call may take. What is there by then is kept for the next call.
pub const PATIENCE: Duration = Duration::from_secs(90);
/// The most families one turn can add.
const TURN: usize = 24;
/// How many families a search shows, of each place.
const SHOWN: usize = 15;

/// What the turn of an agent adds.
pub struct State {
    turn: Option<Turn>,
    sender: mpsc::Sender<Done>,
    done: mpsc::Receiver<Done>,
}

#[derive(Default)]
struct Turn {
    /// Gone when the turn is over, which also ends a download.
    alive: Arc<()>,
    added: BTreeMap<String, BTreeSet<Style>>,
    /// The texts that the person wants out of the font of their brand kit.
    released: BTreeSet<String>,
}

struct Done {
    turn: Weak<()>,
    project: String,
    reply: mpsc::Sender<Answer<String>>,
    result: Answer<Brought>,
}

struct Brought {
    /// With their family and style.
    fonts: Vec<(Asset, String, Style)>,
    /// What the agent reads.
    report: String,
}

impl Default for State {
    fn default() -> Self {
        let (sender, done) = mpsc::channel();
        Self {
            turn: None,
            sender,
            done,
        }
    }
}

impl State {
    /// Ends the turn and says what it did, for the person to read.
    pub fn end_turn(&mut self, before: &Project, after: &Project) -> Vec<Note> {
        let Some(turn) = self.turn.take() else {
            return Vec::new();
        };
        let family =
            |(name, styles): (String, BTreeSet<Style>)| format!("{name} ({})", names(styles));
        let families: Vec<_> = turn.added.into_iter().map(family).collect();
        let brand: BTreeMap<_, _> = before.branded().collect();
        let left = texts(after).filter(|(id, _, font)| {
            let old = brand.get(id).filter(|_| turn.released.contains(*id));
            old.is_some_and(|old| *font != Some(*old))
        });
        let left: Vec<_> = left
            .map(|(_, words, _)| format!("“{}”", start(words)))
            .collect();
        let notes = [
            (families, Note::Fonts as fn(String) -> Note),
            (left, Note::Released),
        ];
        let notes = notes.into_iter().filter(|(what, _)| !what.is_empty());
        notes.map(|(what, note)| note(what.join(", "))).collect()
    }

    pub fn released(&self, known: Arc<Project>) -> Arc<Project> {
        let released = self.turn.iter().flat_map(|turn| &turn.released);
        let released: Vec<_> = released.collect();
        if released.is_empty() {
            return known;
        }
        let mut known = Project::clone(&known);
        known.release_fonts(&released);
        Arc::new(known)
    }
}

/// The start of a text, to tell it from the others.
fn start(words: &str) -> String {
    let line = words.lines().next().unwrap_or_default();
    match line.char_indices().nth(40) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line.to_owned(),
    }
}

/// `studio fonts …` in the agent's process.
pub fn command(args: &[&str], folder: &Path) -> Answer<String> {
    let ask = || -> Answer<String> {
        let reply = bridge::command(&[&["fonts"], args].concat(), folder)?;
        let reply: Value = serde_json::from_str(&reply).map_err(|_| "Invalid Studio reply")?;
        Ok(reply["report"]
            .as_str()
            .ok_or("Invalid Studio reply")?
            .into())
    };
    match args {
        ["add", _, ..] => Ok(format!(
            "{}\nproject.json has new assets. Read it again before you change it.",
            ask()?
        )),
        ["release", ids @ ..] if !ids.is_empty() => {
            // A document that cannot be read is told before anything changes.
            tools::load(folder)?;
            let words = ask()?;
            let doc = tools::load(folder)?;
            let mut free = doc.clone();
            free.release_fonts(ids);
            if free != doc {
                crate::agent_tools::replace(folder, &doc, &free)?;
            }
            Ok(format!(
                "{words}\nRead project.json again before you change it."
            ))
        }
        ["search", words @ ..] if !words.is_empty() => Ok(search(&words.join(" "), folder)),
        [] | ["list"] => Ok(list(&tools::load(folder)?, &tools::files(folder))),
        _ => Err(USAGE.into()),
    }
}

/// The same for Emotion, on its own thread. `None` is for Studio.
pub fn answer(args: &[&str], folder: &Path, doc: &Project) -> Option<String> {
    match args {
        ["fonts"] => Some(list(doc, &tools::files(folder))),
        ["fonts", "search", words] => Some(search(words, folder)),
        _ => None,
    }
}

/// How text names a font, and a scene its family.
fn describe(asset: &Asset, font: &ProjectFont) -> String {
    let weights = match font.weights() {
        Some([from, to]) => format!("every weight from {from} to {to} with style.weight"),
        None => style(font).to_string(),
    };
    format!(
        "{} · family {:?}, {weights}\n  Text.font {:?}, asset {:?}",
        font.name(),
        font.family(),
        font.hash(),
        asset.id
    )
}

/// The fonts of a project and what is written in them.
fn list(project: &Project, files: &Files) -> String {
    let mut lines = vec!["Inter · comes with the app, for text without a font".to_owned()];
    for asset in project.assets.iter().filter(|a| a.media == Media::Font) {
        let used: Vec<_> = project.uses(&asset.id).map(|c| c.id.as_str()).collect();
        let used = match used.is_empty() {
            true => "not used yet".into(),
            false => format!("used by {}", used.join(", ")),
        };
        lines.push(match ProjectFont::open(&files.asset(asset)) {
            Ok(font) => format!("{}, {used}", describe(asset, &font)),
            Err(_) => format!("{} · its file is missing, {used}", asset.name),
        });
    }
    // A brand kit brings fonts that are no assets.
    let brand = texts(project).filter_map(|(_, _, font)| font);
    let brand: BTreeSet<_> = brand
        .filter(|hash| project.font_asset(hash).is_none())
        .collect();
    for hash in brand {
        let path = files.font(hash).ok();
        let font = path.and_then(|path| ProjectFont::open(&path).ok());
        let name = font.map_or("its file is missing".into(), |font| font.name());
        lines.push(format!("{name} · from the Brand Kit, Text.font {hash:?}"));
    }
    lines.extend(notes(project, files));
    lines.join("\n")
}

fn search(words: &str, folder: &Path) -> String {
    let (place, words) = Source::split(words);
    let words = words.trim();
    let wish = catalog::Wish::read(words);
    let named = |family: &str| {
        let family = catalog::plain(family);
        wish.names.iter().all(|name| family.contains(name))
    };
    // Files do not say what kind of font they are, so only names count outside Google.
    let by_name = !wish.names.is_empty() || words.is_empty();
    let within = |wanted: Source| place.is_none_or(|place| place == wanted);
    let mut lines = Vec::new();
    if within(Source::Brand) && by_name {
        let library = crate::templates::library(folder);
        let fonts = library
            .map(|(library, id)| of_brand(&library, &id))
            .unwrap_or_default();
        let fonts: Vec<_> = fonts.iter().filter(|font| named(font.family())).collect();
        if !fonts.is_empty() {
            lines.push("In the Brand Kit of this project:".into());
        }
        let line = |font: &&ProjectFont| format!("- brand:{} · {}", font.family(), style(font));
        lines.extend(fonts.iter().map(line));
    }
    if within(Source::Google) {
        let (found, unknown) = catalog::search(words);
        lines.push(format!(
            "Google Fonts, {} families, most used first:",
            found.len()
        ));
        if !unknown.is_empty() {
            lines.push(format!("(nothing is known about {})", unknown.join(", ")));
        }
        lines.extend(found.iter().take(SHOWN).map(|family| {
            format!(
                "- {} · {} · {} · {}",
                family.name,
                family.kind,
                numbers(&family.styles),
                family.scripts.replace(',', ", ")
            )
        }));
    }
    if within(Source::Mac) && by_name {
        let mut families: BTreeMap<String, Vec<Style>> = BTreeMap::new();
        for font in emotion_render::installed_fonts() {
            if named(&font.family) {
                let styles = families.entry(font.family.clone()).or_default();
                styles.push(super::installed_style(&font));
            }
        }
        let shown = if words.is_empty() { usize::MAX } else { SHOWN };
        if !families.is_empty() {
            lines.push("On this computer:".into());
        }
        let families = families.iter().take(shown);
        lines.extend(families.map(|(name, styles)| format!("- {name} · {}", numbers(styles))));
    }
    lines.push(
        "Words for a search: part of a name, serif, sans, display, handwriting, monospace, bold, \
         italic, a script such as vietnamese, mac: for the fonts of this computer, or brand: for those \
         of the Brand Kit."
            .into(),
    );
    lines.join("\n")
}

/// The words of a project, with the clip or layer they are in and their font.
fn texts(project: &Project) -> impl Iterator<Item = (&str, &str, Option<&str>)> {
    let clips = project.clips.iter().map(|c| (c.id.as_str(), &c.content));
    let layers = project.cover.iter().flat_map(|cover| &cover.layers);
    let layers = layers.map(|l| (l.id.as_str(), &l.content));
    clips
        .chain(layers)
        .filter_map(|(id, content)| match content {
            Content::Text { text, font, .. } => Some((id, text.as_str(), font.as_deref())),
            _ => None,
        })
}

/// A family of Google with these letters.
pub(super) fn family_for(letter: char) -> Option<&'static str> {
    Some(match letter as u32 {
        0x0590..=0x05ff => "Noto Sans Hebrew",
        0x0600..=0x06ff | 0x0750..=0x077f => "Noto Sans Arabic",
        0x0900..=0x097f => "Noto Sans Devanagari",
        0x0e00..=0x0e7f => "Noto Sans Thai",
        0x3040..=0x30ff => "Noto Sans JP",
        0x1100..=0x11ff | 0xac00..=0xd7af => "Noto Sans KR",
        0x3000..=0x303f | 0x3400..=0x9fff | 0xf900..=0xfaff => "Noto Sans SC",
        0x2600..=0x27bf | 0x1f000..=0x1faff => "Noto Color Emoji",
        0x0100..=0x024f | 0x1e00..=0x1eff => "Be Vietnam Pro",
        0x0370..=0x052f => "Noto Sans",
        _ => return None,
    })
}

/// What the fonts of a project lack, in the words of an agent: a picture would show it, but only
/// to somebody who looks at each of them.
pub fn notes(project: &Project, files: &Files) -> Vec<String> {
    let mut notes = Vec::new();
    let mut fonts: BTreeMap<&str, Option<ProjectFont>> = BTreeMap::new();
    for asset in &project.assets {
        if let Some(hash) = asset.font() {
            fonts.insert(hash, ProjectFont::open(&files.asset(asset)).ok());
        }
    }
    for (_, _, hash) in texts(project) {
        if let Some(hash) = hash
            && !fonts.contains_key(hash)
        {
            let path = files.font(hash).ok();
            fonts.insert(hash, path.and_then(|path| ProjectFont::open(&path).ok()));
        }
    }
    for (id, text, hash) in texts(project) {
        let missing = match hash.map(|hash| &fonts[hash]) {
            Some(None) => {
                notes.push(format!(
                    "{id:?}: the file of its font is missing, so the video cannot be exported"
                ));
                continue;
            }
            Some(Some(font)) => font.missing(text),
            None => emotion_render::missing_letters(text),
        };
        if missing.is_empty() {
            continue;
        }
        let letters: String = missing.iter().collect();
        let others = fonts.values().flatten();
        let other = others.into_iter().find(|f| f.missing(&letters).is_empty());
        notes.push(match other {
            Some(other) => format!(
                "{id:?}: its font has no “{letters}”, which is drawn in {}",
                other.name()
            ),
            None => {
                let family = missing.iter().find_map(|letter| family_for(*letter));
                let hint = family.map_or("search for a font with them".into(), |family| {
                    format!("add {family} or another font with them")
                });
                format!("{id:?}: its font has no “{letters}”, which shows as boxes: {hint}")
            }
        });
    }
    let families: BTreeSet<_> = fonts.values().flatten().map(|f| f.family()).collect();
    for (name, code) in &project.scenes {
        for family in named_in(code) {
            if family != "Inter" && !families.contains(family) {
                notes.push(format!(
                    "scene {name:?}: there is no font {family:?} in the project, so Inter stands in"
                ));
            }
        }
    }
    notes
}

/// The families that the code of a scene writes out.
fn named_in(code: &str) -> BTreeSet<&str> {
    let mut named = BTreeSet::new();
    for start in ["font-family=\"", "family: \"", "default_font: \""] {
        for rest in code.split(start).skip(1) {
            if let Some((family, _)) = rest.split_once('"') {
                // The first one counts, as in CSS.
                let first = family.split(',').next().unwrap_or(family);
                named.insert(first.trim().trim_matches('\''));
            }
        }
    }
    // What is made by code is not known before it runs.
    named.retain(|family| !family.is_empty() && !family.contains(['{', '}']));
    named
}

/// What was added, for the agent: how to use it and which words it cannot write.
fn report(added: &[super::Added], project: &Project) -> String {
    let mut lines = vec!["The project has these fonts now:".to_owned()];
    for added in added {
        lines.push(format!("- {}", describe(&added.asset, &added.font)));
        let words: String = texts(project).map(|(_, text, _)| text).collect();
        let missing: String = added.font.missing(&words).iter().collect();
        if !missing.is_empty() {
            lines.push(format!("  It has no “{missing}”, which is in this video"));
        }
    }
    lines.push(
        "Set Text.font of a clip or cover layer to write in one. Scenes name the family and its \
         font-weight, or use scene.font."
            .into(),
    );
    lines.join("\n")
}

impl Studio {
    /// Gets fonts for the agent. It answers later, as a download takes its time.
    pub(crate) fn add_fonts(
        &mut self,
        args: &[&str],
        draft: Option<&Arc<Project>>,
        reply: &mpsc::Sender<Answer<String>>,
    ) -> Answer<()> {
        let ["add", wanted @ ..] = args else {
            return Err(USAGE.into());
        };
        let wanted: Vec<_> = wanted
            .iter()
            .map(|w| Wanted::read(w))
            .collect::<Result<_, _>>()?;
        if wanted.is_empty() {
            return Err(USAGE.into());
        }
        let folder = self.projects.verified_folder();
        let folder = folder.ok_or("The project folder changed.")?;
        let identity = crate::file_access::directory_id(&folder).map_err(|e| e.to_string())?;
        let turn = self.fonts.agent.turn.get_or_insert_default();
        if turn.added.len() + wanted.len() > TURN {
            return Err(format!(
                "This turn added {} font families. Ask the person before you add more.",
                turn.added.len()
            ));
        }
        // Words that are not saved yet count too.
        let doc = draft.unwrap_or_else(|| self.history.project()).clone();
        let order = Order {
            wanted,
            library: self.projects.library().clone(),
            project: self.projects.open.clone(),
            assets: self.history.project().assets.clone(),
            branded: doc.branded().map(|(_, hash)| hash.to_owned()).collect(),
        };
        let (turn, asked) = (Arc::downgrade(&turn.alive), draft.map(Arc::downgrade));
        let (sender, waker, reply) = (
            self.fonts.agent.sender.clone(),
            self.waker.clone(),
            reply.clone(),
        );
        let work = move || {
            let until = Instant::now() + PATIENCE;
            let stopped = || {
                let gone = asked
                    .as_ref()
                    .is_some_and(|draft| draft.strong_count() == 0);
                let moved =
                    || crate::file_access::directory_id(&folder).ok().as_ref() != Some(&identity);
                gone || turn.strong_count() == 0 || moved()
            };
            let get = |url: &str, max: u64| google::get(url, max, until);
            let result = order.fill(&get, &stopped).map(|added| {
                let name = |a: super::Added| (a.asset.clone(), a.font.family().into(), a.style());
                Brought {
                    report: report(&added, &doc),
                    fonts: added.into_iter().map(name).collect(),
                }
            });
            let _ = sender.send(Done {
                turn,
                project: order.project,
                reply,
                result,
            });
            if let Some(waker) = waker.get() {
                waker();
            }
        };
        std::thread::Builder::new()
            .name("fonts".into())
            .spawn(work)
            .map(|_| ())
            .map_err(|_| "Cannot start the download.".into())
    }

    /// Lets the agent write texts in another font than that of their brand kit, for this turn.
    /// Its own document is for the caller to change.
    pub(crate) fn release_fonts(&mut self, ids: &[&str]) -> Answer<Value> {
        if ids.is_empty() {
            return Err(USAGE.into());
        }
        let folder = self
            .projects
            .verified_folder()
            .ok_or("The project folder changed.")?;
        let working = self.chat.working.as_ref().ok_or("No active turn")?;
        let before = working.before.clone();
        let known = self.known(&before);
        for id in ids {
            let track = known.clip(id).map(|clip| &clip.track);
            if known
                .tracks
                .iter()
                .any(|t| t.locked && Some(&t.id) == track)
            {
                return Err(format!(
                    "{id:?} is on a locked track. Only the person can unlock it."
                ));
            }
            if !known.branded().any(|(text, _)| text == *id) {
                return Err(format!(
                    "{id:?} is no text from before this turn in a Brand Kit font. Leave it out: \
                     its font is free already."
                ));
            }
        }
        let turn = self.fonts.agent.turn.get_or_insert_default();
        turn.released.extend(ids.iter().map(|id| (*id).to_owned()));
        let known = self.known(&before);
        emotion_library::keep_before(&folder, &known)
            .map_err(|_| "Could not prepare the project folder.")?;
        self.review_against(known);
        Ok(json!({"report": format!(
            "No longer in their Brand Kit font: {}. They are in Inter until you set another \
             Text.font. Tell the person that they left the Brand Kit font.",
            ids.join(", ")
        )}))
    }

    /// Puts fonts that are there into the document and answers the agent.
    pub(crate) fn poll_fonts(&mut self) -> bool {
        if !self.chat.is_working() {
            self.fonts.agent.turn = None;
        }
        let Ok(done) = self.fonts.agent.done.try_recv() else {
            return false;
        };
        let answer = match done.result {
            // The person went on without it.
            _ if done.turn.strong_count() == 0 || done.project != self.projects.open => {
                Err("The turn is over.".into())
            }
            Ok(Brought { fonts, report }) => {
                let assets: Vec<_> = fonts.iter().map(|(asset, ..)| asset.clone()).collect();
                let old = self.history.project().clone();
                let new = |asset: &Asset| old.asset(&asset.id).is_none();
                let delivered = self.deliver_in_turn("Add fonts", &assets);
                if delivered.is_ok()
                    && let Some(turn) = &mut self.fonts.agent.turn
                {
                    for (asset, family, style) in fonts {
                        if new(&asset) {
                            turn.added.entry(family).or_default().insert(style);
                        }
                    }
                }
                delivered.map(|()| json!({ "report": report }).to_string())
            }
            Err(why) => Err(why),
        };
        let _ = done.reply.send(answer);
        true
    }
}
