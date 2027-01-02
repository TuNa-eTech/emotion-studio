//! Fonts that a project does not have yet: those of Google, of this computer and of its brand kit.
//! Each becomes a file of the project, so that a video looks the same on any other computer.

mod agent;
mod catalog;
mod google;
pub mod picker;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use emotion_library::{Library, brand};
use emotion_project::{Asset, Media, Project};
use emotion_render::{InstalledFont, ProjectFont};

use crate::chat::Note;

pub use agent::{PATIENCE, answer, command, notes};
pub use catalog::{Family, Style};

/// What the app knows about fonts that are not in the project.
pub(crate) use agent::State as AgentState;

#[derive(Default)]
pub struct State {
    pub(crate) agent: agent::State,
    pub picker: Option<picker::Picker>,
    pub samples: picker::Samples,
}

impl State {
    /// Ends the turn of an agent and says what it did to the fonts.
    pub fn end_turn(&mut self, before: &Project, after: &Project) -> Vec<Note> {
        self.agent.end_turn(before, after)
    }

    /// What the agent's document is reviewed against, with the texts that may leave their font.
    pub fn released(&self, known: Arc<Project>) -> Arc<Project> {
        self.agent.released(known)
    }
}

/// Where the fonts of a library are kept.
pub fn kept(library: &Library) -> PathBuf {
    library.root().join(KEPT)
}

/// Downloaded fonts, for the other projects of a library. It is no project, as it has no document.
const KEPT: &str = ".fonts";
/// The most families in one go: a mistake must not fill a project.
const FAMILIES: usize = 12;

/// The style that stands for a family: regular, or what comes closest.
fn usual(styles: &[Style]) -> Style {
    let far = |style: &&Style| (style.italic, style.weight.abs_diff(Style::REGULAR.weight));
    styles
        .iter()
        .min_by_key(far)
        .copied()
        .unwrap_or(Style::REGULAR)
}

/// What somebody gets who names no styles: one for words and one to stand out.
fn standard(styles: &[Style]) -> Vec<Style> {
    let bold = Style {
        italic: false,
        weight: 700,
    };
    let mut wanted = vec![usual(styles)];
    wanted.extend(styles.contains(&bold).then_some(bold));
    wanted.dedup();
    wanted
}

/// "Regular, Bold", for people.
fn names(styles: impl IntoIterator<Item = Style>) -> String {
    let names: Vec<_> = styles.into_iter().map(Style::name).collect();
    names.join(", ")
}

/// "400 700i", for agents.
fn numbers(styles: &[Style]) -> String {
    let numbers: Vec<_> = styles.iter().map(Style::to_string).collect();
    numbers.join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Google,
    /// A font of this computer.
    Mac,
    /// A font of the brand kit that the project is made with.
    Brand,
}

impl Source {
    /// The place in words such as `mac:Futura`, and the words after it.
    fn split(words: &str) -> (Option<Self>, &str) {
        let places = [
            ("google", Self::Google),
            ("mac", Self::Mac),
            ("brand", Self::Brand),
        ];
        let found = words.split_once(':').and_then(|(place, rest)| {
            let is = |(name, _): &&(&str, Self)| place.trim().eq_ignore_ascii_case(name);
            Some((places.iter().find(is)?.1, rest))
        });
        found.map_or((None, words), |(place, rest)| (Some(place), rest))
    }
}

/// The fonts of the brand kit that a project is made with.
fn of_brand(library: &Library, project: &str) -> Vec<ProjectFont> {
    let kits = brand::Store::new(library.root());
    let pin = kits.pin(project).ok().flatten();
    let Some(kit) = pin.and_then(|pin| kits.version(&pin).ok()) else {
        return Vec::new();
    };
    let hashes: BTreeSet<_> = kit.items.iter().map(|item| item.font.as_str()).collect();
    let fonts = hashes.into_iter().filter(|hash| !hash.is_empty());
    let read = |hash: &str| ProjectFont::read(&kits.font(&kit.id, hash).ok()?, hash).ok();
    fonts.filter_map(read).collect()
}

#[derive(Clone, Debug, PartialEq)]
enum Styles {
    Standard,
    All,
    These(Vec<Style>),
}

