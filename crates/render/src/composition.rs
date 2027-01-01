use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use emotion_project::{Clip, Content, Media, Project};
use fframes::media::{FrameConvertOptions, ResizeVideoFrame};
use fframes::{
    AudioMap, Color, Duration, DynamicMediaProvider, FFramesContext, FFramesSyncedVideoFrame,
    Frame, Rotate, Svgr, Transform, Video, svgr,
};

use crate::FONT;
use crate::font::Face;
use crate::scene::Scenes;
use crate::sound::audio_map;
use crate::sources::light;
use crate::text::{self, Faces, Lines, Written};

/// Before the id of a clip's group in the picture.
pub(crate) const CLIP_ID: &str = "clip:";

/// Runs an expression with the composition of a project, its media and a scale. The sizes are spelled out here
/// once, because fframes needs each of them at compile time.
macro_rules! with_composition {
    ($project:expr, $media:expr, $scenes:expr, $scale:expr, $video:ident => $body:expr) => {{
        use emotion_project::Size;
        const fn side(size: Size, axis: usize) -> usize {
            size.pixels()[axis] as usize
        }
        macro_rules! of {
            ($size:path) => {{
                let $video = $crate::Composition::<{ side($size, 0) }, { side($size, 1) }>::new(
                    $project, $media, $scenes, $scale,
                );
                $body
            }};
        }
        match $project.size {
            Size::Landscape => of!(Size::Landscape),
            Size::Portrait => of!(Size::Portrait),
            Size::Square => of!(Size::Square),
            Size::Feed => of!(Size::Feed),
        }
    }};
}
pub(crate) use with_composition;

/// Interprets a project document as an fframes video. The size is part of the type because
/// fframes takes it from associated constants.
#[derive(Debug)]
pub struct Composition<const W: usize, const H: usize> {
    project: Arc<Project>,
    /// Names of the files there are. What is missing shows as a grey box.
    files: HashSet<String>,
    fonts: Faces,
    lines: Lines,
    /// Size of the output against the composition.
    scale: f64,
    scenes: Arc<Scenes>,
    /// Draws the light copies of videos where there are some.
    light: AtomicBool,
}

impl<const W: usize, const H: usize> Composition<W, H> {
    pub(crate) fn new(
        project: Arc<Project>,
        media: &DynamicMediaProvider<'_>,
        scenes: Arc<Scenes>,
        scale: f64,
    ) -> Self {
        let names = media.images.keys().chain(media.videos.keys());
        let fonts = media.fontdata.iter().skip(1);
        let fonts: Faces = fonts
            .filter_map(|f| Some((f.file_name.clone(), Face::read(f)?)))
            .collect();
        Self {
            files: names.cloned().collect(),
            lines: text::lines(&project, &media.fontdata, &fonts),
            project,
            fonts,
            scenes,
            scale,
            light: AtomicBool::new(false),
        }
    }
}

/// A composition that can be drawn from light copies.
pub(crate) trait Lightened: Video {
    fn set_light(&self, light: bool);

    /// Whether a frame looks rougher with light copies.
    fn has_light(&self, frame: u32) -> bool;
}

impl<const W: usize, const H: usize> Lightened for Composition<W, H> {
    fn set_light(&self, light: bool) {
        self.light.store(light, Ordering::Relaxed);
    }

    fn has_light(&self, frame: u32) -> bool {
        self.project.visible_at(frame).any(|clip| {
            let mut used = clip.content.used_assets();
            used.any(|asset| self.files.contains(&light(asset)))
        })
    }
}

/// A composition on glass instead of its background, which is part of a type in fframes.
pub(crate) struct Glass<V>(pub V);

impl<const W: usize, const H: usize> Lightened for Glass<Composition<W, H>> {
    fn set_light(&self, light: bool) {
        self.0.set_light(light);
    }

    fn has_light(&self, frame: u32) -> bool {
        self.0.has_light(frame)
    }
}

impl<const W: usize, const H: usize> Video for Glass<Composition<W, H>> {
    const FPS: usize = 30;
    const WIDTH: usize = W;
    const HEIGHT: usize = H;
    const BACKGROUND_COLOR: Color = Color::TRANSPARENT;

