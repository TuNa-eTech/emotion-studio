use std::sync::Arc;

use emotion_project::{Asset, Clip, Files, Project, Scenes, Size, Track};
use fframes::{Previewer, RenderOptions};
use fframes_skia_renderer::SkiaFrameRenderer;

use crate::composition::{Lightened, with_composition};
use crate::sources::Sources;
use crate::{Error, preview_context};

/// A small picture, as packed RGBA in sRGB.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// What [`clip_pictures`] draws of a clip: two clips with equal looks get equal pictures.
pub fn look(clip: &Clip, size: Size, background: &str) -> String {
    let middle = clip.offset_at(clip.start + clip.duration / 2);
    let mut content = clip.content.clone();
    content.set_volume(1.0);
    if clip.content.volume().is_some() {
        content.set_from(clip.content.from() + clip.duration / 2);
    }
    let duration = clip.content.scene().map(|_| clip.duration);
    format!("{size:?} {background} {middle:?} {content:?} {duration:?}")
}

/// Draws each clip alone on `background`, as it is in its middle and without its fades. `height`
/// is in pixels, and the width follows the aspect ratio.
pub fn clip_pictures(
    size: Size,
    background: &str,
    height: u32,
    clips: &[Clip],
    assets: &[Asset],
    files: &Arc<Files>,
) -> Result<Vec<Picture>, Error> {
    let scenes = Scenes::new();
    timeline_pictures(size, background, height, clips, assets, files, 30, &scenes)
}

#[allow(clippy::too_many_arguments)]
/// Timeline samples already use project frame numbers. Jump through light copies where available.
pub fn timeline_pictures(
    size: Size,
    background: &str,
    height: u32,
    clips: &[Clip],
    assets: &[Asset],
    files: &Arc<Files>,
    fps: u32,
    scenes: &Scenes,
) -> Result<Vec<Picture>, Error> {
    if clips.is_empty() {
        return Ok(Vec::new());
    }
    // One project with a clip on every frame, because preparing a project costs more than a frame.
    let track = Track {
        id: "all".into(),
        ..Track::default()
    };
    let mut end = 0_u32;
    let mut frames = Vec::new();
    let mut shown = Vec::new();
    for (clip, n) in clips.iter().zip(0..) {
        let middle = clip.duration / 2;
        let mut one = Clip {
            id: format!("clip-{n}"),
            track: track.id.clone(),
            start: end,
            duration: 1,
            motion: [clip.offset_at(clip.start + middle); 2],
            fade: [0, 0],
            ..clip.clone()
        };
        if clip.content.scene().is_some() {
            // A scene knows how long it is and can look different in its middle and at its end.
            one.duration = clip.duration;
            frames.push((end + middle) as usize);
        } else {
            one.content.set_from(clip.content.from() + middle);
            frames.push(end as usize);
        }
        end = end.saturating_add(one.duration);
        shown.push(one);
    }
    let project = Arc::new(Project {
        size,
        fps,
        background: background.into(),
        duration: end,
        clips: shown,
        scenes: scenes.clone(),
        tracks: vec![track.clone()],
        assets: assets.to_vec(),
        ..Project::new("pictures")
    });

    let scale = f64::from(height) / f64::from(size.pixels()[1]);
    let mut sources = Sources::live(files);
    let scenes = sources.load_scenes(&project, scale)?;
    let media = sources.load_pictures(&project)?.provider(&project);
    let options = RenderOptions {
        media: Some(&media),
        override_fps: Some(project.fps as usize),
        scale_resolution: scale,
        ..Default::default()
    };
    let context = preview_context()?;
    let mut renderer = SkiaFrameRenderer::new(&context);
    with_composition!(project.clone(), &media, scenes.clone(), scale, video => {
        video.set_light(true);
        let mut previewer = Previewer::new(&video, &options)?;
        frames
            .into_iter()
            .map(|frame| {
                let picture = previewer.render(frame, &mut renderer)?;
                Ok(Picture {
                    width: picture.width,
                    height: picture.height,
                    rgba: picture.pixels,
                })
            })
            .collect()
    })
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
        let pictures = clip_pictures(
            project.size,
            &project.background,
            72,
            &clips,
            &[],
            &Arc::default(),
        )
        .unwrap();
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

    /// Letters a font does not have all look like the same empty box.
    #[test]
    fn vietnamese_letters_are_drawn() {
        let title = Project::demo().clip("title").unwrap().clone();
        let letters = ["ệ", "ộ", "ữ", "ằ", "ỷ", "Đ"].map(|letter| {
            let mut clip = title.clone();
            clip.content.set_text(letter);
            clip.content.set_font_size(900.0);
            clip
        });
        let pictures =
            clip_pictures(Size::Landscape, "#000", 72, &letters, &[], &Arc::default()).unwrap();
        for (i, a) in pictures.iter().enumerate() {
            for b in &pictures[i + 1..] {
                assert!(a.rgba != b.rgba);
            }
        }
    }
}