/// A family to add: `Playfair Display`, `Playfair Display:400,700i` or `mac:Futura:all`.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    /// Anywhere if `None`.
    source: Option<Source>,
    family: String,
    styles: Styles,
}

impl Wanted {
    pub fn read(words: &str) -> Result<Self, String> {
        let (source, rest) = Source::split(words);
        let (family, styles) = match rest.split_once(':') {
            None => (rest, Styles::Standard),
            Some((family, all)) if all.trim().eq_ignore_ascii_case("all") => (family, Styles::All),
            Some((family, styles)) => {
                let wrong =
                    |s: &str| format!("“{}” is no weight. Write 700, 700i or all.", s.trim());
                let read = |s: &str| Style::say(s).ok_or_else(|| wrong(s));
                let styles: Result<Vec<_>, _> = styles.split(',').map(read).collect();
                (family, Styles::These(styles?))
            }
        };
        let family = family.trim().to_owned();
        match family.is_empty() || family.len() > 100 {
            true => Err("Name a font family, such as “Playfair Display:400,700”.".into()),
            false => Ok(Self {
                source,
                family,
                styles,
            }),
        }
    }

    fn is(&self, family: &str) -> bool {
        catalog::plain(family) == catalog::plain(&self.family)
    }
}

/// Where a family comes from.
enum Found {
    Google(&'static Family),
    Mac(Vec<InstalledFont>),
    Brand(Vec<ProjectFont>),
    /// Somebody brought it in, and it is nowhere else.
    Project,
}

/// What to add to a project, and where.
pub struct Order {
    pub wanted: Vec<Wanted>,
    pub library: Library,
    pub project: String,
    /// Its assets.
    pub assets: Vec<Asset>,
    /// The fonts that its texts have from a brand kit. They are in the project already, and stay
    /// what they are: as a file of the project, they would be any other font.
    pub branded: BTreeSet<String>,
}

/// A font that is in the folder of the project now.
pub struct Added {
    pub asset: Asset,
    pub font: ProjectFont,
}

impl Added {
    pub fn style(&self) -> Style {
        style(&self.font)
    }
}

fn style(font: &ProjectFont) -> Style {
    Style {
        italic: font.is_italic(),
        weight: font.weight(),
    }
}

/// Whether a font can be drawn in a style, as one with every weight can.
fn covers(font: &ProjectFont, wanted: Style) -> bool {
    let weights = || {
        font.weights()
            .is_some_and(|[a, b]| (a..=b).contains(&wanted.weight))
    };
    font.is_italic() == wanted.italic && (font.weight() == wanted.weight || weights())
}

impl Order {
    /// Brings the fonts together and puts them into the folder of the project, which is not
    /// touched before all of them are there. The document is for the caller to change.
    pub fn fill(
        &self,
        get: google::Get<'_>,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Vec<Added>, String> {
        if self.wanted.len() > FAMILIES {
            return Err(format!("Add up to {FAMILIES} font families at a time."));
        }
        let files = self.library.files(&self.project);
        let own = self.assets.iter().filter(|a| a.media == Media::Font);
        let own = own.filter_map(|asset| {
            let font = ProjectFont::open(&files.asset(asset)).ok()?;
            Some((asset, font))
        });
        let own: Vec<_> = own.collect();

        // What is wrong with any of them is told before something is downloaded.
        let brand = of_brand(&self.library, &self.project);
        let mut installed = None;
        let mut plans = Vec::new();
        let mut wrong = Vec::new();
        for wanted in &self.wanted {
            let here = || own.iter().any(|(_, font)| wanted.is(font.family()));
            match wanted.find(&brand, &mut installed, here) {
                Ok(found) => match wanted.pick(&found, &own, &self.branded) {
                    Ok(styles) => plans.push((wanted, found, styles)),
                    Err(why) => wrong.push(why),
                },
                Err(why) => wrong.push(why),
            }
        }
        if !wrong.is_empty() {
            return Err(wrong.join("\n"));
        }

        let mut fonts: Vec<(Option<&Asset>, ProjectFont)> = Vec::new();
        for (wanted, found, styles) in plans {
            let mut missing = Vec::new();
            for style in styles {
                let same = |(_, font): &&(&Asset, ProjectFont)| {
                    wanted.is(font.family()) && covers(font, style)
                };
                match own.iter().find(same) {
                    Some((asset, font)) => fonts.push((Some(*asset), font.clone())),
                    None => missing.push(style),
                }
            }
            let new = match &found {
                Found::Google(family) => {
                    from_google(get, &kept(&self.library), family, &missing, stopped)?
                }
                Found::Mac(fonts) => from_mac(fonts, &missing)?,
                Found::Brand(fonts) => {
                    let wanted = |f: &&ProjectFont| missing.iter().any(|style| covers(f, *style));
                    fonts.iter().filter(wanted).cloned().collect()
                }
                Found::Project => Vec::new(),
            };
            fonts.extend(new.into_iter().map(|font| (None, font)));
        }
        if stopped() {
            return Err(STOPPED.into());
        }
        let mut added: BTreeMap<String, Added> = BTreeMap::new();
        let mut order = Vec::new();
        for (asset, font) in fonts {
            let asset = match asset {
                Some(asset) => asset.clone(),
                None => {
                    let name = font.name();
                    crate::importer::keep_font(&self.library, &self.project, &font, name)?
                }
            };
            if !added.contains_key(&asset.id) {
                order.push(asset.id.clone());
                added.insert(asset.id.clone(), Added { asset, font });
            }
        }
        Ok(order.iter().filter_map(|id| added.remove(id)).collect())
    }
}

/// Tells a person which letters of their words a font does not have, and where there are some.
pub fn lacks(font: &ProjectFont, words: &str) -> Option<String> {
    let missing = font.missing(words);
    let family = missing.iter().find_map(|letter| agent::family_for(*letter));
    let hint = family.map_or(String::new(), |family| format!(" {family} has them."));
    let letters: String = missing.iter().collect();
    (!missing.is_empty()).then(|| {
        format!(
            "{} has no “{letters}”, so they look different or show as boxes.{hint}",
            font.name()
        )
    })
}

const STOPPED: &str = "Stopped. Nothing was added.";

impl Wanted {
    fn find(
        &self,
        brand: &[ProjectFont],
        installed: &mut Option<Vec<InstalledFont>>,
        here: impl Fn() -> bool,
    ) -> Result<Found, String> {
        let any = self.source.is_none();
        if any || self.source == Some(Source::Brand) {
            let fonts = brand.iter().filter(|font| self.is(font.family()));
            let fonts: Vec<_> = fonts.cloned().collect();
            // Its own file comes first, unless another place has the weight that it lacks.
            let enough = match &self.styles {
                Styles::These(styles) => styles
                    .iter()
                    .all(|style| fonts.iter().any(|font| covers(font, *style))),
                Styles::Standard => true,
                Styles::All => false,
            };
            if !fonts.is_empty() && (enough || !any) {
                return Ok(Found::Brand(fonts));
            }
        }
        if (any || self.source == Some(Source::Google))
            && let Some(family) = catalog::find(&self.family)
        {
            return Ok(Found::Google(family));
        }
        if any || self.source == Some(Source::Mac) {
            let installed = installed.get_or_insert_with(emotion_render::installed_fonts);
            let fonts = installed.iter().filter(|font| self.is(&font.family));
            let fonts: Vec<_> = fonts.cloned().collect();
            if !fonts.is_empty() {
                return Ok(Found::Mac(fonts));
            }
        }
        if any && here() {
            return Ok(Found::Project);
        }
        let place = match self.source {
            Some(Source::Google) => "in Google Fonts",
            Some(Source::Mac) => "on this computer",
            Some(Source::Brand) => "in the Brand Kit of this project",
            None => "in Google Fonts or on this computer",
        };
        let (like, unknown) = catalog::search(&self.family);
        let like: Vec<_> = like.iter().take(3).map(|family| family.name).collect();
        let like = match like.is_empty() || !unknown.is_empty() {
            true => String::new(),
            false => format!(" There is {}.", like.join(", ")),
        };
        Err(format!("There is no “{}” {place}.{like}", self.family))
    }

