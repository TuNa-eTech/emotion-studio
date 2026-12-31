//! New videos from a template: one row for each. Files are looked at where they lie and only
//! copied once a project is made.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use emotion_ai_core::Answer;
use emotion_library::Library;
use emotion_library::templates::Version;
use emotion_project::template::{Code, Kind, Report, Slot, Template, Value, Values};
use emotion_project::{Asset, Media, Project};
use rune::{FileDialogOptions, TextEdit, Tx};

use super::{News, View, make};
use crate::importer::{IMAGES, SOUNDS, VIDEOS, import, inspect};
use crate::pages::Page;
use crate::studio::Studio;

/// Most videos of one go. More would only hide what is wrong with one of them.
pub const MOST: usize = 50;

#[derive(Clone, Default)]
pub struct Field {
    pub file: Option<PathBuf>,
    pub words: TextEdit,
    /// Where in the file to begin, in seconds.
    pub from: TextEdit,
}

/// What a slot is asked to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    file: Option<PathBuf>,
    words: String,
    from: f64,
}

type Asks = BTreeMap<String, Ask>;

#[derive(Default, PartialEq)]
pub enum Stage {
    #[default]
    Open,
    Making,
    /// The id of its project.
    Made(String),
    Failed(String),
}

#[derive(Default)]
pub struct Row {
    /// Stays with the row while others come and go.
    pub key: u64,
    pub title: TextEdit,
    /// The person wrote the title. Until then it follows the footage.
    pub titled: bool,
    pub fields: BTreeMap<String, Field>,
    checked: Option<(Asks, Report)>,
    pub stage: Stage,
}

impl Row {
    fn asks(&self) -> Asks {
        let ask = |field: &Field| Ask {
            file: field.file.clone(),
            words: field.words.text.trim().into(),
            from: seconds(&field.from.text),
        };
        let fields = self.fields.iter();
        fields.map(|(id, f)| (id.clone(), ask(f))).collect()
    }

    /// What the last check found, if nothing changed since.
    pub fn report(&self) -> Option<&Report> {
        let (asks, report) = self.checked.as_ref()?;
        (*asks == self.asks()).then_some(report)
    }

    pub fn can_make(&self) -> bool {
        matches!(self.stage, Stage::Open | Stage::Failed(_))
            && self.report().is_some_and(|r| !r.stops())
    }

    /// Nothing was put in yet, so nothing is wrong yet.
    pub fn is_blank(&self) -> bool {
        self.asks()
            .values()
            .all(|a| a.file.is_none() && a.words.is_empty())
    }
}

/// `1.5`, or `1,5` as many people write it.
fn seconds(text: &str) -> f64 {
    let n = text.trim().replace(',', ".").parse::<f64>();
    n.ok().filter(|n| n.is_finite() && *n > 0.0).unwrap_or(0.0)
}

pub struct Form {
    pub(super) round: u64,
    pub id: String,
    pub version: Version,
    pub rows: Vec<Row>,
    /// The row whose slots are shown.
    pub open: usize,
    /// Files that were looked at, and why some cannot be used.
    pub known: HashMap<PathBuf, Result<Asset, String>>,
    checking: bool,
    pub making: bool,
    next: u64,
}

impl Form {
    fn new(round: u64, id: &str, version: Version) -> Self {
        let mut form = Self {
            round,
            id: id.into(),
            version,
            rows: Vec::new(),
            open: 0,
            known: HashMap::new(),
            checking: false,
            making: false,
            next: 0,
        };
        form.add();
        form
    }

    pub fn template(&self) -> &Template {
        &self.version.template
    }

    /// The slot that differs most from video to video: the one that sets the length, else the
    /// first for footage.
    pub fn main(&self) -> Option<&Slot> {
        let template = self.template();
        let footage = || template.slots.iter().find(|s| s.kind == Kind::Picture);
        template.main().or_else(footage)
    }

    pub fn is_busy(&self) -> bool {
        self.making || self.checking
    }

