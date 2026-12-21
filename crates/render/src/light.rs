//! Small copies of videos for the preview. Every frame is a keyframe, so the preview can jump
//! anywhere, and there is one for each frame of the project, so it shows what the export does.

use std::path::Path;
use std::sync::Arc;

use emotion_project::{Asset, Files, Media};
use fframes::media::VideoMedia;
use fframes::{
    AudioMap, Clip, Duration, DynamicMediaProvider, FFramesContext, Frame, Svgr, Video, svgr,
};

use crate::Error;
use crate::composition::turned;
use crate::export::{Output, Progress, write};

/// The long and the short side. A video of another shape is squeezed into them, and stretched
/// again when it is drawn.
const LONG: usize = 960;
const SHORT: usize = 540;

/// Plenty for this size, because a copy is only looked at for a moment at a time.
const BITRATE: i64 = 12_000_000;

/// Only the decoder of a part reads the file, so short parts would open it again and again.
const PART: usize = 150;

const NAME: &str = "video";

struct Light<const W: usize, const H: usize> {
    frames: u32,
    turn: u32,
}

impl<const W: usize, const H: usize> Video for Light<W, H> {
    const FPS: usize = 30;
    const WIDTH: usize = W;
    const HEIGHT: usize = H;

    fn duration(&self) -> Duration<'_> {
        Duration::Frames(self.frames as usize)
    }

    fn audio(&self) -> AudioMap<'_> {
        AudioMap::none()
    }

    fn render_frame<'a>(&'a self, frame: Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        let size = [0.0, 0.0, W as f32, H as f32];
        let picture = Clip::new(NAME, 0.0..).frame(&frame, ctx);
        let picture = picture.and_then(|p| turned(&*p, size, self.turn, 1.0));
        svgr!(
            <svg xmlns="http://www.w3.org/2000/svg" viewBox={format!("0 0 {W} {H}")} width={W} height={H}>
                {picture}
            </svg>
        )
    }
}

/// Makes the light copy of a video asset. Blocks until it is done. A copy that fails or is
/// cancelled leaves nothing.
pub fn make_light(
    asset: &Asset,
    files: &Files,
    fps: u32,
    progress: &Arc<Progress>,
) -> Result<(), Error> {
    let Media::Video {
        width,
        height,
        turn,
        frames,
        ..
    } = asset.media
    else {
        return Err(Error::Internal("only videos have a light copy".into()));
    };
    let path = files.asset(asset);
    if !path.is_file() {
        return Err(Error::MissingRequiredMedia(asset.name.clone()));
    }
    let metadata = None;
    let media = DynamicMediaProvider::default().with_video(NAME, VideoMedia { metadata, path });
    let frames = frames.max(1);
    files
        .ensure_cache()
        .map_err(|e| Error::Internal(format!("Cannot create proxy cache: {e}")))?;
    let to: &Path = &files.light(asset);
    if width >= height {
        let video = Light::<LONG, SHORT> { frames, turn };
        write(&video, &media, output(fps, [LONG, SHORT]), to, progress)
    } else {
        let video = Light::<SHORT, LONG> { frames, turn };
        write(&video, &media, output(fps, [SHORT, LONG]), to, progress)
    }
}

fn output(fps: u32, size: [usize; 2]) -> Output {
    Output {
        fps,
        size,
        scale: 1.0,
        bitrate: BITRATE,
        keyframes: 1,
        part: Some(PART),
        range: None,
    }
}
