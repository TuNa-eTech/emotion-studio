//! What a media file holds, read by the same libraries that draw and play it.

use std::ffi::CString;
use std::path::Path;
use std::ptr;

use fframes::ffmpeg_sys_fframes as ff;
use image::{DynamicImage, ImageDecoder, ImageReader};

use crate::Error;

/// The longest side a picture keeps in memory, enough for a 4K export.
const LARGEST: u32 = 3840;

/// What [`probe`] found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Probe {
    Image {
        size: [u32; 2],
    },
    Video {
        /// Of the upright picture.
        size: [u32; 2],
        /// Degrees to turn the stored picture clockwise: 0, 90, 180 or 270.
        turn: u32,
        seconds: f64,
        sound: bool,
    },
    Audio {
        seconds: f64,
    },
}

/// Reads what kind of file this is. Pictures go by their extension, because the video library
/// opens them as well.
pub fn probe(path: &Path) -> Result<Probe, Error> {
    if !path.is_file() {
        return Err(std::io::Error::from(std::io::ErrorKind::NotFound).into());
    }
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if is_picture(extension) {
        let picture = read_picture(path)?;
        return Ok(Probe::Image {
            size: [picture.width(), picture.height()],
        });
    }
    probe_streams(path)
}

pub fn is_picture(extension: &str) -> bool {
    let known = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff"];
    known.iter().any(|e| extension.eq_ignore_ascii_case(e))
}

/// Decodes a picture, upright and no larger than the video needs.
pub(crate) fn read_picture(path: &Path) -> Result<DynamicImage, Error> {
    let broken = |e: image::ImageError| Error::Custom(e.to_string());
    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut decoder = reader.into_decoder().map_err(broken)?;
    let turn = decoder.orientation().map_err(broken)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(broken)?;
    picture.apply_orientation(turn);
    if picture.width().max(picture.height()) > LARGEST {
        let smooth = image::imageops::FilterType::Triangle;
        picture = picture.resize(LARGEST, LARGEST, smooth);
    }
    Ok(picture)
}

/// A media file being read. Closes it however the function ends.
pub(crate) struct Opened(*mut ff::AVFormatContext);

#[expect(unsafe_code, reason = "FFmpeg")]
impl Opened {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let name = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|_| unreadable())?;
        let mut context = ptr::null_mut();
        // SAFETY: the name ends with a zero, and the context is only used if opening succeeded.
        unsafe {
            if ff::avformat_open_input(
                &raw mut context,
                name.as_ptr(),
                ptr::null(),
                ptr::null_mut(),
            ) < 0
            {
                return Err(unreadable());
            }
            let opened = Self(context);
            if ff::avformat_find_stream_info(context, ptr::null_mut()) < 0 {
                return Err(unreadable());
            }
            Ok(opened)
        }
    }

    pub fn context(&self) -> *mut ff::AVFormatContext {
        self.0
    }

    fn best(&self, kind: ff::AVMediaType) -> Option<*mut ff::AVStream> {
        // SAFETY: the index is one of the streams of the context, which is open.
        unsafe {
            let index = ff::av_find_best_stream(self.0, kind, -1, -1, ptr::null_mut(), 0);
            let index = usize::try_from(index).ok()?;
            Some(*(*self.0).streams.add(index))
        }
    }

    pub fn sound(&self) -> Option<*mut ff::AVStream> {
        self.best(ff::AVMediaType::AVMEDIA_TYPE_AUDIO)
    }

    /// The cover of a song is a video stream too, but not this one.
    pub fn picture(&self) -> Option<*mut ff::AVStream> {
        // SAFETY: the stream belongs to the context, which is open.
        self.best(ff::AVMediaType::AVMEDIA_TYPE_VIDEO)
            .filter(|s| unsafe { (**s).disposition } & ff::AV_DISPOSITION_ATTACHED_PIC == 0)
    }
}

fn unreadable() -> Error {
    Error::Custom("this file has no video or audio that can be read".into())
}

impl Drop for Opened {
    #[expect(unsafe_code, reason = "FFmpeg")]
    fn drop(&mut self) {
        // SAFETY: the pointer is from `avformat_open_input`, which succeeded.
        unsafe { ff::avformat_close_input(&raw mut self.0) };
    }
}

#[expect(
    unsafe_code,
    reason = "fframes does not say how long a file is, how it is turned or whether it has sound"
)]
fn probe_streams(path: &Path) -> Result<Probe, Error> {
    let opened = Opened::open(path)?;
    let context = opened.context();
    // SAFETY: every pointer is checked or comes from a call that succeeded, and they are all
    // owned by the context, which `Opened` keeps until the end.
    unsafe {
        let seconds = |stream: *mut ff::AVStream| {
            let base = (*stream).time_base;
            let own = (*stream).duration as f64 * f64::from(base.num) / f64::from(base.den.max(1));
            let all = (*context).duration as f64 / f64::from(ff::AV_TIME_BASE);
            // Files without a length have a large negative number there.
            let found = [own, all].into_iter().find(|s| s.is_finite() && *s > 0.0);
            found.ok_or_else(|| Error::Custom("the file does not say how long it is".into()))
        };
        let sound = opened.sound();
        let Some(video) = opened.picture() else {
            let sound = sound.ok_or_else(unreadable)?;
            return Ok(Probe::Audio {
                seconds: seconds(sound)?,
            });
        };
        let parameters = (*video).codecpar;
        let turn = turn_of(parameters);
        let ratio = ff::av_guess_sample_aspect_ratio(context, video, ptr::null_mut());
        let stretch = match (ratio.num, ratio.den) {
            (num, den) if num > 0 && den > 0 => f64::from(num) / f64::from(den),
            _ => 1.0,
        };
        let width = (f64::from((*parameters).width) * stretch).round() as u32;
        let height = (*parameters).height.max(0) as u32;
        if width == 0 || height == 0 {
            return Err(unreadable());
        }
        Ok(Probe::Video {
            size: match turn % 180 {
                0 => [width, height],
                _ => [height, width],
            },
            turn,
            seconds: seconds(video)?,
            sound: sound.is_some(),
        })
    }
}

/// How far a player turns the picture clockwise.
///
/// # Safety
/// `parameters` must be those of a stream in an open context.
#[expect(unsafe_code, reason = "FFmpeg")]
unsafe fn turn_of(parameters: *const ff::AVCodecParameters) -> u32 {
    // SAFETY: the side data belongs to the parameters, and a display matrix has nine numbers.
    unsafe {
        let data = ff::av_packet_side_data_get(
            (*parameters).coded_side_data,
            (*parameters).nb_coded_side_data,
            ff::AVPacketSideDataType::AV_PKT_DATA_DISPLAYMATRIX,
        );
        if data.is_null() || (*data).size < 36 {
            return 0;
        }
        let at = |i: usize| f64::from((*data).data.cast::<i32>().add(i).read_unaligned());
        let degrees = at(1).atan2(at(0)).to_degrees().round() as i32;
        // Other angles than quarter turns are not a thing cameras write.
        ((degrees.rem_euclid(360) + 45) / 90 % 4 * 90) as u32
    }
}
