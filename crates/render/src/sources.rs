//! The files of a project, opened for drawing and mixing.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use emotion_project::{Asset, Content, Files, Media, Project};
use fframes::media::{ImageData, ImageMetadata, PreloadedAudioData, VideoMedia};
use fframes::usvgr::PreloadedImageData;
use fframes::{AudioData, DynamicMediaProvider, RawFontData};

use crate::font::{Face, missing};
use crate::probe::read_picture;
use crate::scene::{Mode, Scenes, draws_itself};
use crate::{Error, ProjectFont, sfnt};

/// Samples per second of everything that is mixed.
pub const RATE: u32 = 48_000;

/// The name of a video's light copy next to the video itself.
pub(crate) fn light(asset: &str) -> String {
    format!("light/{asset}")
}

/// Keeps what is decoded, so that an edit does not read every file again.
#[derive(Default)]
pub(crate) struct Sources {
    files: Arc<Files>,
    /// By the SHA-256 of their files, in an order that is the same in the preview and the export.
    fonts: BTreeMap<String, RawFontData>,
    pictures: HashMap<String, ImageData<'static>>,
    mode: Mode,
    scenes: Option<Arc<Scenes>>,
    sounds: HashMap<String, PreloadedAudioData<'static>>,
}

impl Sources {
    pub fn new(files: &Arc<Files>) -> Self {
        Self {
            files: files.clone(),
            ..Self::default()
        }
    }

    /// For a preview: a scene that fails shows why and does not end the rest.
    pub fn live(files: &Arc<Files>) -> Self {
        Self {
            mode: Mode::Live,
            ..Self::new(files)
        }
    }

    /// Starts over when the files are others than before.
    pub fn of(&mut self, files: &Arc<Files>) -> &mut Self {
        if self.files != *files {
            *self = Self {
                mode: self.mode,
                ..Self::new(files)
            };
        }
        self
    }

    /// The fonts text is written in. The others of the project are only read when something may
    /// need them: the code of a scene names its own, and letters a font lacks are in another one.
    fn load_fonts(&mut self, project: &Project) -> Result<(), Error> {
        let mut wanted: BTreeSet<_> = texts(project).filter_map(|(_, font)| font).collect();
        self.read_fonts(&wanted)?;
        let scenes = || project.clips.iter().any(|c| c.content.scene().is_some());
        let lacking = |(text, font): (&str, Option<&str>)| {
            let font = font.and_then(|hash| self.fonts.get(hash));
            let font = font.map_or(INTER, |font| font.data.as_ref().as_ref());
            !missing(font, text).is_empty()
        };
        if (draws_itself() && scenes()) || texts(project).any(lacking) {
            let own: BTreeSet<_> = project.assets.iter().filter_map(Asset::font).collect();
            // Text goes on without them.
            let mode = std::mem::replace(&mut self.mode, Mode::Live);
            let read = self.read_fonts(&own);
            self.mode = mode;
            read?;
            wanted.extend(own);
        }
        self.fonts.retain(|hash, _| wanted.contains(hash.as_str()));
        Ok(())
    }

    /// An exact picture needs every font. A live one shows text without its font in the app's own.
    fn read_fonts(&mut self, wanted: &BTreeSet<&str>) -> Result<(), Error> {
        for &hash in wanted {
            if self.fonts.contains_key(hash) {
                continue;
            }
            let path = self.files.font(hash).map_err(|e| e.to_string());
            match path.and_then(|path| ProjectFont::read(&path, hash)) {
                Ok(font) => drop(self.fonts.insert(hash.into(), font.raw)),
                Err(why) if self.mode == Mode::Exact => return Err(Error::Custom(why)),
                Err(why) => fframes::log::warn!("cannot read the font {hash}: {why}"),
            }
        }
        Ok(())
    }

    /// Reads the pictures of `project` that are new, and forgets those it does not use. Files
    /// that cannot be read are left out.
    pub fn load_pictures(&mut self, project: &Project) -> Result<&Self, Error> {
        self.load_fonts(project)?;
        let wanted = used(project, |a| matches!(a.media, Media::Image { .. }));
        let files = &self.files;
        renew(&mut self.pictures, &wanted, |asset| {
            let picture = read_picture(&files.asset(asset))
                .map_err(|error| tell(asset, &error))
                .ok()?;
            let (width, height) = (picture.width(), picture.height());
            let pixels = picture.into_rgba8().into_raw();
            let data = PreloadedImageData::new(asset.id.clone(), width, height, &pixels);
            let metadata = ImageMetadata { width, height };
            let name = asset.id.clone();
            Some(ImageData::new_from_raw_data(Arc::new(data), name, metadata))
        });
        if draws_itself() && shown_sounds(project).next().is_some() {
            self.load_sounds(project);
        }
        Ok(self)
    }

    /// Prepares the scenes of `project` for an output `scale` times its size.
    pub fn load_scenes(&mut self, project: &Project, scale: f64) -> Result<Arc<Scenes>, Error> {
        let before = self.scenes.as_ref();
        let scenes = Scenes::new(self.mode, project, &self.files, scale, before)?;
        self.scenes = Some(scenes.clone());
        Ok(scenes)
    }

