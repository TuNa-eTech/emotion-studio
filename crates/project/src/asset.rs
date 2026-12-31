//! Files a project uses: pictures, videos, sounds, fonts and documents in its folder.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Clip, Content, DocumentError, Project};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    /// Made from the file's content, so the same file is never there twice.
    pub id: String,
    /// The file's name when it was imported.
    pub name: String,
    /// The file's name in the project's `assets` folder.
    pub file: String,
    pub media: Media,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Media {
    Image {
        width: u32,
        height: u32,
    },
    /// The size is that of the upright picture.
    Video {
        width: u32,
        height: u32,
        /// Degrees to turn the stored picture clockwise: phones store portrait videos sideways.
        turn: u32,
        /// Length in frames of the project.
        frames: u32,
        sound: bool,
    },
    Audio {
        frames: u32,
    },
    /// Letters for text clips, which name it in `font`. Its file is that of [`Files::font`].
    Font,
    /// Any other file, such as notes, tables or an archive: to read and not to play.
    Document,
}

impl Media {
    /// Length in frames of the project. Only what plays has one.
    pub fn frames(self) -> Option<u32> {
        match self {
            Self::Image { .. } | Self::Font | Self::Document => None,
            Self::Video { frames, .. } | Self::Audio { frames } => Some(frames),
        }
    }

    pub fn size(self) -> Option<[u32; 2]> {
        match self {
            Self::Image { width, height } | Self::Video { width, height, .. } => {
                Some([width, height])
            }
            Self::Audio { .. } | Self::Font | Self::Document => None,
        }
    }

    pub fn has_sound(self) -> bool {
        matches!(self, Self::Audio { .. } | Self::Video { sound: true, .. })
    }

    /// Whether a clip can show or play it.
    pub fn is_playable(self) -> bool {
        !matches!(self, Self::Font | Self::Document)
    }
}

impl Asset {
    /// The font as text clips name it.
    pub fn font(&self) -> Option<&str> {
        let hash = self.file.strip_prefix("brand-")?.strip_suffix(".font")?;
        (self.media == Media::Font).then_some(hash)
    }

    /// Whether its names stay inside the project's folder. The id names files in the cache.
    pub(crate) fn check(&self) -> Result<(), DocumentError> {
        for name in [&self.file, &self.id] {
            if !is_plain(name) {
                return Err(DocumentError::BadFile(name.clone()));
            }
        }
        // Text finds the font by its content, so the file must have the name made from it.
        let named = |hash| Files::font_name(hash).is_ok() && hash.get(..16) == Some(&self.id);
        if self.media == Media::Font && !self.font().is_some_and(named) {
            return Err(DocumentError::BadFile(self.file.clone()));
        }
        Ok(())
    }

    /// Content that shows the asset as large as fits in a frame, or plays it. Fonts and documents
    /// have none.
    pub fn content(&self, frame: [u32; 2]) -> Option<Content> {
        let asset = self.id.clone();
        let [x, y, width, height] = match self.media.size() {
            Some(size) => fit(size, frame),
            None => [0.0; 4],
        };
        Some(match self.media {
            Media::Image { .. } => Content::Image {
                asset,
                x,
                y,
                width,
                height,
            },
            Media::Video { .. } => Content::Video {
                asset,
                x,
                y,
                width,
                height,
                from: 0,
                volume: 1.0,
            },
            Media::Audio { .. } => Content::Audio {
                asset,
                from: 0,
                volume: 1.0,
            },
            Media::Font | Media::Document => return None,
        })
    }
}

/// Left, top, width and height of the largest `size` in the middle of `frame`.
fn fit(size: [u32; 2], frame: [u32; 2]) -> [f32; 4] {
    let [w, h] = size.map(|s| s.max(1) as f32);
    let [across, down] = frame.map(|s| s as f32);
    let by = (across / w).min(down / h);
    let (w, h) = ((w * by).round(), (h * by).round());
    [
        ((across - w) / 2.0).round(),
        ((down - h) / 2.0).round(),
        w,
        h,
    ]
}

/// Whether a name stays inside the folder it is joined to.
pub(crate) fn is_plain(file: &str) -> bool {
    let name = Path::new(file).file_name();
    name.is_some_and(|name| name == file) && !file.contains(['/', '\\'])
}

