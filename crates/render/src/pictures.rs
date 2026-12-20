use std::sync::Arc;

use emotion_project::{Clip, Project, Track};
use fframes::{Previewer, RenderOptions};
use fframes_skia_renderer::SkiaFrameRenderer;
use fframes_skia_renderer::metal::SkiaMetalCtx;

use crate::{Composition, Error, HEIGHT, WIDTH, media};

/// Size of a picture against the composition: 128 x 72 pixels.
const SCALE: f64 = 1.0 / 15.0;

/// A small picture, as packed RGBA in sRGB.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// What [`clip_pictures`] draws of a clip: two clips with equal looks get equal pictures.
pub fn look(clip: &Clip, background: &str) -> String {
    let middle = clip.offset_at(clip.start + clip.duration / 2);
    format!("{background} {middle:?} {:?}", clip.content)
}

/// Draws each clip alone on `background`, as it is in its middle and without its fades.
pub fn clip_pictures(background: &str, clips: &[Clip]) -> Result<Vec<Picture>, Error> {
    if clips.is_empty() {
        return Ok(Vec::new());
    }
    // One project with a clip on every frame, because preparing a project costs more than a frame.
    let track = Track {
        id: "all".into(),
        ..Track::default()
    };
    let shown = clips.iter().zip(0..).map(|(clip, frame)| Clip {
        id: format!("clip-{frame}"),
        track: track.id.clone(),
        start: frame,
        duration: 1,
        motion: [clip.offset_at(clip.start + clip.duration / 2); 2],
        fade: [0, 0],
        ..clip.clone()
    });
    let project = Project {
        background: background.into(),
        duration: clips.len() as u32,
        clips: shown.collect(),
        tracks: vec![track.clone()],
        ..Project::new("pictures")
    };

    let media = media();
    let options = RenderOptions {
        media: Some(&media),
        override_fps: Some(project.fps as usize),
        scale_resolution: SCALE,
        ..Default::default()
    };
    let video = Composition::<WIDTH, HEIGHT>::new(Arc::new(project));
    let gpu = SkiaMetalCtx::new(WIDTH, HEIGHT)?;
    let mut renderer = SkiaFrameRenderer::new(&gpu);
    let mut previewer = Previewer::new(&video, &options)?;
    (0..clips.len())
        .map(|frame| {
            let picture = previewer.render(frame, &mut renderer)?;
            Ok(Picture {
                width: picture.width,
                height: picture.height,
                rgba: picture.pixels,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_clip_gets_its_own_picture() {
        let project = Project::demo();
        let clips: Vec<Clip> = project
            .clips
            .iter()
            .filter(|c| ["glow", "title", "subtitle"].contains(&c.id.as_str()))
            .cloned()
            .collect();
        let pictures = clip_pictures(&project.background, &clips).unwrap();
        assert_eq!(pictures.len(), 3);
        for picture in &pictures {
            assert_eq!((picture.width, picture.height), (128, 72));
            assert_eq!(picture.rgba.len(), 128 * 72 * 4);
            let first = &picture.rgba[..4];
            assert!(picture.rgba.chunks(4).any(|p| p != first), "not blank");
        }
        assert!(pictures[0].rgba != pictures[1].rgba);
        assert!(pictures[1].rgba != pictures[2].rgba);
    }
}
