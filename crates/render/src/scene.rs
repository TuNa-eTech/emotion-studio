//! Scenes written in Rust. The program of a project has them compiled in and draws them as a part
//! of the picture. The app does not: it asks that program for a picture of each scene. Both go
//! through [`crate::Composition`], so that `cargo run` and the app show the same.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use emotion_project::{Clip, Content, Files, Project, Prop, Props};
use emotion_scenes::{Hosts, Layer, Reel, canvas};
use fframes::usvgr::PreloadedImageData;
use fframes::{FFramesContext, FFramesSyncedVideoFrame, Frame, Svgr, svgr};

use crate::composition::placed;
use crate::font::alias;
use crate::sources::light;
use crate::{Error, FONT};

/// What a scene draws from.
pub struct Scene<'a> {
    /// The frame of the scene: 0 is its first. `seconds` and the animations of fframes go by it.
    pub frame: Frame,
    /// What the clip hands over.
    pub props: &'a Props,
    /// Size of the canvas. It has the shape of the clip's box and is as large as fits into the
    /// video: a scene over the whole picture has the size of the video.
    pub width: f32,
    pub height: f32,
    /// Time base in frames, shared by both halves after a cut.
    pub duration: u32,
    pub(crate) light: bool,
}

impl<'a> Scene<'a> {
    /// A number the clip hands over, or else `otherwise`.
    pub fn number(&self, name: &str, otherwise: f64) -> f64 {
        match self.props.get(name) {
            Some(Prop::Number(number)) => *number,
            _ => otherwise,
        }
    }

    /// Words or a color.
    pub fn text(&self, name: &str, otherwise: &'a str) -> &'a str {
        match self.props.get(name) {
            Some(Prop::Text(text)) => text,
            _ => otherwise,
        }
    }

    pub fn flag(&self, name: &str, otherwise: bool) -> bool {
        match self.props.get(name) {
            Some(Prop::Flag(flag)) => *flag,
            _ => otherwise,
        }
    }

    /// The `font-family` of the font whose asset id is in a prop, and else Inter. A family, such
    /// as "Playfair Display", stays as it is.
    pub fn font(&self, name: &str) -> String {
        // The id of a font is the first half of what its own family is made of.
        let is_id = |id: &str| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit());
        match self.text(name, "") {
            "" => FONT.into(),
            id if is_id(id) => alias(id),
            family => family.into(),
        }
    }

    /// Seconds from the start of the scene.
    pub fn seconds(&self) -> f32 {
        self.frame.seconds()
    }

    /// How much of the scene has passed, from 0 to 1.
    pub fn progress(&self) -> f32 {
        let last = self.duration.saturating_sub(1).max(1);
        (self.frame.index as f32 / last as f32).min(1.0)
    }

    /// The image whose asset id is in a prop, for the `href` of an `<image>`.
    pub fn image(
        &self,
        ctx: &FFramesContext<'a, '_>,
        name: &str,
    ) -> Option<Arc<PreloadedImageData>> {
        Some(ctx.get_image(self.text(name, ""))?.href())
    }

    /// The picture of the video whose asset id is in a prop, `seconds` into the file.
    pub fn video(
        &self,
        ctx: &FFramesContext<'a, '_>,
        name: &str,
        seconds: f64,
    ) -> Option<Arc<PreloadedImageData>> {
        let asset = self.text(name, "");
        let copy = light(asset);
        let smaller = self.light && ctx.get_video(&copy).is_some();
        let file = if smaller { copy.as_str() } else { asset };
        let picture = self.frame.video_frame_at(ctx, file, seconds, None)?;
        Some(picture.into_image().href())
    }
}

/// The scenes compiled into a program.
pub trait SceneSet: Sync {
    /// Draws the scene with this name. `None` if there is none.
    fn draw<'a>(
        &self,
        name: &str,
        scene: &Scene<'a>,
        ctx: &FFramesContext<'a, '_>,
    ) -> Option<Svgr<'a>>;
}

static OWN: OnceLock<&'static dyn SceneSet> = OnceLock::new();

/// Draws scenes with code of this program from now on.
pub fn install_scenes(scenes: &'static dyn SceneSet) {
    let _ = OWN.set(scenes);
}

pub(crate) fn draws_itself() -> bool {
    OWN.get().is_some()
}

/// What to do when a scene cannot be drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Mode {
    /// Fails, as the result is to be kept: an export, a cover, a still. Compiles what is not.
    #[default]
    Exact,
    /// Shows why in its place and goes on. Uses the last code that compiled.
    Live,
}

