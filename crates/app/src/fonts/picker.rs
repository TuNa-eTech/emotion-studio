//! The list a person picks a font from: those of the project, of Google and of this computer.
//! Picking one brings it in and writes in it, as one step.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant};

use emotion_project::{Asset, Content, Edit, Prop};
use emotion_render::{InstalledFont, ProjectFont};
use rune::{TextEdit, Tx, Waker};

use super::{
    Added, Family, Order, PATIENCE, Source, Style, Styles, Wanted, catalog, google, standard,
    style, usual,
};
use crate::studio::Studio;

/// The largest font the window loads only to show its name.
const SHOWN: usize = 3 * 1024 * 1024;
/// How many samples are fetched at once, and how many wait at most.
const WORKERS: usize = 4;
const WAITING: usize = 40;
/// Two presses of one row are a double click.
const DOUBLE: Duration = Duration::from_millis(450);

/// What a font is picked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// To have it in the project.
    Media,
    /// The selected text.
    Words,
    /// A setting of a scene.
    Scene { clip: String, prop: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Project,
    Google,
    Mac,
}

impl Place {
    pub const ALL: [Self; 3] = [Self::Project, Self::Google, Self::Mac];

    pub fn name(self) -> &'static str {
        match self {
            Self::Project => "In project",
            Self::Google => "Google Fonts",
            Self::Mac => "This computer",
        }
    }
}

/// Languages to look for, as the list of Google calls them.
pub const LANGUAGES: [(&str, &str); 13] = [
    ("vietnamese", "Vietnamese"),
    ("latin-ext", "European"),
    ("cyrillic", "Cyrillic"),
    ("greek", "Greek"),
    ("arabic", "Arabic"),
    ("hebrew", "Hebrew"),
    ("devanagari", "Hindi"),
    ("thai", "Thai"),
    ("japanese", "Japanese"),
    ("korean", "Korean"),
    ("chinese-simplified", "Chinese (simplified)"),
    ("chinese-traditional", "Chinese (traditional)"),
    ("emoji", "Emoji"),
];
pub const KINDS: [&str; 5] = ["Sans Serif", "Serif", "Display", "Handwriting", "Monospace"];

/// The language that words need a font for. `None` where nearly every font will do.
fn language(words: &str) -> Option<&'static str> {
    words.chars().find_map(|letter| {
        Some(match letter as u32 {
            0x01a0..=0x01b0 | 0x0110..=0x0111 | 0x1ea0..=0x1eff => "vietnamese",
            0x0370..=0x03ff => "greek",
            0x0400..=0x052f => "cyrillic",
            0x0590..=0x05ff => "hebrew",
            0x0600..=0x06ff => "arabic",
            0x0900..=0x097f => "devanagari",
            0x0e00..=0x0e7f => "thai",
            0x3040..=0x30ff => "japanese",
            0xac00..=0xd7af => "korean",
            0x4e00..=0x9fff => "chinese-simplified",
            _ => return None,
        })
    })
}

/// Which styles of a family are taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Regular for words, and bold beside it for the project.
    Usual,
    All,
    One(Style),
}

/// A font of the project.
#[derive(Clone)]
struct Own {
    asset: String,
    family: String,
    style: Style,
    /// What the window calls it.
    shown: Option<String>,
}

#[derive(Clone)]
pub enum From {
    /// The app's own.
    Inter,
    Project(Vec<(Style, String)>),
    Google(&'static Family),
    Mac,
}

#[derive(Clone)]
pub struct Row {
    pub name: String,
    pub about: &'static str,
    pub styles: Vec<Style>,
    pub from: From,
    /// The family that the window knows it by.
    pub shown: Option<String>,
}

#[derive(Clone, PartialEq)]
struct Asked {
    place: Place,
    words: String,
    kind: Option<&'static str>,
    language: Option<&'static str>,
    /// The fonts of this computer take a moment.
    installed: bool,
}

pub struct Picker {
    pub target: Target,
    pub place: Place,
    pub query: TextEdit,
    pub kind: Option<&'static str>,
    pub language: Option<&'static str>,
    pub choice: Choice,
    pub problem: Option<String>,
    project: String,
    own: Vec<Own>,
    installed: Result<Vec<InstalledFont>, mpsc::Receiver<Vec<InstalledFont>>>,
    /// The mark, and the list it was set in.
    marked: (Option<Asked>, usize),
    rows: RefCell<Option<(Asked, Rc<Vec<Row>>)>>,
    pressed: Option<(usize, Instant)>,
    adding: Option<Adding>,
}

struct Adding {
    done: mpsc::Receiver<Result<Vec<Added>, String>>,
    /// Closing the list ends the download.
    _alive: Arc<()>,
}

impl Picker {
    fn asked(&self) -> Asked {
        Asked {
            place: self.place,
            words: self.query.text.trim().to_owned(),
            kind: self.kind,
            language: self.language,
            installed: self.installed.is_ok(),
        }
    }