    fn duration(&self) -> Duration<'_> {
        self.0.duration()
    }

    fn audio(&self) -> AudioMap<'_> {
        self.0.audio()
    }

    fn render_frame<'a>(&'a self, frame: Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        let clips = self.0.draw_clips(&frame, ctx);
        svgr!(
            <svg xmlns="http://www.w3.org/2000/svg" viewBox={format!("0 0 {W} {H}")} width={W} height={H}>
                {clips}
            </svg>
        )
    }
}

impl<const W: usize, const H: usize> Video for Composition<W, H> {
    /// Only a default: callers pass the project's rate as `RenderOptions::override_fps`.
    const FPS: usize = 30;
    const WIDTH: usize = W;
    const HEIGHT: usize = H;

    fn duration(&self) -> Duration<'_> {
        Duration::Frames(self.project.duration as usize)
    }

    fn audio(&self) -> AudioMap<'_> {
        audio_map(&self.project)
    }

    fn render_frame<'a>(&'a self, frame: Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        let clips = self.draw_clips(&frame, ctx);
        svgr!(
            <svg xmlns="http://www.w3.org/2000/svg" viewBox={format!("0 0 {W} {H}")} width={W} height={H}>
                <rect width={W} height={H} fill={self.project.background.as_str()} />
                {clips}
            </svg>
        )
    }
}

impl<const W: usize, const H: usize> Composition<W, H> {
    fn draw_clips<'a>(&'a self, frame: &Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        let clips = self.project.visible_at(frame.index as u32);
        clips
            .filter(|clip| clip.content.is_drawn())
            .map(|clip| self.draw_clip(clip, frame, ctx))
            .collect()
    }

    fn draw_clip<'a>(
        &'a self,
        clip: &'a Clip,
        frame: &Frame,
        ctx: &FFramesContext<'a, '_>,
    ) -> Svgr<'a> {
        let index = frame.index as u32;
        let [dx, dy] = clip.offset_at(index);
        let content = match &clip.content {
            Content::Image {
                asset,
                x,
                y,
                width,
                height,
            } => {
                let size = [*x, *y, *width, *height];
                let picture = self.files.contains(asset).then(|| ctx.get_image(asset));
                match picture.flatten() {
                    Some(picture) => placed(picture.href(), size, 0),
                    None => missing(size),
                }
            }
            Content::Video {
                asset,
                x,
                y,
                width,
                height,
                from,
                ..
            } => {
                let size = [*x, *y, *width, *height];
                self.draw_video(clip, asset, size, *from, frame, ctx)
            }
            Content::Scene { .. } => {
                let light = self.light.load(Ordering::Relaxed);
                let size = [W as f32, H as f32];
                self.scenes.draw(clip, size, frame, ctx, light)
            }
            _ => {
                let lines = self.lines.get(&clip.id);
                let set = lines.and_then(|l| text::draw(&clip.id, &clip.content, l, &self.fonts));
                set.unwrap_or_else(|| draw_shape(clip, index, &self.fonts))
            }
        };
        svgr!(
            <g id={format!("{CLIP_ID}{}", clip.id)} transform={Transform::translate(dx, dy)}
               opacity={clip.opacity_at(index)}>
                {content}
            </g>
        )
    }

    fn draw_video<'a>(
        &self,
        clip: &Clip,
        asset: &str,
        size: [f32; 4],
        from: u32,
        frame: &Frame,
        ctx: &FFramesContext<'a, '_>,
    ) -> Svgr<'a> {
        let fps = frame.fps as f64;
        let start = f64::from(from) / fps;
        let copy = light(asset);
        let picture = if self.light.load(Ordering::Relaxed) && self.files.contains(&copy) {
            // All parts share a decoder: in this file jumps cost nothing.
            let at = start + f64::from(frame.index as u32 - clip.start) / fps;
            let picture = frame.video_frame_at(ctx, &copy, at, None);
            picture.map(|p| placed(p.into_image().href(), size, 0))
        } else if self.files.contains(asset) {
            let playing =
                fframes::Clip::new(asset, start..).at((f64::from(clip.start) / fps) as f32);
            let turn = match self.project.asset(asset).map(|a| a.media) {
                Some(Media::Video { turn, .. }) => turn,
                _ => 0,
            };
            let picture = playing.frame(frame, ctx);
            picture.and_then(|p| turned(&*p, size, turn, self.scale))
        } else {
            return missing(size);
        };
        // Nothing past the end of the file.
        picture.unwrap_or_else(|| svgr!(<g></g>))
    }
}

