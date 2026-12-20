use std::path::Path;
use std::sync::Arc;

use emotion_project::{Files, Project};
use fframes::{Previewer, RenderOptions};
use fframes_skia_renderer::SkiaFrameRenderer;

use crate::composition::with_composition;
use crate::sources::Sources;
use crate::{Error, gpu};

/// Size of a poster against the composition: 192 x 108 pixels in 16:9.
const SCALE: f64 = 0.1;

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
    let media = sources.load_pictures(&project).provider(&project);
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

#[cfg(test)]
mod tests {
    use emotion_project::{Edit, Size};

    use super::*;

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