    /// The styles to add. One that the family does not have is an error.
    fn pick(
        &self,
        found: &Found,
        own: &[(&Asset, ProjectFont)],
        branded: &BTreeSet<String>,
    ) -> Result<Vec<Style>, String> {
        let own = || own.iter().filter(|(_, font)| self.is(font.family()));
        let there: Vec<Style> = match found {
            Found::Google(family) => family.styles.clone(),
            Found::Mac(fonts) => fonts.iter().map(installed_style).collect(),
            Found::Brand(fonts) => fonts.iter().map(style).collect(),
            Found::Project => own().map(|(_, font)| style(font)).collect(),
        };
        let picked = match &self.styles {
            Styles::Standard => standard(&there),
            Styles::All => there.clone(),
            Styles::These(styles) => styles.clone(),
        };
        let has = |style: &Style| {
            there.contains(style)
                || own().any(|(_, font)| covers(font, *style))
                || match found {
                    Found::Mac(fonts) => variable(fonts, *style).is_some(),
                    Found::Brand(fonts) => fonts.iter().any(|font| covers(font, *style)),
                    Found::Google(_) | Found::Project => false,
                }
        };
        if let Found::Brand(fonts) = found
            && let Some(font) = fonts.iter().find(|font| {
                branded.contains(font.hash()) && picked.iter().any(|style| covers(font, *style))
            })
        {
            return Err(format!(
                "{} is here already, from the Brand Kit: set Text.font {:?} to write in it. Leave \
                 it out.",
                font.name(),
                font.hash()
            ));
        }
        let missing: Vec<_> = picked.iter().filter(|s| !has(s)).copied().collect();
        match missing.is_empty() {
            true => Ok(picked),
            false => Err(format!(
                "{} has no {}, only {}.",
                self.family,
                numbers(&missing),
                numbers(&there)
            )),
        }
    }
}

fn installed_style(font: &InstalledFont) -> Style {
    Style {
        italic: font.italic,
        weight: font.weight,
    }
}

/// The font among those of a family that can be drawn in a style it is not named after.
fn variable(fonts: &[InstalledFont], style: Style) -> Option<ProjectFont> {
    let fonts = fonts.iter().filter(|font| font.italic == style.italic);
    let fonts = fonts.filter_map(|font| ProjectFont::nth(&font.path, font.index).ok());
    fonts.into_iter().find(|font| covers(font, style))
}

fn from_mac(fonts: &[InstalledFont], styles: &[Style]) -> Result<Vec<ProjectFont>, String> {
    let read = |style: &Style| {
        let font = fonts.iter().find(|font| installed_style(font) == *style);
        let font = font.map(|font| ProjectFont::nth(&font.path, font.index));
        font.unwrap_or_else(|| variable(fonts, *style).ok_or("Cannot read this font.".into()))
    };
    styles.iter().map(read).collect()
}

/// From the last time, or downloaded now.
fn from_google(
    get: google::Get<'_>,
    kept: &Path,
    family: &Family,
    styles: &[Style],
    stopped: &dyn Fn() -> bool,
) -> Result<Vec<ProjectFont>, String> {
    let place = |style: &Style| kept.join(format!("{}-{style}.font", catalog::plain(family.name)));
    let mut fonts = BTreeMap::new();
    for style in styles {
        if let Ok(font) = ProjectFont::open(&place(style)) {
            fonts.insert(*style, font);
        }
    }
    let missing = styles.iter().filter(|style| !fonts.contains_key(style));
    let missing: Vec<_> = missing.copied().collect();
    if !missing.is_empty() {
        google::download(get, family, &missing, &mut |style, data| {
            if stopped() {
                return Err(STOPPED.into());
            }
            fonts.insert(style, keep(&place(&style), &data)?);
            Ok(())
        })?;
    }
    Ok(styles
        .iter()
        .filter_map(|style| fonts.remove(style))
        .collect())
}

/// Writes a download where the next project finds it. Nobody ever sees half a file or one that is
/// no font.
fn keep(path: &PathBuf, data: &[u8]) -> Result<ProjectFont, String> {
    let failed = |_| "Couldn’t save the font. Check disk space and permissions.".to_owned();
    let folder = path.parent().unwrap_or(path);
    std::fs::create_dir_all(folder).map_err(failed)?;
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(failed)?;
    file.write_all(data).map_err(failed)?;
    file.as_file().sync_all().map_err(failed)?;
    let font = ProjectFont::open(file.path());
    let font = font.map_err(|_| "Google Fonts sent something that is no font. Try again later.")?;
    file.persist(path).map_err(|e| failed(e.error))?;
    Ok(font)
}

#[cfg(test)]
mod tests;
