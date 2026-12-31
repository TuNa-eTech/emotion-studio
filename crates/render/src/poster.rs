use std::collections::HashSet;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::Arc;

use emotion_project::{Files, Project};
use fframes::{Previewer, RenderOptions};
use fframes_skia_renderer::SkiaFrameRenderer;
use image::codecs::{jpeg::JpegEncoder, png::PngEncoder};
use image::{ExtendedColorType, ImageEncoder};

use crate::composition::with_composition;
use crate::sources::Sources;
use crate::{ClipBox, Error, FrameRender, preview_context};

/// Size of a poster against the composition: 192 x 108 pixels in 16:9.
const SCALE: f64 = 0.1;

/// Of a cover as a JPEG, out of 100. Text keeps clean edges.
const QUALITY: u8 = 92;

/// Pixels shown around a clip in a close-up.
const AROUND: f32 = 24.0;
/// The least a close-up shows, so that small things are not torn from their surroundings.
const LEAST: [f32; 2] = [320.0, 180.0];

/// Writes a small PNG that stands for the project in lists: its cover, or else the frame a quarter
/// of the way in, because the first one is often empty.
pub fn poster(project: Arc<Project>, files: &Arc<Files>, output: &Path) -> Result<(), Error> {
    match project.cover_frame() {
        Some(frame) => still(Arc::new(project.cover_scene()), files, frame, SCALE, output),
        None => {
            let frame = project.duration / 4;
            still(project, files, frame, SCALE, output)
        }
    }
}

/// Writes the cover in the size of the composition, as a PNG or else as a JPEG, by the ending of
/// `output`. Refuses if a file it shows is gone.
pub fn cover(project: &Project, files: &Arc<Files>, output: &Path) -> Result<(), Error> {
    let none = || Error::Custom("There is no cover".into());
    let frame = project.cover_frame().ok_or_else(none)?;
    let mut scene = project.cover_scene();
    let shown: HashSet<_> = scene.visible_at(frame).map(|c| c.id.clone()).collect();
    scene.clips.retain(|c| shown.contains(&c.id));
    let used: HashSet<_> = scene
        .clips
        .iter()
        .flat_map(|c| c.content.used_assets())
        .collect();
    scene.assets.retain(|a| used.contains(a.id.as_str()));
    if let Some(gone) = scene.assets.iter().find(|a| !files.asset(a).is_file()) {
        return Err(Error::MissingRequiredMedia(gone.name.clone()));
    }
    let picture = FrameRender::new()?.with_project(&Arc::new(scene), files, 1.0, |frames| {
        frames.render(frame, true)
    })?;
    write(&picture.bgra, [picture.width, picture.height], output)
        .map_err(|error| std::io::Error::other(error).into())
}

/// Where the clips are in a frame, in drawing order, in pixels of the composition.
pub fn boxes(
    project: &Arc<Project>,
    files: &Arc<Files>,
    frame: u32,
) -> Result<Vec<ClipBox>, Error> {
    FrameRender::new()?.with_project(project, files, 1.0, |frames| frames.boxes(frame))
}

/// The stage has no holes, so the picture has no use for its alpha.
fn write(bgra: &[u8], [width, height]: [u32; 2], output: &Path) -> image::ImageResult<()> {
    let rgb = |[b, g, r, _]: &[u8; 4]| [*r, *g, *b];
    let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(rgb).collect();
    let mut file = BufWriter::new(File::create(output)?);
    let color = ExtendedColorType::Rgb8;
    let png = output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    match png {
        true => PngEncoder::new(&mut file).write_image(&rgb, width, height, color)?,
        false => JpegEncoder::new_with_quality(&mut file, QUALITY)
            .write_image(&rgb, width, height, color)?,
    }
    Ok(file.flush()?)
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
    let scenes = sources.load_scenes(&project, scale)?;
    let media = sources.load_pictures(&project)?.provider(&project);
    let options = RenderOptions {
        media: Some(&media),
        override_fps: Some(project.fps as usize),
        scale_resolution: scale,
        ..Default::default()
    };
    let frame = frame.min(project.duration.saturating_sub(1)) as usize;
    let context = preview_context()?;
    let mut renderer = SkiaFrameRenderer::new(&context);
    with_composition!(project.clone(), &media, scenes.clone(), scale, video => Previewer::new(&video, &options)?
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
    use emotion_project::{Content, Edit, Size};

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
    fn a_picture_is_written_in_the_format_of_its_name() {
        let dir = tempfile::tempdir().unwrap();
        // Blue, green, red and opacity, as they come from the GPU.
        let bgra = [20, 90, 200, 255].repeat(32 * 16);
        for (name, png) in [("a.png", true), ("a.PNG", true), ("a.jpg", false)] {
            let path = dir.path().join(name);
            write(&bgra, [32, 16], &path).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(bytes.starts_with(b"\x89PNG"), png, "{name}");
            let shown = image::load_from_memory(&bytes).unwrap().to_rgb8();
            assert_eq!(shown.dimensions(), (32, 16));
            let pixel = shown.get_pixel(9, 9).0;
            let near = pixel.iter().zip([200u8, 90, 20]);
            assert!(near.clone().all(|(a, b)| a.abs_diff(b) < 4), "{pixel:?}");
        }
    }

    #[test]
    fn a_cover_is_as_large_as_the_video_and_becomes_the_poster() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cover.png");
        let files = Arc::default();
        let mut project = Project::demo();
        assert!(cover(&project, &files, &path).is_err());
        // One layer over all of the video, so that every pixel is known.
        let mut red = emotion_project::Cover::default();
        red.add(Content::Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
            radius: 0.0,
            fill: "#ff0000".into(),
        });
        project.apply(Edit::SetCover(Some(red.clone()))).unwrap();
        let is_red = |path: &Path, size: (u32, u32)| {
            let shown = image::open(path).unwrap().to_rgb8();
            assert_eq!(shown.dimensions(), size);
            assert_eq!(shown.get_pixel(size.0 / 2, size.1 / 2).0, [255, 0, 0]);
        };
        cover(&project, &files, &path).unwrap();
        is_red(&path, (1920, 1080));
        poster(Arc::new(project.clone()), &files, &path).unwrap();
        is_red(&path, (192, 108));

        project.assets.push(emotion_project::Asset {
            id: "logo".into(),
            name: "Logo.png".into(),
            file: "logo.png".into(),
            media: emotion_project::Media::Image {
                width: 10,
                height: 10,
            },
        });
        red.add(project.assets[0].content([1920, 1080]).unwrap());
        project.apply(Edit::SetCover(Some(red))).unwrap();
        assert!(matches!(
            cover(&project, &files, &path),
            Err(Error::MissingRequiredMedia(name)) if name == "Logo.png"
        ));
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