    /// Another video, with the words and files of the open one but for its footage.
    pub fn add(&mut self) -> Option<usize> {
        if self.rows.len() >= MOST {
            return None;
        }
        let main = self.main().map(|s| s.id.clone());
        let mut fields = match self.rows.get(self.open) {
            Some(row) => row.fields.clone(),
            None => {
                let slots = self.template().slots.iter();
                slots.map(|s| (s.id.clone(), Field::default())).collect()
            }
        };
        if let Some(field) = main.and_then(|id| fields.get_mut(&id)) {
            *field = Field::default();
        }
        self.next += 1;
        let title = self.free_title(&self.template().name);
        self.rows.push(Row {
            key: self.next,
            title: TextEdit::new(title),
            fields,
            ..Row::default()
        });
        Some(self.rows.len() - 1)
    }

    fn free_title(&self, title: &str) -> String {
        let taken = self.rows.iter().map(|r| r.title.text.as_str());
        crate::projects::free_title(title, taken)
    }

    pub fn remove(&mut self, index: usize) {
        if self.rows.len() > 1 && index < self.rows.len() && !self.making {
            self.rows.remove(index);
            if self.open > index || self.open >= self.rows.len() {
                self.open -= 1;
            }
        }
    }

    pub fn put(&mut self, row: usize, slot: &str, file: PathBuf) {
        let main = self.main().is_some_and(|s| s.id == slot);
        let name = file.file_stem().map(|n| n.to_string_lossy().into_owned());
        let Some(at) = self.rows.get(row).filter(|r| r.stage != Stage::Making) else {
            return;
        };
        let title = name.filter(|_| main && !at.titled).map(|name| {
            let others = self.rows.iter().enumerate().filter(|(i, _)| *i != row);
            let taken = others.map(|(_, r)| r.title.text.as_str());
            crate::projects::free_title(&name, taken)
        });
        let at = &mut self.rows[row];
        if let Some(title) = title {
            at.title = TextEdit::new(title);
        }
        let Some(field) = at.fields.get_mut(slot) else {
            return;
        };
        field.file = Some(file);
        field.from = TextEdit::default();
    }

    /// Puts files where they fit: into empty slots of the open video, and the rest each into a
    /// video of its own if the template asks for one piece of footage. Returns how many had no
    /// place.
    pub fn drop_files(&mut self, files: Vec<PathBuf>) -> usize {
        let footage = |s: &&Slot| s.kind == Kind::Picture;
        let single = self.template().slots.iter().filter(footage).count() == 1;
        let main = self.main().filter(|s| footage(s)).map(|s| s.id.clone());
        let mut lost = 0;
        for file in files {
            let kind = match is_sound(&file) {
                true => Kind::Sound,
                false => Kind::Picture,
            };
            let free = self.rows.get(self.open).and_then(|row| {
                let mut slots = self.template().slots.iter().filter(|s| s.kind == kind);
                let empty = |s: &&Slot| row.fields.get(&s.id).is_some_and(|f| f.file.is_none());
                slots.find(empty).map(|s| s.id.clone())
            });
            let place = match (free, &main) {
                (Some(slot), _) => Some((self.open, slot)),
                (None, Some(main)) if single && kind == Kind::Picture => {
                    self.add().map(|row| (row, main.clone()))
                }
                _ => None,
            };
            match place {
                Some((row, slot)) => self.put(row, &slot, file),
                None => lost += 1,
            }
        }
        lost
    }

    /// How long a file is, in seconds. `None` for pictures and what cannot be read.
    pub fn length(&self, file: &Path) -> Option<f64> {
        let asset = self.known.get(file)?.as_ref().ok()?;
        Some(f64::from(asset.media.frames()?) / f64::from(self.template().fps))
    }
}

fn is_sound(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    SOUNDS.iter().any(|e| extension.eq_ignore_ascii_case(e))
}

/// The values for a fill. `asset` tells what a file became.
fn values<'a>(
    asks: &Asks,
    template: &Template,
    asset: impl Fn(&Path) -> Option<&'a Asset>,
) -> Values {
    let value = |id: &String, ask: &Ask| {
        if template.slot(id).is_some_and(|s| s.kind == Kind::Words) {
            let text = Some(ask.words.clone()).filter(|t| !t.is_empty());
            return Value {
                text,
                ..Value::default()
            };
        }
        let asset = ask.file.as_deref().and_then(&asset);
        let mut parts = Vec::new();
        if ask.from > 0.0
            && let Some(frames) = asset.and_then(|a| a.media.frames())
        {
            parts.push([ask.from, f64::from(frames) / f64::from(template.fps)]);
        }
        Value {
            asset: asset.map(|a| a.id.clone()),
            parts,
            ..Value::default()
        }
    };
    asks.iter()
        .map(|(id, ask)| (id.clone(), value(id, ask)))
        .collect()
}

