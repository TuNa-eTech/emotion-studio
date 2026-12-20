use std::sync::Arc;

use emotion_project::{Clip, Content, Project};
use fframes::{AudioMap, Duration, FFramesContext, Frame, Svgr, Transform, Video, svgr};

use crate::FONT;

/// Before the id of a clip's group in the picture.
pub(crate) const CLIP_ID: &str = "clip:";

/// Runs an expression with the composition of a project's size. The sizes are spelled out here
/// once, because fframes needs each of them at compile time.
macro_rules! with_composition {
    ($project:expr, $video:ident => $body:expr) => {{
        use emotion_project::Size;
        const fn side(size: Size, axis: usize) -> usize {
            size.pixels()[axis] as usize
        }
        macro_rules! of {
            ($size:path) => {{
                let $video =
                    $crate::Composition::<{ side($size, 0) }, { side($size, 1) }>::new($project);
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
}

impl<const W: usize, const H: usize> Composition<W, H> {
    pub fn new(project: Arc<Project>) -> Self {
        Self { project }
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
        AudioMap::none()
    }

    fn render_frame<'a>(&'a self, frame: Frame, _: &FFramesContext<'a, '_>) -> Svgr<'a> {
        let index = frame.index as u32;
        let clips: Svgr<'a> = self
            .project
            .visible_at(index)
            .map(|clip| draw_clip(clip, index))
            .collect();
        svgr!(
            <svg xmlns="http://www.w3.org/2000/svg" viewBox={format!("0 0 {W} {H}")} width={W} height={H}>
                <rect width={W} height={H} fill={self.project.background.as_str()} />
                {clips}
            </svg>
        )
    }
}

fn draw_clip(clip: &Clip, frame: u32) -> Svgr<'_> {
    let [dx, dy] = clip.offset_at(frame);
    let content = draw_content(clip, frame);
    svgr!(
        <g id={format!("{CLIP_ID}{}", clip.id)} transform={Transform::translate(dx, dy)}
           opacity={clip.opacity_at(frame)}>
            {content}
        </g>
    )
}

fn draw_content(clip: &Clip, frame: u32) -> Svgr<'_> {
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
        } => svgr!(
            <text x={*x} y={*y} font-family={FONT} font-size={*size} font-weight="500"
                  fill={fill.as_str()} text-anchor="middle">
                {text.as_str()}
            </text>
        ),
        Content::FrameCounter { x, y, size, fill } => svgr!(
            <text x={*x} y={*y} font-family={FONT} font-size={*size} font-weight="500"
                  fill={fill.as_str()}>
                {format!("frame {frame}")}
            </text>
        ),
    }
}
