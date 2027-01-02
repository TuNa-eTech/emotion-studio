//! What the media panel shows of a project's files, and a file being dragged to the timeline.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::browser::Browser;
use emotion_library::Library;
use emotion_project::{Asset, Files, Media as Kind, Project};

use crate::importer::Importer;
use crate::timeline::Landing;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Video,
    Image,
    Sound,
    Font,
    Document,
}

impl Filter {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Video,
        Self::Image,
        Self::Sound,
        Self::Font,
        Self::Document,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Video => "Video",
            Self::Image => "Image",
            Self::Sound => "Audio",
            Self::Font => "Font",
            Self::Document => "Document",
        }
    }

    pub fn takes(self, media: Kind) -> bool {
        match self {
            Self::All => true,
            Self::Video => matches!(media, Kind::Video { .. }),
            Self::Image => matches!(media, Kind::Image { .. }),
            Self::Sound => matches!(media, Kind::Audio { .. }),
            Self::Font => media == Kind::Font,
            Self::Document => media == Kind::Document,
        }
    }
}

/// A tile on its way out of the panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub asset: String,
    /// The pointer, in points of the window.
    pub at: [f32; 2],
}

pub struct Media {
    pub importer: Importer,
    pub files: Arc<Files>,
    pub browser: Browser,
    pub viewer: Option<crate::viewer::Viewer>,
    pub posters: crate::viewer::Posters,
    pub held: Option<Held>,
    /// Files from another app are over the window.
    pub dropping: bool,
    /// They are over the chat, which attaches them to the message.
    pub dropping_on_chat: bool,
    /// Where on the timeline the tile or the files would go.
    pub landing: Option<Landing>,
    /// Why the last import left something out.
    pub problem: Option<String>,
    /// Whether the panel with volume and fades is open.
    pub mixing: bool,
    pub(crate) missing: HashSet<String>,
    peaks: HashMap<String, Arc<Vec<u8>>>,
}

impl Media {
    pub fn new(library: &Library, files: Files) -> Self {
        Self {
            importer: Importer::spawn(library),
            files: Arc::new(files),
            browser: Browser::default(),
            viewer: None,
            posters: crate::viewer::Posters::new(),
            held: None,
            dropping: false,
            dropping_on_chat: false,
            landing: None,
            problem: None,
            mixing: false,
            missing: HashSet::new(),
            peaks: HashMap::new(),
        }
    }

    /// Starts over with the files of another project.
    pub fn open(&mut self, files: Files, project: &Project) {
        self.files = Arc::new(files);
        self.browser = Browser::default();
        self.viewer = None;
        self.held = None;
        (self.problem, self.mixing, self.landing) = (None, false, None);
        self.peaks.clear();
        self.look_for(project);
        self.prepare(project);
    }

    /// Makes what is missing of waveforms and light copies, in the background.
    pub fn prepare(&self, project: &Project) {
        for asset in &project.assets {
            self.importer.prepare(asset, &self.files, project.fps);
        }
    }

    /// Looks which files are there. Returns whether that changed.
    pub fn look_for(&mut self, project: &Project) -> bool {
        let gone = |a: &&Asset| !self.files.asset(a).is_file();
        let missing = project.assets.iter().filter(gone).map(|a| a.id.clone());
        let missing: HashSet<String> = missing.collect();
        let changed = missing != self.missing;
        self.missing = missing;
        changed
    }

    /// Adds to what is said about the last import.
    pub fn complain(&mut self, problem: String) {
        self.problem = Some(match self.problem.take() {
            Some(before) => format!("{before} {problem}"),
            None => problem,
        });
    }

    pub fn is_missing(&self, asset: &str) -> bool {
        self.missing.contains(asset)
    }

    pub fn set_peaks(&mut self, asset: String, peaks: Arc<Vec<u8>>) {
        self.peaks.insert(asset, peaks);
    }

    pub fn peaks(&self, asset: &str) -> Option<&[u8]> {
        self.peaks.get(asset).map(|p| p.as_slice())
    }
}

/// The loudest of the waveform between two times in seconds, from 0 to 1.
pub fn loudest(peaks: &[u8], from: f64, to: f64) -> f32 {
    let rate = f64::from(emotion_render::PEAKS);
    let first = (from * rate).max(0.0) as usize;
    let last = ((to * rate).ceil().max(0.0) as usize).max(first + 1);
    let part = peaks.get(first..last.min(peaks.len())).unwrap_or(&[]);
    part.iter().max().map_or(0.0, |p| f32::from(*p) / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_waveform_is_read_by_time() {
        let mut peaks = vec![0; 300];
        peaks[150] = 255;
        assert_eq!(loudest(&peaks, 1.0, 1.5), 0.0);
        assert_eq!(loudest(&peaks, 1.4, 1.6), 1.0);
        // Less than one value wide, and past the end.
        assert_eq!(loudest(&peaks, 1.501, 1.502), 1.0);
        assert_eq!(loudest(&peaks, 5.0, 6.0), 0.0);
    }
}