/// An empty project as the template wants it.
fn blank(template: &Template, title: &str) -> Project {
    let mut project = Project::new(title);
    project.fps = template.fps;
    project.size = template.size;
    project
}

/// Tries `asks` on files that were only looked at.
fn try_out(
    library: &Library,
    id: &str,
    template: &Template,
    asks: &Asks,
    known: &HashMap<PathBuf, Result<Asset, String>>,
) -> Report {
    let mut base = blank(template, "x");
    let files = asks.values().filter_map(|a| a.file.as_ref());
    let mut assets: Vec<Asset> = files
        .filter_map(|f| known.get(f)?.as_ref().ok())
        .cloned()
        .collect();
    assets.sort_by(|a, b| a.id.cmp(&b.id));
    assets.dedup_by(|a, b| a.id == b.id);
    base.assets = assets;
    let values = values(asks, template, |f| known.get(f)?.as_ref().ok());
    let mut report = match make(&library.templates(), id, &base, None, &values) {
        Ok(made) => made.report,
        Err(error) => {
            let mut report = Report::default();
            report.add(Code::Invalid, "", error);
            report
        }
    };
    for (slot, ask) in asks {
        if let Some(Err(why)) = ask.file.as_ref().and_then(|f| known.get(f)) {
            // Not empty, as the fill sees it, but of no use.
            report
                .problems
                .retain(|p| !(p.code == Code::SlotEmpty && &p.at == slot));
            report.add(
                Code::FileMissing,
                slot,
                format!("this file cannot be used: {why}"),
            );
        }
    }
    report
}

/// Makes a project, with the template on its timeline or, for an agent, only its files in Media.
/// What goes wrong leaves no project behind.
pub(super) fn create(
    library: &Library,
    id: &str,
    title: &str,
    asks: &Asks,
    fill: bool,
) -> Answer<(String, HashMap<PathBuf, Asset>)> {
    let store = library.templates();
    let version = store.load(id)?;
    let template = &version.template;
    let mut project = blank(template, title);
    let new = library.create(&project).map_err(|e| e.to_string())?;
    let mut run = || -> Answer<HashMap<PathBuf, Asset>> {
        let mut there = HashMap::new();
        for file in asks.values().filter_map(|a| a.file.as_ref()) {
            if there.contains_key(file) {
                continue;
            }
            let asset = import(library, &new, project.fps, file, None)
                .map_err(|why| format!("{}: {why}", name(file)))?;
            if project.asset(&asset.id).is_none() {
                project.assets.push(asset.clone());
            }
            there.insert(file.clone(), asset);
        }
        if fill {
            let values = values(asks, template, |f| there.get(f));
            let files = library.files(&new);
            let made = make(&store, id, &project, Some(&files), &values)?;
            let words = made.report.text("The template does not fit any more.");
            project = made.project.ok_or(words)?;
            store.bring(library, id, template, &new)?;
        }
        library.save(&new, &project).map_err(|e| e.to_string())?;
        Ok(there)
    };
    match run() {
        Ok(there) => Ok((new, there)),
        Err(error) => {
            // It is only copies, made a moment ago.
            let _ = std::fs::remove_dir_all(library.folder(&new));
            Err(error)
        }
    }
}

pub(super) fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// What a check of the form hands back.
pub struct Looked {
    pub(super) files: Vec<(PathBuf, Result<Asset, String>)>,
    pub(super) reports: Vec<(u64, Asks, Report)>,
}

impl Studio {
    /// Opens the form of a template.
    pub fn use_template(&mut self, id: &str) {
        let version = self.projects.library().templates().load(id);
        self.go(Page::Templates);
        match version {
            Ok(version) => {
                let round = self.templates.next();
                self.templates.form = Some(Form::new(round, id, version));
                self.templates.view = View::Form;
                self.templates.error = None;
                self.templates.notice = None;
                self.load_template_pictures();
            }
            Err(error) => self.templates.error = Some(error),
        }
    }

