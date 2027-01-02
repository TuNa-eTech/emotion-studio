//! Video templates: what an agent and the screens share. The arithmetic is in `emotion-project`,
//! the files are in `emotion-library`. Here words are measured and files are looked for.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, mpsc};

use emotion_ai_core::Answer;
use emotion_library::Library;
use emotion_library::templates::{Catalog, Store, Summary, Version};
use emotion_project::template::{
    Code, Framing, Item, Kind, Length, Plan, Report, Slot, Template, Values, clock, extract, facts,
    fill, items,
};
use emotion_project::{Clip, Content, Files, Project, Size, Track};
use rune::image::{Pixels, png_rgba_bytes};

use crate::pages::Page;
use crate::studio::Studio;

pub(crate) mod agent;
pub mod form;
pub mod review;
pub mod shelf;

/// What the page of templates shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    List,
    Trash,
    /// Name, note and versions of one.
    Details,
    Review,
    Form,
}

/// What background work hands to the window. The number tells which screen asked.
pub enum News {
    Parts(u64, Vec<Item>, Plan),
    Checked(u64, Box<review::Found>),
    Saved(u64, Answer<Summary>),
    Looked(u64, form::Looked),
    /// A row of the form and its project.
    Made(u64, u64, Answer<String>),
    AllMade(u64),
    /// A project with footage and the words for an agent.
    Ready(u64, u64, Answer<(String, String)>),
    Pictures(Vec<(Sample, Pixels)>),
}

/// A picture of the old video: template, version and slot.
pub type Sample = (String, u64, String);

pub struct State {
    pub turn: Option<agent::Turn>,
    pub view: View,
    pub catalog: Catalog,
    pub details: Option<shelf::Details>,
    pub review: Option<review::Review>,
    /// What was chosen before the video was read again.
    old_rows: Vec<review::Row>,
    pub form: Option<form::Form>,
    pub pictures: HashMap<Sample, Pixels>,
    pub notice: Option<String>,
    pub error: Option<String>,
    /// Files are held over the form.
    pub dropping: bool,
    round: u64,
    tell: mpsc::Sender<News>,
    news: mpsc::Receiver<News>,
}

impl Default for State {
    fn default() -> Self {
        let (tell, news) = mpsc::channel();
        Self {
            turn: None,
            view: View::default(),
            catalog: Catalog::default(),
            details: None,
            review: None,
            old_rows: Vec::new(),
            form: None,
            pictures: HashMap::new(),
            notice: None,
            error: None,
            dropping: false,
            round: 0,
            tell,
            news,
        }
    }
}

impl State {
    fn next(&mut self) -> u64 {
        self.round += 1;
        self.round
    }

    /// An automatic check or save did not finish successfully.
    pub fn waits(&self) -> Option<&review::Review> {
        self.review
            .as_ref()
            .filter(|r| r.agent && !r.opened && r.is_checked() && !r.saving)
    }
}

impl Studio {
    /// Runs `work` beside the window. A snapshot waits for it.
    fn aside(&self, work: impl FnOnce(&dyn Fn(News)) + Send + 'static) {
        let (tell, waker) = (self.templates.tell.clone(), self.waker.clone());
        let run = move || {
            work(&|news| {
                let _ = tell.send(news);
                if let Some(waker) = waker.get() {
                    waker();
                }
            });
        };
        if rune::is_headless() {
            return run();
        }
        let thread = std::thread::Builder::new().name("templates".into());
        if let Err(error) = thread.spawn(run) {
            tracing::error!(%error, "no thread for templates");
        }
    }

    /// Takes in what is done and asks for what is next.
    pub fn poll_templates(&mut self) -> bool {
        let mut changed = false;
        loop {
            let news: Vec<News> = self.templates.news.try_iter().collect();
            changed |= !news.is_empty();
            for news in news {
                match news {
                    News::Parts(round, found, plan) => self.parts_found(round, found, &plan),
                    News::Checked(round, found) => self.review_checked(round, *found),
                    News::Saved(round, saved) => self.template_saved(round, saved),
                    News::Looked(round, looked) => self.form_checked(round, looked),
                    News::Made(round, row, made) => self.video_made(round, row, made),
                    News::AllMade(round) => self.all_videos_made(round),
                    News::Ready(round, row, made) => self.ready_for_agent(round, row, made),
                    News::Pictures(pictures) => self.templates.pictures.extend(pictures),
                }
            }
            if self.pages.now == Page::Templates {
                match self.templates.view {
                    View::Review => self.check_review(),
                    View::Form => self.check_form(),
                    _ => {}
                }
            }
            // The answer is there at once where nothing runs beside the window.
            if !rune::is_headless() || !self.has_template_news() {
                return changed;
            }
        }
    }