    pub fn is_adding(&self) -> bool {
        self.adding.is_some()
    }

    pub fn is_loading(&self) -> bool {
        self.place == Place::Mac && self.installed.is_err()
    }

    pub fn marked(&self) -> usize {
        match self.marked.0.as_ref() == Some(&self.asked()) {
            true => self.marked.1,
            false => 0,
        }
    }

    pub fn mark(&mut self, index: usize) {
        self.marked = (Some(self.asked()), index);
        self.problem = None;
    }

    /// Marks a font. Returns whether it was pressed twice, which takes it.
    pub fn press(&mut self, index: usize) -> bool {
        self.mark(index);
        let last = self.pressed.replace((index, Instant::now()));
        let twice = |(before, at): (usize, Instant)| before == index && at.elapsed() < DOUBLE;
        last.is_some_and(twice)
    }

    pub fn rows(&self) -> Rc<Vec<Row>> {
        let asked = self.asked();
        let mut rows = self.rows.borrow_mut();
        match &*rows {
            Some((before, rows)) if *before == asked => rows.clone(),
            _ => {
                let found = Rc::new(self.find(&asked));
                *rows = Some((asked, found.clone()));
                found
            }
        }
    }

    fn find(&self, asked: &Asked) -> Vec<Row> {
        let typed = catalog::plain(&asked.words);
        let fits = |name: &str| catalog::plain(name).contains(&typed);
        match asked.place {
            Place::Google => {
                let (found, unknown) = catalog::search(&asked.words);
                let fits = |family: &&&Family| {
                    unknown.is_empty()
                        && asked.kind.is_none_or(|kind| family.kind == kind)
                        && asked.language.is_none_or(|script| family.has(script))
                };
                let row = |family: &&'static Family| Row {
                    name: family.name.into(),
                    about: family.kind,
                    styles: family.styles.clone(),
                    from: From::Google(family),
                    shown: None,
                };
                found.iter().filter(fits).map(row).collect()
            }
            Place::Project => {
                let mut families: BTreeMap<&str, Vec<&Own>> = BTreeMap::new();
                for own in self.own.iter().filter(|own| fits(&own.family)) {
                    families.entry(&own.family).or_default().push(own);
                }
                let inter = (self.target != Target::Media && fits("Inter")).then(|| Row {
                    name: "Inter".into(),
                    about: "Comes with the app",
                    styles: Vec::new(),
                    from: From::Inter,
                    shown: None,
                });
                let rows = families.into_iter().map(|(family, mut fonts)| {
                    fonts.sort_by_key(|own| own.style);
                    let styles: Vec<_> = fonts.iter().map(|own| own.style).collect();
                    let usual = usual(&styles);
                    let shown = fonts.iter().find(|own| own.style == usual);
                    let fonts = fonts.iter().map(|own| (own.style, own.asset.clone()));
                    Row {
                        name: family.into(),
                        about: "",
                        from: From::Project(fonts.collect()),
                        shown: shown.and_then(|own| own.shown.clone()),
                        styles,
                    }
                });
                inter.into_iter().chain(rows).collect()
            }
            Place::Mac => {
                let mut rows: Vec<Row> = Vec::new();
                let installed = self.installed.as_deref().unwrap_or_default();
                // They are sorted by family.
                for font in installed.iter().filter(|font| fits(&font.family)) {
                    let style = super::installed_style(font);
                    match rows.last_mut() {
                        Some(row) if row.name == font.family => row.styles.push(style),
                        _ => rows.push(Row {
                            name: font.family.clone(),
                            about: "",
                            styles: vec![style],
                            from: From::Mac,
                            shown: Some(font.family.clone()),
                        }),
                    }
                }
                rows
            }
        }
    }

    pub fn picked(&self) -> Option<Row> {
        self.rows().get(self.marked()).cloned()
    }

    /// The styles of a family that would be taken now.
    pub fn styles(&self, row: &Row) -> Vec<Style> {
        match self.choice {
            _ if row.styles.is_empty() => Vec::new(),
            Choice::One(style) if row.styles.contains(&style) => vec![style],
            Choice::All if self.target == Target::Media => row.styles.clone(),
            _ if self.target == Target::Media => standard(&row.styles),
            _ => vec![usual(&row.styles)],
        }
    }
}