    pub fn choose_template_files(&mut self, slot: Option<String>, tx: &mut Tx) {
        let Some(form) = &self.templates.form else {
            return;
        };
        let (round, row) = (form.round, form.rows[form.open].key);
        let kind = |id: &String| form.template().slot(id).map(|s| s.kind);
        let sound = slot.as_ref().and_then(kind) == Some(Kind::Sound);
        let options = FileDialogOptions {
            title: match slot {
                Some(_) => "Choose a file".into(),
                None => "Choose one file for each new video".into(),
            },
            confirm_label: Some("Choose".into()),
            ..FileDialogOptions::default()
        };
        let options = match sound {
            true => options.filter("Audio", &SOUNDS),
            false => options.filter("Video and images", &[&VIDEOS[..], &IMAGES[..]].concat()),
        };
        tx.open_files(options, move |s: &mut Studio, answer, _| {
            let files = match answer {
                Ok(files) => files.unwrap_or_default(),
                Err(error) => {
                    s.templates.error = Some(format!("Couldn't open the file dialog: {error}."));
                    return;
                }
            };
            let Some(form) = s.templates.form.as_mut().filter(|f| f.round == round) else {
                return;
            };
            match &slot {
                Some(slot) => {
                    let at = form.rows.iter().position(|r| r.key == row);
                    if let (Some(at), Some(file)) = (at, files.into_iter().next()) {
                        form.put(at, slot, file);
                    }
                }
                None => s.drop_on_template(files),
            }
        });
    }

    pub fn drop_on_template(&mut self, files: Vec<PathBuf>) {
        self.templates.dropping = false;
        let Some(form) = self.templates.form.as_mut().filter(|f| !f.making) else {
            return;
        };
        let (files, others): (Vec<_>, Vec<_>) = files
            .into_iter()
            .partition(|f| f.is_file() && crate::importer::can_import(f));
        let lost = form.drop_files(files) + others.len();
        self.templates.error = (lost > 0).then(|| match lost {
            1 => "One file has no slot in this template.".into(),
            n => format!("{n} files have no slot in this template."),
        });
    }

    /// Tries what was typed and chosen since the last time.
    pub(super) fn check_form(&mut self) {
        let Some(form) = &mut self.templates.form else {
            return;
        };
        if form.checking || form.making {
            return;
        }
        let stale = |row: &&Row| {
            matches!(row.stage, Stage::Open | Stage::Failed(_)) && row.report().is_none()
        };
        let asks: Vec<(u64, Asks)> = form
            .rows
            .iter()
            .filter(stale)
            .map(|r| (r.key, r.asks()))
            .collect();
        if asks.is_empty() {
            return;
        }
        form.checking = true;
        let (round, id) = (form.round, form.id.clone());
        let (template, mut known) = (form.template().clone(), form.known.clone());
        let library = self.projects.library().clone();
        self.aside(move |tell| {
            let mut files = Vec::new();
            for file in asks.iter().flat_map(|(_, a)| a.values()) {
                if let Some(file) = &file.file
                    && !known.contains_key(file)
                {
                    let asset = inspect(file, template.fps);
                    known.insert(file.clone(), asset.clone());
                    files.push((file.clone(), asset));
                }
            }
            let reports = asks.into_iter().map(|(key, asks)| {
                let report = try_out(&library, &id, &template, &asks, &known);
                (key, asks, report)
            });
            let reports = reports.collect();
            tell(News::Looked(round, Looked { files, reports }));
        });
    }

    pub(super) fn form_checked(&mut self, round: u64, looked: Looked) {
        let Some(form) = self.templates.form.as_mut().filter(|f| f.round == round) else {
            return;
        };
        form.checking = false;
        form.known.extend(looked.files);
        for (key, asks, report) in looked.reports {
            if let Some(row) = form.rows.iter_mut().find(|r| r.key == key) {
                row.checked = Some((asks, report));
            }
        }
    }

    /// Makes a project of each row that fits.
    pub fn make_from_template(&mut self) {
        let Some(form) = &mut self.templates.form else {
            return;
        };
        if form.is_busy() || !form.rows.iter().any(Row::can_make) {
            return;
        }
        let titles = self.projects.entries.iter().filter_map(|e| e.title.clone());
        let mut titles: Vec<String> = titles.collect();
        let mut todo = Vec::new();
        for row in form.rows.iter_mut().filter(|r| r.can_make()) {
            let title = match row.title.text.trim() {
                "" => form.version.template.name.as_str(),
                title => title,
            };
            let title = crate::projects::free_title(title, titles.iter().map(String::as_str));
            titles.push(title.clone());
            row.stage = Stage::Making;
            todo.push((row.key, title, row.asks()));
        }
        form.making = true;
        self.templates.error = None;
        let (round, id) = (form.round, form.id.clone());
        let library = self.projects.library().clone();
        self.aside(move |tell| {
            for (key, title, asks) in todo {
                let made = create(&library, &id, &title, &asks, true).map(|(id, _)| id);
                tell(News::Made(round, key, made));
            }
            tell(News::AllMade(round));
        });
    }