/// A video frame in a box, turned clockwise, with no more pixels than the output shows.
pub(crate) fn turned<'a, 'm>(
    frame: &impl FFramesSyncedVideoFrame<'m>,
    size: [f32; 4],
    turn: u32,
    scale: f64,
) -> Option<Svgr<'a>> {
    let [_, _, width, height] = size;
    let (across, down) = match turn % 180 {
        0 => (width, height),
        _ => (height, width),
    };
    let pixels = |side: f32, stored: u32| {
        let shown = (f64::from(side) * scale).ceil() as u32;
        shown.clamp(2, stored.max(2))
    };
    let resize = ResizeVideoFrame {
        width: pixels(across, frame.width()),
        height: pixels(down, frame.height()),
    };
    let picture = frame.into_resized_image(&FrameConvertOptions { resize })?;
    Some(placed(picture.href(), size, turn))
}

/// Pixels stretched over a box, after turning them clockwise.
pub(crate) fn placed<'a>(
    pixels: Arc<fframes::usvgr::PreloadedImageData>,
    [x, y, width, height]: [f32; 4],
    turn: u32,
) -> Svgr<'a> {
    let (across, down) = match turn % 180 {
        0 => (width, height),
        _ => (height, width),
    };
    let middle = (x + width / 2.0, y + height / 2.0);
    let about = Transform::rotate(Rotate {
        angle: f64::from(turn),
        origin: Some((f64::from(middle.0), f64::from(middle.1))),
    });
    svgr!(
        <image href={pixels} x={middle.0 - across / 2.0} y={middle.1 - down / 2.0}
               width={across} height={down} preserveAspectRatio="none" transform={about} />
    )
}

/// Stands for a file that is gone.
fn missing<'a>([x, y, width, height]: [f32; 4]) -> Svgr<'a> {
    let side = width.min(height) * 0.16;
    let (cx, cy) = (x + width / 2.0, y + height / 2.0);
    svgr!(
        <g>
            <rect x={x} y={y} width={width} height={height} fill="#3f3f46" />
            <text x={cx} y={cy + side / 3.0} font-family={FONT} font-size={side} font-weight="500"
                  fill="#d4d4d8" text-anchor="middle">
                {"File missing"}
            </text>
        </g>
    )
}

fn draw_shape<'a>(clip: &'a Clip, frame: u32, fonts: &Faces) -> Svgr<'a> {
    match &clip.content {
        Content::Rect {
            x,
            y,
            width,
            height,
            radius,
            fill,
        } => svgr!(
            <rect x={*x} y={*y} width={*width} height={*height} rx={*radius} fill={fill.as_str()} />
        ),
        Content::Glow {
            x,
            y,
            radius,
            color,
        } => {
            let id = format!("glow-{}", clip.id.replace(' ', "-"));
            let fill = format!("url(#{id})");
            svgr!(
                <g>
                    <defs>
                        <radialGradient id={id} cx="0.5" cy="0.5" r="0.5">
                            <stop offset="0" stop-color={color.as_str()} stop-opacity="0.8" />
                            <stop offset="1" stop-color={color.as_str()} stop-opacity="0" />
                        </radialGradient>
                    </defs>
                    <circle cx={*x} cy={*y} r={*radius} fill={fill} />
                </g>
            )
        }
        Content::Text {
            x,
            y,
            size,
            fill,
            text,
            font,
            style,
        } => {
            let font = Written::new(font.as_deref(), style, fonts);
            let (weight, slant) = (font.weight, font.slant());
            svgr!(
                <text x={*x} y={*y} font-family={font.family} font-size={*size} font-weight={weight} font-style={slant}
                      fill={fill.as_str()} text-anchor="middle">
                    {text.as_str()}
                </text>
            )
        }
        Content::FrameCounter { x, y, size, fill } => svgr!(
            <text x={*x} y={*y} font-family={FONT} font-size={*size} font-weight="500"
                  fill={fill.as_str()}>
                {format!("frame {frame}")}
            </text>
        ),
        Content::Image { .. }
        | Content::Video { .. }
        | Content::Audio { .. }
        | Content::Scene { .. } => {
            svgr!(<g></g>)
        }
    }
}
