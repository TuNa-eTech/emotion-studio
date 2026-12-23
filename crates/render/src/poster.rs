use std::path::Path;
use std::sync::Arc;

use emotion_project::{Files, Project};
use fframes::{Previewer, RenderOptions};
use fframes_skia_renderer::SkiaFrameRenderer;

use crate::composition::with_composition;
use crate::sources::Sources;
use crate::{Error, FrameRender, gpu};

/// Size of a poster against the composition: 192 x 108 pixels in 16:9.
const SCALE: f64 = 0.1;

/// Pixels shown around a clip in a close-up.
const AROUND: f32 = 24.0;
/// The least a close-up shows, so that small things are not torn from their surroundings.
const LEAST: [f32; 2] = [320.0, 180.0];

/// Writes a small PNG that stands for the project in lists: the frame a quarter of the way in,
/// because the first one is often empty.
pub fn poster(project: Arc<Project>, files: &Arc<Files>, output: &Path) -> Result<(), Error> {
    let frame = project.duration / 4;
    still(project, files, frame, SCALE, output)
}

/// Writes one frame as a PNG, `scale` times the size of the composition.
pub fn still(
    project: Arc<Project>,
    files: &Arc<Files>,
    frame: u32,
    scale: f64,
    output: &Path,
) -> Result<(), Error> {
    let mut sources = Sources::new(files);
    let media = sources.load_pictures(&project)?.provider(&project);
    let options = RenderOptions {
        media: Some(&media),
        override_fps: Some(project.fps as usize),
        scale_resolution: scale,
        ..Default::default()
    };
    let frame = frame.min(project.duration.saturating_sub(1)) as usize;
    let gpu = gpu()?;
    let mut renderer = SkiaFrameRenderer::new(&gpu);
    with_composition!(project.clone(), &media, scale, video => Previewer::new(&video, &options)?
        .render(frame, &mut renderer)?
        .save_png(output))
}

/// Writes the part of a frame around a clip as a PNG, as large as in the video. Returns false if
/// the clip is not to be seen there.
pub fn close_up(
    project: &Arc<Project>,
    files: &Arc<Files>,
    frame: u32,
    clip: &str,
    output: &Path,
) -> Result<bool, Error> {
    let mut render = FrameRender::new()?;
    render.with_project(project, files, 1.0, |frames| {
        let boxes = frames.boxes(frame)?;
        let found = boxes.iter().find(|b| b.clip == clip);
        let picture = frames.render(frame, true)?;
        let size = [picture.width, picture.height];
        let Some([x, y, width, height]) = found.and_then(|b| part(b.rect, size)) else {
            return Ok(false);
        };
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for row in y..y + height {
            let start = ((row * picture.width + x) * 4) as usize;
            let line = &picture.bgra[start..start + (width * 4) as usize];
            pixels.extend(
                line.as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|[b, g, r, a]| [r, g, b, a]),
            );
        }
        image::save_buffer(output, &pixels, width, height, image::ColorType::Rgba8)
            .map_err(std::io::Error::other)?;
        Ok(true)
    })
}

/// The whole pixels of a frame to show for a rectangle: some space around it, and enough to tell
/// where it is. None if it is outside.
fn part(rect: [f32; 4], size: [u32; 2]) -> Option<[u32; 4]> {
    let axis = |axis: usize| {
        let (start, length, whole) = (rect[axis], rect[axis + 2], size[axis] as f32);
        if start >= whole || start + length <= 0.0 {
            return None;
        }
        let (from, to) = (
            start.max(0.0) - AROUND,
            (start + length).min(whole) + AROUND,
        );
        let more = (LEAST[axis] - (to - from)).max(0.0) / 2.0;
        let (from, to) = (from - more, to + more);
        // Moved back inside rather than cut off, so that it stays large enough.
        let length = (to - from).min(whole);
        let from = from.clamp(0.0, whole - length).floor();
        Some((
            from as u32,
            (length.ceil() as u32).min(size[axis] - from as u32),
        ))
    };
    let ((x, width), (y, height)) = (axis(0)?, axis(1)?);
    Some([x, y, width, height])
}

#[cfg(test)]
mod tests {
    use emotion_project::{Edit, Size};

    use super::*;

    #[test]
    fn a_close_up_shows_a_clip_and_what_is_around_it() {
        let frame = [1920, 1080];
        assert_eq!(
            part([400.0, 300.0, 1000.0, 200.0], frame),
            Some([376, 276, 1048, 248])
        );
        // Small ones get more, also in a corner.
        assert_eq!(
            part([900.0, 500.0, 20.0, 20.0], frame),
            Some([750, 420, 320, 180])
        );
        assert_eq!(
            part([1900.0, 0.0, 20.0, 20.0], frame),
            Some([1600, 0, 320, 180])
        );
        assert_eq!(
            part([-500.0, -500.0, 5000.0, 5000.0], frame),
            Some([0, 0, 1920, 1080])
        );
        assert_eq!(part([1930.0, 0.0, 20.0, 20.0], frame), None);
    }

    #[test]
    fn a_poster_is_a_small_png_with_a_picture_in_it() {
        let dir = std::env::temp_dir().join(format!("emotion-poster-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let size = |project: Project, width: u8, height: u8| {
            let path = dir.join("poster.png");
            poster(Arc::new(project), &Arc::default(), &path).unwrap();
            let png = std::fs::read(&path).unwrap();
            assert_eq!(&png[16..24], &[0, 0, 0, width, 0, 0, 0, height]);
            png.len()
        };
        // A picture compresses worse than a black frame.
        let empty = size(Project::new("empty"), 192, 108);
        assert!(size(Project::demo(), 192, 108) > 4 * empty);
        for (shape, width, height) in [
            (Size::Portrait, 108, 192),
            (Size::Square, 108, 108),
            (Size::Feed, 108, 136),
        ] {
            let mut project = Project::demo();
            project.apply(Edit::SetSize { size: shape }).unwrap();
            assert!(size(project, width, height) > 4 * empty);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