    fn has_template_news(&mut self) -> bool {
        match self.templates.news.try_recv() {
            Ok(news) => self.templates.tell.send(news).is_ok(),
            Err(_) => false,
        }
    }
}

/// Reads a sample as small as it is shown.
fn picture(path: &Path) -> Option<Pixels> {
    const MOST: usize = 360;
    let (width, height, rgba) = png_rgba_bytes(&std::fs::read(path).ok()?)?;
    let (w, h) = (width as usize, height as usize);
    let by = w.max(h).div_ceil(MOST).max(1);
    if by == 1 {
        return Some(Pixels::from_rgba(width, height, rgba));
    }
    let (across, down) = (w / by, h / by);
    let mut small = Vec::with_capacity(across * down * 4);
    for y in 0..down {
        for x in 0..across {
            let mut sum = [0usize; 4];
            for (dy, dx) in (0..by).flat_map(|dy| (0..by).map(move |dx| (dy, dx))) {
                let at = ((y * by + dy) * w + x * by + dx) * 4;
                for (sum, byte) in sum.iter_mut().zip(&rgba[at..at + 4]) {
                    *sum += usize::from(*byte);
                }
            }
            small.extend(sum.map(|n| (n / (by * by)) as u8));
        }
    }
    Some(Pixels::from_rgba(across as u32, down as u32, small))
}

/// A try to fill a template.
pub struct Made {
    pub version: Version,
    /// The filled project, if nothing stops it. Files of the template are not there yet.
    pub project: Option<Project>,
    pub report: Report,
}

/// Fills a template on the empty timeline of `base`, whose files are in `files`. Writes nothing.
pub fn make(
    store: &Store,
    id: &str,
    base: &Project,
    files: Option<&Files>,
    values: &Values,
) -> Answer<Made> {
    let version = store.load(id)?;
    let template = &version.template;
    let (project, mut report) = fill(base, template, values);
    report.problems.extend(store.missing(id, template));
    for (slot, value) in values {
        let asset = value.asset.as_deref().and_then(|id| base.asset(id));
        if let Some(asset) = asset
            && files.is_some_and(|files| !files.asset(asset).is_file())
        {
            report.add(
                Code::FileMissing,
                slot,
                format!("the file of {:?} is gone", asset.name),
            );
        }
    }
    let words = |slot: &Slot| {
        let text = values.get(&slot.id).and_then(|v| v.text.clone());
        text.filter(|t| !t.trim().is_empty())
    };
    let said = template
        .slots
        .iter()
        .filter(|s| s.kind == Kind::Words)
        .filter_map(|s| Some((s, words(s)?)));
    let mut clips = Vec::new();
    for (slot, text) in said.clone() {
        for place in &slot.places {
            let mut clip = place.clip.clone();
            clip.content.set_text(&text);
            clips.push(clip);
        }
    }
    let widths = widths(&store.files(id)?, template.size, &clips);
    for (slot, _) in said {
        for place in &slot.places {
            let wide = widths.get(&place.clip.id).copied().unwrap_or_default();
            if let Some(room) = place.room.filter(|room| wide > *room) {
                report.add(
                    Code::TextWide,
                    &slot.id,
                    format!("{wide:.0} px wide, room for {room:.0} px"),
                );
            }
        }
    }
    let project = project.filter(|_| !report.stops());
    Ok(Made {
        version,
        project,
        report,
    })
}