impl Project {
    pub fn asset(&self, id: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.id == id)
    }

    /// Clips that use an asset. Those of a font are written in it.
    pub fn uses<'a>(&'a self, asset: &'a str) -> impl Iterator<Item = &'a Clip> {
        let font = self.asset(asset).and_then(Asset::font);
        self.clips
            .iter()
            .filter(move |c| c.content.uses(asset) || (font.is_some() && c.content.font() == font))
    }

    /// The imported font with this SHA-256.
    pub fn font_asset(&self, hash: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.font() == Some(hash))
    }

    /// The assets of each clip and cover layer that has some, as often as they are used.
    pub fn used_assets(&self) -> impl Iterator<Item = &str> {
        let clips = self.clips.iter().map(|c| &c.content);
        let layers = self.cover.iter().flat_map(|c| &c.layers);
        let contents = clips.chain(layers.map(|l| &l.content));
        contents.flat_map(move |content| {
            let words = content.scene().is_some();
            let used = content.used_assets();
            let font = content.font().and_then(|hash| self.font_asset(hash));
            used.filter(move |id| !words || self.asset(id).is_some())
                .chain(font.map(|a| a.id.as_str()))
        })
    }

    /// The file a clip plays, and how many frames of it are left behind the clip's end.
    pub(crate) fn rest(&self, clip: &Clip) -> Option<u32> {
        let frames = self.asset(clip.content.asset()?)?.media.frames()?;
        Some(frames.saturating_sub(clip.content.from().saturating_add(clip.duration)))
    }

    /// Clips that can be heard, with their volume.
    pub fn heard(&self) -> impl Iterator<Item = (&Clip, &Asset, f32)> {
        self.clips.iter().filter_map(|clip| {
            let volume = clip.content.volume()?;
            let asset = self.asset(clip.content.asset()?)?;
            let muted = self.tracks.iter().any(|t| t.id == clip.track && t.muted);
            (volume > 0.0 && !muted && asset.media.has_sound()).then_some((clip, asset, volume))
        })
    }
}

/// Where the files of a project are on disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files {
    /// What was imported.
    pub assets: PathBuf,
    /// What can be made again from it.
    pub cache: PathBuf,
}

impl Files {
    fn font_name_checked(hash: &str) -> bool {
        hash.len() == 64
            && hash
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }

    /// The name in `assets` of the font with this SHA-256.
    pub fn font_name(hash: &str) -> Result<String, DocumentError> {
        if !Self::font_name_checked(hash) {
            return Err(DocumentError::BadFile(hash.into()));
        }
        Ok(format!("brand-{hash}.font"))
    }

    pub fn font(&self, hash: &str) -> Result<PathBuf, DocumentError> {
        Ok(self.assets.join(Self::font_name(hash)?))
    }

    pub fn asset(&self, asset: &Asset) -> PathBuf {
        self.assets.join(&asset.file)
    }

    /// Cache data is disposable. Recreate only this directory, never a deleted project.
    pub fn ensure_cache(&self) -> std::io::Result<()> {
        match std::fs::create_dir(&self.cache) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && self.cache.is_dir() => {
                Ok(())
            }
            result => result,
        }
    }

    /// The small copy of a video that the preview plays.
    pub fn light(&self, asset: &Asset) -> PathBuf {
        self.cache.join(format!("{}.light.mp4", asset.id))
    }

    /// The waveform of a sound.
    pub fn peaks(&self, asset: &Asset) -> PathBuf {
        self.cache.join(format!("{}.peaks", asset.id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_fits_in_the_middle_of_the_frame() {
        assert_eq!(fit([1080, 1920], [1920, 1080]), [656.0, 0.0, 608.0, 1080.0]);
        assert_eq!(fit([4000, 1000], [1080, 1080]), [0.0, 405.0, 1080.0, 270.0]);
        assert_eq!(fit([0, 0], [1080, 1080]), [0.0, 0.0, 1080.0, 1080.0]);
    }

    #[test]
    fn files_cannot_be_outside_the_folder() {
        for name in ["a.mp4", "Ảnh 1.png", ".hidden"] {
            assert!(is_plain(name), "{name}");
        }
        for name in [
            "",
            ".",
            "..",
            "../a.mp4",
            "/etc/passwd",
            "a/b.png",
            "a/",
            "..\\a",
        ] {
            assert!(!is_plain(name), "{name}");
        }
    }
}
