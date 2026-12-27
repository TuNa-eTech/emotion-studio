//! The files of a project, opened for drawing and mixing.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use emotion_project::{Asset, Files, Media, Project};
use fframes::media::{ImageData, ImageMetadata, PreloadedAudioData, VideoMedia};
use fframes::usvgr::PreloadedImageData;
use fframes::{AudioData, DynamicMediaProvider, RawFontData};

use crate::probe::read_picture;
use crate::scene::{Mode, Scenes, draws_itself};
use crate::{Error, ProjectFont};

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
    fonts: HashMap<String, ProjectFont>,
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

    fn load_fonts(&mut self, project: &Project) -> Result<(), Error> {
        let wanted: HashSet<_> = project
            .clips
            .iter()
            .filter_map(|c| match &c.content {
                emotion_project::Content::Text { font, .. } => font.as_deref(),
                _ => None,
            })
            .collect();
        self.fonts.retain(|hash, _| wanted.contains(hash.as_str()));
        for hash in wanted {
            if !self.fonts.contains_key(hash) {
                let path = self
                    .files
                    .font(hash)
                    .map_err(|e| Error::Custom(e.to_string()))?;
                let font = ProjectFont::read(&path, hash).map_err(Error::Custom)?;
                // fframes resolves by style, not file name. Never silently substitute another face.
                if self.fonts.values().any(|other| other.face == font.face)
                    || (font.family() == "Inter"
                        && font.face.weight == 500
                        && font.face.style == fframes::FontStyle::Normal
                        && font.bytes() != include_bytes!("../assets/Inter-Medium.ttf"))
                {
                    return Err(Error::Custom(format!(
                        "Conflicting files for {} at the same style and weight.",
                        font.family()
                    )));
                }
                self.fonts.insert(hash.into(), font);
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
        let mut media = fonts();
        media
            .fontdata
            .extend(self.fonts.values().map(|font| font.raw.clone()));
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

fn fonts() -> DynamicMediaProvider<'static> {
    let font: &'static [u8] = include_bytes!("../assets/Inter-Medium.ttf");
    DynamicMediaProvider::default().with_font(RawFontData {
        file_name: "Inter-Medium.ttf".into(),
        data: Arc::new(font),
    })
}

/// Preflight face conflicts and tampered files before committing a brand edit.
pub fn check_fonts(project: &Project, files: &Files) -> Result<(), Error> {
    Sources::new(&Arc::new(files.clone())).load_fonts(project)
}