/// Names of families in their own letters, for the list.
pub struct Samples {
    known: RefCell<HashMap<&'static str, Option<String>>>,
    shared: Arc<Shared>,
    done: mpsc::Receiver<Sample>,
    sender: mpsc::Sender<Sample>,
}

type Sample = (&'static str, Option<(String, Vec<u8>)>);

#[derive(Default)]
struct Shared {
    /// What to get, the newest last, and how many work on it.
    queue: Mutex<(Vec<&'static Family>, usize)>,
}

impl Default for Samples {
    fn default() -> Self {
        let (sender, done) = mpsc::channel();
        Self {
            known: RefCell::default(),
            shared: Arc::default(),
            done,
            sender,
        }
    }
}

impl Samples {
    /// The family that the window knows a sample by. If there is none yet, it is fetched.
    pub fn get(
        &self,
        family: &'static Family,
        kept: impl Fn() -> PathBuf,
        waker: &Arc<OnceLock<Waker>>,
    ) -> Option<String> {
        if let Some(known) = self.known.borrow().get(family.name) {
            return known.clone();
        }
        self.known.borrow_mut().insert(family.name, None);
        let mut queue = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        queue.0.push(family);
        if queue.0.len() > WAITING {
            // Somebody scrolled past it. It is asked for again when it is back.
            let passed = queue.0.remove(0);
            self.known.borrow_mut().remove(passed.name);
        }
        if queue.1 < WORKERS {
            queue.1 += 1;
            let (shared, sender) = (self.shared.clone(), self.sender.clone());
            let (kept, waker) = (kept(), waker.clone());
            std::thread::spawn(move || {
                let next = || {
                    let mut queue = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
                    let next = queue.0.pop();
                    queue.1 -= usize::from(next.is_none());
                    next
                };
                while let Some(family) = next() {
                    let font = sample(family, &kept).ok();
                    if sender.send((family.name, font)).is_err() {
                        break;
                    }
                    if let Some(waker) = waker.get() {
                        waker();
                    }
                }
            });
        }
        None
    }

    /// Without a network there are none. Another time there may be.
    fn forget_missing(&self) {
        self.known.borrow_mut().retain(|_, known| known.is_some());
    }

    fn poll(&self, tx: &mut Tx) -> bool {
        let mut news = false;
        while let Ok((family, font)) = self.done.try_recv() {
            if let Some((name, data)) = font
                && !tx.add_font(data).is_empty()
            {
                self.known.borrow_mut().insert(family, Some(name));
                news = true;
            }
        }
        news
    }
}

fn sample(family: &Family, kept: &std::path::Path) -> Result<(String, Vec<u8>), String> {
    let path = kept.join(format!("sample-{}.font", catalog::plain(family.name)));
    let font = ProjectFont::open(&path).or_else(|_| {
        let until = Instant::now() + Duration::from_secs(20);
        let get = |url: &str, max: u64| google::get(url, max, until);
        super::keep(&path, &google::sample(&get, family)?)
    })?;
    font.for_window().ok_or_else(|| "no names".into())
}

impl Studio {
    /// Opens the list of fonts.
    pub fn pick_font(&mut self, target: Target, tx: &mut Tx) {
        if self.locked() {
            return;
        }
        let files = self.projects.files();
        let own = self.history.project().assets.iter().filter_map(|asset| {
            let hash = asset.font()?;
            let font = ProjectFont::read(&files.font(hash).ok()?, hash).ok()?;
            let small = font.bytes().len() <= SHOWN;
            let shown = small.then(|| font.for_window()).flatten();
            let shown = shown.and_then(|(name, data)| {
                let known = tx.add_font(data);
                (!known.is_empty()).then_some(name)
            });
            Some(Own {
                asset: asset.id.clone(),
                family: font.family().into(),
                style: style(&font),
                shown,
            })
        });
        let own: Vec<_> = own.collect();
        let (sender, installed) = mpsc::channel();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let _ = sender.send(emotion_render::installed_fonts());
            if let Some(waker) = waker.get() {
                waker();
            }
        });
        let mut query = TextEdit::default();
        query.focused = true;
        self.fonts.samples.forget_missing();
        self.canvas.palette = false;
        self.canvas.typography = None;
        self.media.mixing = false;
        let words = match target {
            Target::Words => self.words_to_write(),
            _ => String::new(),
        };
        self.fonts.picker = Some(Picker {
            place: match own.is_empty() || target == Target::Media {
                true => Place::Google,
                false => Place::Project,
            },
            language: language(&words),
            target,
            query,
            kind: None,
            choice: Choice::Usual,
            problem: None,
            project: self.projects.open.clone(),
            own,
            installed: Err(installed),
            marked: (None, 0),
            rows: RefCell::default(),
            pressed: None,
            adding: None,
        });
    }

    /// Takes the marked font, or another one of the list.
    pub fn choose_font(&mut self, index: Option<usize>) {
        let Some(picker) = self.fonts.picker.as_mut().filter(|p| !p.is_adding()) else {
            return;
        };
        if let Some(index) = index {
            picker.mark(index);
        }
        let Some(row) = picker.picked() else {
            return;
        };
        let styles = picker.styles(&row);
        let source = match &row.from {
            From::Inter => return self.write_in(Vec::new(), None),
            // It is there already.
            From::Project(_) if picker.target == Target::Media => return,
            From::Project(fonts) => {
                let font = fonts.iter().find(|(style, _)| styles.contains(style));
                let font = font.map(|(_, asset)| asset.clone());
                return self.write_in(Vec::new(), font);
            }
            From::Google(_) => Source::Google,
            From::Mac => Source::Mac,
        };
        let order = Order {
            wanted: vec![Wanted {
                source: Some(source),
                family: row.name,
                styles: Styles::These(styles),
            }],
            library: self.projects.library().clone(),
            project: self.projects.open.clone(),
            assets: self.history.project().assets.clone(),
            branded: BTreeSet::new(),
        };
        let (sender, done) = mpsc::channel();
        let (alive, waker) = (Arc::new(()), self.waker.clone());
        let open = Arc::downgrade(&alive);
        std::thread::spawn(move || {
            let until = Instant::now() + PATIENCE;
            let get = |url: &str, max: u64| google::get(url, max, until);
            let _ = sender.send(order.fill(&get, &|| open.strong_count() == 0));
            if let Some(waker) = waker.get() {
                waker();
            }
        });
        picker.problem = None;
        picker.adding = Some(Adding {
            done,
            _alive: alive,
        });
    }

    /// Brings new fonts into the project and writes in one of them, as one step.
    fn write_in(&mut self, new: Vec<Asset>, font: Option<String>) {
        let Some(picker) = self.fonts.picker.take() else {
            return;
        };
        match &picker.target {
            Target::Media => {
                let edits = new.into_iter().map(|asset| Edit::AddAsset { asset });
                self.edit("Add fonts", edits);
            }
            Target::Words => self.write_words_in(new, font.as_deref()),
            Target::Scene { clip, prop } => {
                let project = self.history.project();
                let Some(found) = project.clip(clip) else {
                    return;
                };
                let mut content = found.content.clone();
                content.set_prop(prop, Prop::Text(font.unwrap_or_default()));
                let add = new.into_iter().map(|asset| Edit::AddAsset { asset });
                let clip = clip.clone();
                let edits = add.chain([Edit::SetContent { clip, content }]);
                let edits: Vec<_> = edits.collect();
                self.edit("Change font", edits);
            }
        }
    }

    /// What the selected text says.
    fn words_to_write(&self) -> String {
        let words = self.selected_words().into_iter();
        words.filter_map(|clip| clip.content.text()).collect()
    }

    pub(crate) fn poll_picker(&mut self, tx: &mut Tx) -> bool {
        let mut news = self.fonts.samples.poll(tx);
        let open = self.projects.open.clone();
        // An agent that starts to work has the document for itself.
        let gone = |picker: &mut Picker| picker.project != open || self.chat.is_working();
        if self.fonts.picker.as_mut().is_some_and(gone) {
            self.fonts.picker = None;
            return true;
        }
        let Some(picker) = &mut self.fonts.picker else {
            return news;
        };
        if let Err(waiting) = &picker.installed
            && let Ok(fonts) = waiting.try_recv()
        {
            picker.installed = Ok(fonts);
            news = true;
        }
        let Some(result) = picker.adding.as_ref().and_then(|a| a.done.try_recv().ok()) else {
            return news;
        };
        picker.adding = None;
        match result {
            Ok(added) => {
                let font = added.first().map(|added| added.asset.id.clone());
                let project = self.history.project();
                let new = added.into_iter().map(|added| added.asset);
                let new = new.filter(|asset| project.asset(&asset.id).is_none());
                let new = new.collect();
                self.write_in(new, font);
            }
            Err(why) => picker.problem = Some(why),
        }
        true
    }

    /// The name of the font that the selected text is written in.
    pub fn font_of(&self, content: &Content) -> String {
        let hash = content.font();
        let asset = hash.and_then(|hash| self.history.project().font_asset(hash));
        match (hash, asset) {
            (None, _) => "Inter".into(),
            (_, Some(asset)) => {
                let name = asset.name.rsplit_once('.');
                name.map_or(&*asset.name, |(name, _)| name).to_owned()
            }
            _ => "Brand font".into(),
        }
    }
}
