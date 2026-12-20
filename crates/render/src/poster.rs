use std::path::Path;
use std::sync::Arc;

use emotion_project::Project;
use fframes::{Previewer, RenderOptions};
use fframes_skia_renderer::SkiaFrameRenderer;
use fframes_skia_renderer::metal::SkiaMetalCtx;

use crate::{Composition, Error, HEIGHT, WIDTH, media};

/// Size of a poster against the composition: 192 x 108 pixels.
const SCALE: f64 = 0.1;

/// Writes a small PNG that stands for the project in lists: the frame a quarter of the way in,
/// because the first one is often empty.
pub fn poster(project: Arc<Project>, output: &Path) -> Result<(), Error> {
    let media = media();
    let options = RenderOptions {
        media: Some(&media),
        override_fps: Some(project.fps as usize),
        scale_resolution: SCALE,
        ..Default::default()
    };
    let frame = project.duration as usize / 4;
    let video = Composition::<WIDTH, HEIGHT>::new(project);
    let gpu = SkiaMetalCtx::new(WIDTH, HEIGHT)?;
    let mut renderer = SkiaFrameRenderer::new(&gpu);
    Previewer::new(&video, &options)?
        .render(frame, &mut renderer)?
        .save_png(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_poster_is_a_small_png_with_a_picture_in_it() {
        let dir = std::env::temp_dir().join(format!("emotion-poster-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let size = |project: Project| {
            let path = dir.join("poster.png");
            poster(Arc::new(project), &path).unwrap();
            let png = std::fs::read(&path).unwrap();
            assert_eq!(&png[16..24], &[0, 0, 0, 192, 0, 0, 0, 108], "width, height");
            png.len()
        };
        // A picture compresses worse than a black frame.
        assert!(size(Project::demo()) > 4 * size(Project::new("empty")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