    /// Like [`Self::load_pictures`], for what `project` plays.
    pub fn load_sounds(&mut self, project: &Project) -> &Self {
        let mut heard: HashSet<&str> = project.heard().map(|(_, a, _)| a.id.as_str()).collect();
        if draws_itself() {
            heard.extend(shown_sounds(project));
        }
        let wanted = used(project, |a| heard.contains(a.id.as_str()));
        let files = &self.files;
        renew(&mut self.sounds, &wanted, |asset| {
            let path = files.asset(asset);
            PreloadedAudioData::decode_raw_file_stereo(Some(RATE), &path)
                .map_err(|error| tell(asset, &Error::from(error)))
                .ok()
        });
        self
    }

    /// What is loaded, the videos of `project` and the font.
    pub fn provider(&self, project: &Project) -> DynamicMediaProvider<'_> {
        let mut media = DynamicMediaProvider::default().with_font(inter(&self.fonts));
        media.fontdata.extend(self.fonts.values().cloned());
        media.images.clone_from(&self.pictures);
        for (name, sound) in &self.sounds {
            let shared = PreloadedAudioData {
                samples: Cow::Borrowed(&*sound.samples),
                right: sound.right.as_deref().map(Cow::Borrowed),
                sample_rate: sound.sample_rate,
            };
            let sound = AudioData::Preloaded(shared);
            media.audio.insert(name.clone(), sound);
        }
        for asset in used(project, |a| matches!(a.media, Media::Video { .. })) {
            let paths = [
                (asset.id.clone(), self.files.asset(asset)),
                (light(&asset.id), self.files.light(asset)),
            ];
            for (name, path) in paths.into_iter().filter(|(_, path)| path.is_file()) {
                let metadata = None;
                media.videos.insert(name, VideoMedia { metadata, path });
            }
        }
        media
    }
}

/// Leaves out the assets that no clip uses, and refuses if the file of another one is gone. Fonts
/// stay, as a scene finds them by their family and text takes the letters it lacks from them.
pub(crate) fn only_used(project: &mut Project, files: &Files) -> Result<(), Error> {
    let clips = project.clips.iter();
    let used: HashSet<_> = clips.flat_map(|c| c.content.used_assets()).collect();
    let gone = |a: &&Asset| used.contains(a.id.as_str()) && !files.asset(a).is_file();
    if let Some(gone) = project.assets.iter().find(gone) {
        return Err(Error::MissingRequiredMedia(gone.name.clone()));
    }
    let kept = |a: &Asset| a.media == Media::Font || used.contains(a.id.as_str());
    project.assets = project.assets.iter().filter(|a| kept(a)).cloned().collect();
    Ok(())
}

/// Sounds that a scene draws, such as in a waveform.
fn shown_sounds(project: &Project) -> impl Iterator<Item = &str> {
    let scenes = project.clips.iter().filter(|c| c.content.scene().is_some());
    let used = scenes.flat_map(|c| c.content.used_assets());
    used.filter(|id| project.asset(id).is_some_and(|a| a.media.has_sound()))
}

fn used(project: &Project, is: impl Fn(&Asset) -> bool) -> Vec<&Asset> {
    let assets = project.assets.iter().filter(|a| is(a));
    assets
        .filter(|a| project.uses(&a.id).next().is_some())
        .collect()
}

fn renew<T>(
    loaded: &mut HashMap<String, T>,
    wanted: &[&Asset],
    load: impl Fn(&Asset) -> Option<T>,
) {
    loaded.retain(|id, _| wanted.iter().any(|a| a.id == *id));
    for asset in wanted {
        if !loaded.contains_key(&asset.id)
            && let Some(value) = load(asset)
        {
            loaded.insert(asset.id.clone(), value);
        }
    }
}

fn tell(asset: &Asset, error: &Error) {
    fframes::log::warn!("cannot read {} ({}): {error}", asset.name, asset.file);
}

const INTER: &[u8] = include_bytes!("../assets/Inter-Medium.ttf");

/// The app's own font, which also stands in for every font there is not. Without one fframes
/// leaves the text out.
fn inter(others: &BTreeMap<String, RawFontData>) -> RawFontData {
    /// Where fframes looks last, for it is what fontdb calls its serif font.
    const LAST: &str = "Times New Roman";
    static INSTEAD: OnceLock<Arc<Vec<u8>>> = OnceLock::new();
    let taken = |font| Face::read(font).is_some_and(|face| face.family == LAST);
    let data: Arc<dyn AsRef<[u8]> + Send + Sync> = if others.values().any(taken) {
        Arc::new(INTER)
    } else {
        let named = || sfnt::also_known_as(INTER, &[LAST]).unwrap_or_else(|| INTER.to_vec());
        INSTEAD.get_or_init(|| Arc::new(named())).clone()
    };
    RawFontData {
        file_name: "Inter-Medium.ttf".into(),
        data,
    }
}

/// The first letters of `text` that the app's own font does not have.
pub fn missing_letters(text: &str) -> Vec<char> {
    missing(INTER, text)
}

/// The words of text clips, each with its font.
fn texts(project: &Project) -> impl Iterator<Item = (&str, Option<&str>)> {
    let contents = project.clips.iter().map(|c| &c.content);
    contents.filter_map(|content| match content {
        Content::Text { text, font, .. } => Some((text.as_str(), font.as_deref())),
        _ => None,
    })
}

/// Whether the fonts of every text are there and unchanged, before an edit is made.
pub fn check_fonts(project: &Project, files: &Files) -> Result<(), Error> {
    Sources::new(&Arc::new(files.clone())).load_fonts(project)
}