/// How wide words are when drawn, by the id of their clip. Nothing is known where the renderer
/// cannot run, and then nothing is claimed.
fn widths(files: &Files, size: Size, clips: &[Clip]) -> HashMap<String, f32> {
    if clips.is_empty() {
        return HashMap::new();
    }
    let mut doc = Project::new("Words");
    doc.size = size;
    doc.tracks.clear();
    doc.duration = 1;
    for clip in clips {
        doc.tracks.push(Track {
            id: clip.id.clone(),
            name: String::new(),
            ..Track::default()
        });
        doc.clips.push(Clip {
            track: clip.id.clone(),
            start: 0,
            duration: 1,
            motion: [[0.0; 2]; 2],
            fade: [0, 0],
            ..clip.clone()
        });
    }
    match emotion_render::boxes(&Arc::new(doc), &Arc::new(files.clone()), 0) {
        Ok(boxes) => boxes.into_iter().map(|b| (b.clip, b.rect[2])).collect(),
        Err(error) => {
            tracing::warn!(%error, "words were not measured");
            HashMap::new()
        }
    }
}

/// Makes a template of a video and tries it. Writes nothing.
pub fn draft(files: &Files, project: &Project, plan: &Plan) -> (Option<Template>, Report) {
    let (template, report) = extract(project, plan);
    let Some(mut template) = template else {
        return (None, report);
    };
    // Words that were there fitted, whatever the arithmetic says.
    let old = |id: &str| project.clip(id).cloned();
    let places = || template.slots.iter().flat_map(|s| &s.places);
    let clips: Vec<_> = places()
        .filter(|p| p.room.is_some())
        .filter_map(|p| old(&p.clip.id))
        .collect();
    let widths = widths(files, project.size, &clips);
    for place in template.slots.iter_mut().flat_map(|s| &mut s.places) {
        if let (Some(room), Some(width)) = (&mut place.room, widths.get(&place.clip.id)) {
            *room = room.max(width.ceil());
        }
    }
    (Some(template), report)
}

/// The parts of a video with what the library knows about them.
pub fn describe(library: &Library, open: &str, project: &Project) -> String {
    let found = items(project, &library.seen(open, project));
    match found.is_empty() {
        true => "The timeline is empty.".into(),
        false => facts(project, &found),
    }
}

pub fn list(store: &Store) -> Answer<String> {
    let catalog = store.list()?;
    let mut lines: Vec<_> = catalog
        .templates
        .iter()
        .filter(|t| !t.trashed)
        .map(|t| {
            let length = match t.follows {
                true => format!("about {:.1} s, follows the footage", t.seconds),
                false => format!("{:.1} s", t.seconds),
            };
            let about = match t.about.is_empty() {
                true => String::new(),
                false => format!("  {:?}", t.about),
            };
            format!(
                "{}  {:?}  {}, {length}  asks for {}{about}",
                t.id,
                t.name,
                t.size.name(),
                t.slots.join(", ")
            )
        })
        .collect();
    if lines.is_empty() {
        lines.push("There are no video templates yet.".into());
    }
    if catalog.newer > 0 {
        lines.push(format!(
            "{} more need a newer Emotion Studio.",
            catalog.newer
        ));
    }
    Ok(lines.join("\n"))
}

/// What a slot takes, in a line for people and agents alike.
pub fn takes(template: &Template, slot: &Slot) -> String {
    let seconds = |frames: u32| f64::from(frames) / f64::from(template.fps);
    let mut facts = Vec::new();
    let longest = slot.places.iter().map(|p| p.clip.duration).max();
    match slot.kind {
        Kind::Words => {
            let size = |clip: &Clip| clip.content.font_size().unwrap_or_default();
            let tightest = slot
                .places
                .iter()
                .filter_map(|p| Some((p.room?, size(&p.clip))))
                .min_by(|a, b| (a.0 / a.1.max(1.0)).total_cmp(&(b.0 / b.1.max(1.0))));
            facts.push("words".into());
            if let Some((room, size)) = tightest {
                facts.push(format!("one line up to {room:.0} px at {size:.0} px"));
            }
            let clips = slot.places.iter().map(|p| &p.clip);
            let boxes = clips.filter_map(|c| c.content.style()?.width);
            if let Some(width) = boxes.min_by(f32::total_cmp) {
                facts.push(format!("lines break at {width:.0} px"));
            }
        }
        Kind::Picture | Kind::Sound => {
            facts.push(match slot.kind {
                Kind::Sound => "sound".into(),
                _ => "video or picture".to_owned(),
            });
            facts.push(match template.length == Length::Follows(slot.id.clone()) {
                true => format!(
                    "any length from {:.1} s, was {:.1} s",
                    seconds(template.shortest),
                    seconds(longest.unwrap_or_default())
                ),
                false => format!("{:.1} s", seconds(longest.unwrap_or_default())),
            });
            match slot.places.first().and_then(|p| p.framing) {
                Some(Framing::Cover { .. }) => facts.push("covers the frame".into()),
                Some(Framing::Inside([_, _, w, h])) => {
                    facts.push(format!("fits into {w:.0} × {h:.0} px"));
                }
                None => {}
            }
            if slot.sound && slot.kind == Kind::Picture {
                facts.push("with sound".into());
            }
        }
    }
    if slot.places.len() > 1 {
        facts.push(format!("in {} places", slot.places.len()));
    }
    if slot.optional {
        facts.push("optional".into());
    }
    facts.join(", ")
}