/// Where the scenes of a composition come from.
pub(crate) struct Scenes {
    mode: Mode,
    /// `None` when this program draws them, or when there is no other one.
    reel: Option<Reel>,
    missing: std::collections::BTreeSet<String>,
    /// The last pictures: the boxes of a frame are asked for after the frame, and each clip of a
    /// still picture is drawn again when another one changes.
    drawn: Mutex<VecDeque<Drawn>>,
}

struct Drawn {
    clip: String,
    at: u32,
    light: bool,
    picture: Arc<PreloadedImageData>,
}

/// No mistake: the app compiles it in the background, or downloads what does.
const WAITING: &str = "it is not compiled yet";

/// More would hold much memory: a picture in the size of the video has 8 MB.
const KEPT: usize = 4;

impl fmt::Debug for Scenes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Scenes").field("mode", &self.mode).finish()
    }
}

impl Scenes {
    /// Goes on with `before` where nothing changed.
    pub fn new(
        mode: Mode,
        project: &Project,
        files: &Arc<Files>,
        scale: f64,
        before: Option<&Arc<Self>>,
    ) -> Result<Arc<Self>, Error> {
        let missing: std::collections::BTreeSet<_> = project
            .clips
            .iter()
            .filter_map(|c| c.content.scene())
            .filter(|(name, _)| !project.scenes.contains_key(*name))
            .map(|(name, _)| name.to_owned())
            .collect();
        let none = |reel| {
            Arc::new(Self {
                mode,
                reel,
                missing: missing.clone(),
                drawn: Mutex::default(),
            })
        };
        let shown = |clip: &Clip| clip.content.scene().is_some();
        if draws_itself() || !project.clips.iter().any(shown) {
            return Ok(none(None));
        }
        let program = match mode {
            Mode::Exact => {
                let built = emotion_scenes::build(&project.scenes, &files.cache);
                Some(built.map_err(|error| Error::Custom(error.to_string()))?)
            }
            Mode::Live if project.scenes.is_empty() => None,
            Mode::Live => emotion_scenes::ready(&project.scenes, &files.cache)
                .or_else(|| {
                    let last = before?.reel.as_ref()?.hosts().program.clone();
                    last.path.is_file().then_some(last)
                })
                .or_else(|| emotion_scenes::latest(&project.scenes, &files.cache)),
        };
        let Some(program) = program else {
            return Ok(none(None));
        };
        let before = before.and_then(|scenes| Some((scenes, scenes.reel.as_ref()?)));
        let same = before.filter(|(_, reel)| reel.hosts().program == program);
        if let Some((scenes, reel)) = same
            && scenes.mode == mode
            && scenes.missing == missing
            && reel.is_of(project, scale)
        {
            return Ok(scenes.clone());
        }
        let hosts = match same {
            Some((_, reel)) => reel.hosts().clone(),
            None => Hosts::new(program, files.clone()),
        };
        Ok(none(Some(Reel::new(&hosts, project, scale))))
    }