    pub(super) fn video_made(&mut self, round: u64, key: u64, made: Answer<String>) {
        if let Ok(id) = &made {
            self.projects.take_in(std::slice::from_ref(id));
        }
        let Some(form) = self.templates.form.as_mut().filter(|f| f.round == round) else {
            return;
        };
        if let Some(row) = form.rows.iter_mut().find(|r| r.key == key) {
            row.stage = match made {
                Ok(id) => Stage::Made(id),
                Err(error) => Stage::Failed(error),
            };
        }
    }

    /// One video is opened. Of many the page says how each went.
    pub(super) fn all_videos_made(&mut self, round: u64) {
        let Some(form) = self.templates.form.as_mut().filter(|f| f.round == round) else {
            return;
        };
        form.making = false;
        if let [row] = form.rows.as_slice()
            && let Stage::Made(id) = &row.stage
        {
            let id = id.clone();
            if self.pages.now == Page::Templates && self.templates.view == View::Form {
                self.visit(&id);
                if self.projects.open == id {
                    self.templates.form = None;
                    self.templates.view = View::List;
                }
            }
        }
    }

    /// Makes a project with the open row's files and leaves the rest to an agent. The person
    /// sends the message.
    pub fn ask_agent_with_template(&mut self) {
        if self.locked() {
            return;
        }
        let Some(form) = &mut self.templates.form else {
            return;
        };
        let Some(row) = form.rows.get_mut(form.open).filter(|_| !form.making) else {
            return;
        };
        let asks = row.asks();
        let (round, key, id) = (form.round, row.key, form.id.clone());
        row.stage = Stage::Making;
        form.making = true;
        let titles = self
            .projects
            .entries
            .iter()
            .filter_map(|e| e.title.as_deref());
        let title = crate::projects::free_title(row.title.text.trim(), titles);
        let template = form.version.template.clone();
        let library = self.projects.library().clone();
        self.aside(move |tell| {
            let made = create(&library, &id, &title, &asks, false);
            let made = made.map(|(project, files)| {
                let words = message(&id, &template, &asks, &files);
                (project, words)
            });
            tell(News::Ready(round, key, made));
        });
    }

    pub(super) fn ready_for_agent(&mut self, round: u64, key: u64, made: Answer<(String, String)>) {
        let ours = self.templates.form.as_mut().filter(|f| f.round == round);
        if let Some(form) = ours {
            form.making = false;
            if let Some(row) = form.rows.iter_mut().find(|r| r.key == key) {
                row.stage = match &made {
                    Ok((id, _)) => Stage::Made(id.clone()),
                    Err(error) => Stage::Failed(error.clone()),
                };
            }
        }
        let Ok((project, words)) = made else {
            return;
        };
        self.projects.take_in(std::slice::from_ref(&project));
        self.visit(&project);
        if self.projects.open == project {
            self.start_with_template(words);
        }
    }
}

/// What the person would tell an agent, from what is in the form.
fn message(id: &str, template: &Template, asks: &Asks, files: &HashMap<PathBuf, Asset>) -> String {
    let mut lines = vec![format!(
        "Make this video from the video template “{}” ({id}).",
        template.name
    )];
    for slot in &template.slots {
        let Some(ask) = asks.get(&slot.id) else {
            continue;
        };
        let given = match (&ask.file, ask.words.as_str()) {
            (Some(file), _) => match files.get(file) {
                Some(Asset {
                    id,
                    name,
                    media: Media::Video { .. },
                    ..
                }) if ask.from > 0.0 => format!("{name} ({id}), from {} s", ask.from),
                Some(asset) => format!("{} ({})", asset.name, asset.id),
                None => continue,
            },
            (None, "") => continue,
            (None, words) => words.into(),
        };
        lines.push(format!("- {}: {given}", slot.name));
    }
    lines.join("\n")
}