pub fn show(store: &Store, id: &str, pictures: bool) -> Answer<String> {
    let version = store.load(id)?;
    let template = &version.template;
    let length = match template.length {
        Length::Fixed => "always this long",
        Length::Follows(_) => "as long as its footage needs",
    };
    let mut lines = vec![format!(
        "{:?}  {}, {} fps, {}, {length}",
        template.name,
        template.size.name(),
        template.fps,
        clock(template.duration, template.fps)
    )];
    if !template.about.is_empty() {
        lines.push(format!("for: {:?}", template.about));
    }
    for slot in &template.slots {
        let mut line = format!(
            "slot {}  {:?}  {}",
            slot.id,
            slot.name,
            takes(template, slot)
        );
        if !slot.hint.is_empty() {
            line += &format!("  hint: {:?}", slot.hint);
        }
        if pictures && let Some(path) = store.sample(id, version.revision, &slot.id) {
            line += &format!("  old video: {}", path.display());
        }
        lines.push(line);
    }
    let kept = template.kept.iter().map(|k| match &k.clip.content {
        Content::Text { text, .. } => format!("{text:?}"),
        _ => k.clip.label.clone(),
    });
    lines.push(format!(
        "stays as it is: {}",
        kept.collect::<Vec<_>>().join(", ")
    ));
    for remake in &template.remake {
        let look = match remake
            .sample
            .as_ref()
            .map(|c| serde_json::to_string(&c.content))
        {
            Some(Ok(look)) => format!("  look: {look}"),
            _ => String::new(),
        };
        lines.push(format!("left to make: {}{look}", remake.name));
    }
    if !version.made_with.is_empty() {
        lines.push(format!(
            "made with {}: ask before attaching it again",
            version.made_with.join(" and ")
        ));
    }
    for problem in store.missing(id, template) {
        lines.push(format!("! {} {}", problem.at, problem.words));
    }
    Ok(lines.join("\n"))
}

/// The library a project folder is in.
pub(crate) fn library(folder: &Path) -> Answer<(Library, String)> {
    let gone = "This is not a project of Emotion Studio.";
    let folder = folder.canonicalize().map_err(|_| gone)?;
    let id = folder.file_name().and_then(|n| n.to_str()).ok_or(gone)?;
    let root = folder.parent().ok_or(gone)?;
    Ok((Library::open(root).map_err(|_| gone)?, id.into()))
}

/// The names of what a project was made with, to be asked for again.
pub fn made_with(library: &Library, project: &str) -> Vec<String> {
    let kits = emotion_library::brand::Store::new(library.root());
    let kit = kits
        .pin(project)
        .ok()
        .flatten()
        .and_then(|pin| kits.version(&pin).ok())
        .map(|kit| format!("Brand Kit {:?}", kit.name));
    let profiles = emotion_library::dna::Store::new(library.root());
    let dna = profiles
        .pin(project)
        .ok()
        .flatten()
        .and_then(|pin| profiles.version(&pin).ok())
        .map(|dna| format!("Creative DNA {:?}", dna.name));
    kit.into_iter().chain(dna).collect()
}
