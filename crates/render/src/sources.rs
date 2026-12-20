//! The files of a project, opened for drawing and mixing.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use emotion_project::{Asset, Files, Media, Project};
use fframes::media::{ImageData, ImageMetadata, PreloadedAudioData, VideoMedia};
use fframes::usvgr::PreloadedImageData;
use fframes::{AudioData, DynamicMediaProvider, RawFontData};

use crate::Error;
use crate::probe::read_picture;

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
    pictures: HashMap<String, ImageData<'static>>,
    sounds: HashMap<String, PreloadedAudioData<'static>>,
}

impl Sources {
    pub fn new(files: &Arc<Files>) -> Self {
        Self {
            files: files.clone(),
            ..Self::default()
        }
    }

    /// Starts over when the files are others than before.
    pub fn of(&mut self, files: &Arc<Files>) -> &mut Self {
        if self.files != *files {
            *self = Self::new(files);
        }
        self
    }

    /// Reads the pictures of `project` that are new, and forgets those it does not use. Files
    /// that cannot be read are left out.
    pub fn load_pictures(&mut self, project: &Project) -> &Self {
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
        self
    }

    /// Like [`Self::load_pictures`], for what `project` plays.
    pub fn load_sounds(&mut self, project: &Project) -> &Self {
        let heard: HashSet<&str> = project.heard().map(|(_, a, _)| a.id.as_str()).collect();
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