    /// Draws a clip that shows a scene.
    pub fn draw<'a>(
        &self,
        clip: &'a Clip,
        size: [f32; 2],
        frame: &Frame,
        ctx: &FFramesContext<'a, '_>,
        light: bool,
    ) -> Svgr<'a> {
        let Content::Scene {
            scene,
            x,
            y,
            width,
            height,
            from,
            source_duration,
            props,
        } = &clip.content
        else {
            return svgr!(<g></g>);
        };
        let rect = [*x, *y, *width, *height];
        let [w, h] = canvas([*width, *height], size);
        let at = frame.index as u32 - clip.start;
        let result = if let Some(own) = OWN.get() {
            let mut frame = Frame::clone_with_scene_offset(frame, clip.start as usize);
            frame.index += *from as usize;
            let drawn = own.draw(
                scene,
                &Scene {
                    frame,
                    props,
                    width: w,
                    height: h,
                    duration: source_duration.unwrap_or_else(|| from.saturating_add(clip.duration)),
                    light,
                },
                ctx,
            );
            drawn
                .map(|picture| boxed(picture, [w, h], rect))
                .ok_or_else(|| "it is not in src/scenes".to_owned())
        } else if self.missing.contains(scene) {
            Err("it is not in src/scenes".to_owned())
        } else {
            self.picture(&clip.id, at, light, [w / size[0], h / size[1]])
                .map(|picture| placed(picture, rect, 0))
        };
        match (result, self.mode) {
            (Ok(picture), _) => picture,
            // fframes makes an error of it that tells the frame.
            (Err(why), Mode::Exact) => {
                std::panic::resume_unwind(Box::new(format!("scene {scene}: {why}")))
            }
            (Err(why), Mode::Live) if why == WAITING => {
                stand_in(scene, "Getting ready…", rect, QUIET)
            }
            (Err(why), Mode::Live) => {
                fframes::log::warn!("scene {scene}: {why}");
                stand_in(scene, &why, rect, WRONG)
            }
        }
    }

    /// The picture of a scene. Its canvas takes only `part` of what the program draws, which is as
    /// large as the video.
    fn picture(
        &self,
        clip: &str,
        at: u32,
        light: bool,
        part: [f32; 2],
    ) -> Result<Arc<PreloadedImageData>, String> {
        let reel = self.reel.as_ref().ok_or(WAITING)?;
        let drawn = || self.drawn.lock().unwrap_or_else(PoisonError::into_inner);
        let same = |d: &&Drawn| d.clip == clip && d.at == at && d.light == light;
        if let Some(found) = drawn().iter().find(same) {
            return Ok(found.picture.clone());
        }
        let layer = cut(reel.draw(clip, at, light)?, part);
        let picture = Arc::new(PreloadedImageData {
            id: format!("scene:{clip}:{at}"),
            width: layer.width,
            height: layer.height,
            // Premultiplied already, which `PreloadedImageData::new` would do again.
            data: Cow::Owned(layer.rgba),
        });
        let mut drawn = drawn();
        drawn.push_back(Drawn {
            clip: clip.into(),
            at,
            light,
            picture: picture.clone(),
        });
        if drawn.len() > KEPT {
            drawn.pop_front();
        }
        Ok(picture)
    }
}

/// The upper left corner of a picture.
fn cut(mut layer: Layer, [across, down]: [f32; 2]) -> Layer {
    let part = |side: u32, part: f32| ((side as f32 * part).round() as u32).clamp(1, side.max(1));
    let (width, height) = (part(layer.width, across), part(layer.height, down));
    if width < layer.width {
        let (old, new) = (layer.width as usize * 4, width as usize * 4);
        for row in 0..height as usize {
            layer
                .rgba
                .copy_within(row * old..row * old + new, row * new);
        }
    }
    layer.rgba.truncate(width as usize * height as usize * 4);
    (layer.width, layer.height) = (width, height);
    layer
}

/// A canvas laid over a box of its shape. What is drawn outside of it does not show.
fn boxed<'a>(picture: Svgr<'a>, [w, h]: [f32; 2], [x, y, width, height]: [f32; 4]) -> Svgr<'a> {
    svgr!(
        <svg x={x} y={y} width={width} height={height} viewBox={format!("0 0 {w} {h}")}
             preserveAspectRatio="none">
            <rect width={w} height={h} fill="#000" fill-opacity="0" />
            {picture}
        </svg>
    )
}

/// The ground and the words of a card.
type Colors = [&'static str; 2];
const QUIET: Colors = ["#1f2937", "#d1d5db"];
const WRONG: Colors = ["#450a0a", "#fecaca"];

/// Stands for a scene that cannot be drawn.
fn stand_in<'a>(
    name: &str,
    why: &str,
    [x, y, width, height]: [f32; 4],
    [ground, ink]: Colors,
) -> Svgr<'a> {
    let side = width.min(height) * 0.045;
    let left = x + side * 2.0;
    let line = |at: f32, text: String| {
        svgr!(
            <text x={left} y={y + side * at} font-family={FONT} font-size={side} font-weight="500"
                  fill={ink}>
                {text}
            </text>
        )
    };
    let why = why.lines().find(|line| !line.trim().is_empty());
    let mut why: String = why.unwrap_or_default().chars().take(70).collect();
    if why.is_empty() {
        why = "it has no picture".into();
    }
    svgr!(
        <g>
            <rect x={x} y={y} width={width} height={height} fill={ground} />
            {line(3.0, format!("Scene {name}"))}
            {line(4.6, why)}
        </g>
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_canvas_is_cut_out() {
        let pixel = |n: u8| [n; 4];
        let layer = Layer {
            width: 3,
            height: 2,
            rgba: (0..6).flat_map(pixel).collect(),
        };
        let left = cut(layer, [0.66, 1.0]);
        assert_eq!((left.width, left.height), (2, 2));
        assert_eq!(left.rgba, [0, 1, 3, 4].map(pixel).concat());
        let top = cut(left, [1.0, 0.5]);
        assert_eq!((top.width, top.height), (2, 1));
        assert_eq!(top.rgba, [0, 1].map(pixel).concat());
    }
}
