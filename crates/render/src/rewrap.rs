//! Moves the streams of a video into a Matroska file, untouched. fframes counts time from zero, but
//! camera and broadcast files start later, and some old formats are slow to search.

use std::ffi::CString;
use std::path::Path;
use std::ptr;

use fframes::ffmpeg_sys_fframes as ff;

use crate::Error;
use crate::probe::Opened;

/// Containers whose videos are drawn a little early or late from the file itself.
const REWRAPPED: [&str; 10] = [
    "avi", "mpg", "mpeg", "vob", "mts", "m2ts", "ts", "wmv", "asf", "flv",
];

const NO_TIME: i64 = i64::MIN;
const END: i32 = -541_478_725;
const DAMAGED: i32 = -1_094_995_529;

pub fn needs_rewrap(extension: &str) -> bool {
    REWRAPPED.iter().any(|e| extension.eq_ignore_ascii_case(e))
}

/// The file being written, closed however the function ends.
struct Making(*mut ff::AVFormatContext);

impl Drop for Making {
    #[expect(unsafe_code, reason = "FFmpeg")]
    fn drop(&mut self) {
        // SAFETY: the context is from `avformat_alloc_output_context2`, which succeeded.
        unsafe {
            ff::avio_closep(&raw mut (*self.0).pb);
            ff::avformat_free_context(self.0);
        }
    }
}

struct Packet(*mut ff::AVPacket);

impl Drop for Packet {
    #[expect(unsafe_code, reason = "FFmpeg")]
    fn drop(&mut self) {
        // SAFETY: the packet is from `av_packet_alloc`, and freeing null does nothing.
        unsafe { ff::av_packet_free(&raw mut self.0) };
    }
}

/// Copies the picture and the sound of `from` to the new Matroska file `to`, so that the picture
/// starts at zero. Nothing is encoded again, and the same file gives the same copy every time.
#[expect(unsafe_code, reason = "fframes can only write what it has drawn")]
pub fn rewrap(from: &Path, to: &Path) -> Result<(), Error> {
    let failed = || Error::Custom("the video in this file can't be copied".into());
    let name = CString::new(to.as_os_str().as_encoded_bytes()).map_err(|_| failed())?;
    let done = |code: i32| if code < 0 { Err(failed()) } else { Ok(()) };
    let opened = Opened::open(from)?;
    let source = opened.context();
    // SAFETY: every pointer is checked or comes from a call that succeeded. Streams belong to their
    // contexts, which live until the end, and the packet is emptied before it is filled again.
    unsafe {
        (*source).flags |= ff::AVFMT_FLAG_GENPTS;
        let picture = opened.picture();
        let sound = opened.sound();
        let first = picture.or(sound).ok_or_else(failed)?;
        let zero = match (*first).start_time {
            NO_TIME => 0,
            time => time,
        };

        let mut context = ptr::null_mut();
        done(ff::avformat_alloc_output_context2(
            &raw mut context,
            ptr::null(),
            c"matroska".as_ptr(),
            name.as_ptr(),
        ))?;
        let making = Making(context);
        // Without the time and a random number, which would change its fingerprint.
        (*context).flags |= ff::AVFMT_FLAG_BITEXACT;
        // The stream it comes from and goes to, and the last time written.
        let mut streams = Vec::new();
        for stream in [picture, sound].into_iter().flatten() {
            let new = ff::avformat_new_stream(context, ptr::null());
            if new.is_null() {
                return Err(failed());
            }
            done(ff::avcodec_parameters_copy(
                (*new).codecpar,
                (*stream).codecpar,
            ))?;
            // The tag of one container means nothing in another.
            (*(*new).codecpar).codec_tag = 0;
            (*new).time_base = (*stream).time_base;
            (*new).avg_frame_rate = (*stream).avg_frame_rate;
            (*new).sample_aspect_ratio = (*stream).sample_aspect_ratio;
            streams.push((stream, new, NO_TIME));
        }
        done(ff::avio_open(
            &raw mut (*context).pb,
            name.as_ptr(),
            ff::AVIO_FLAG_WRITE,
        ))?;
        done(ff::avformat_write_header(context, ptr::null_mut()))?;

        let packet = Packet(ff::av_packet_alloc());
        let packet = packet.0;
        if packet.is_null() {
            return Err(failed());
        }
        let mut copied = false;
        loop {
            match ff::av_read_frame(source, packet) {
                0.. => {}
                // A recording that was cut off is good up to there.
                END | DAMAGED => break,
                // Anything else, such as a card pulled out, must not pass for the whole video.
                _ => return Err(failed()),
            }
            let from = (*packet).stream_index;
            let found = streams.iter_mut().find(|(s, ..)| (**s).index == from);
            let Some((stream, new, last)) = found else {
                ff::av_packet_unref(packet);
                continue;
            };
            let base = (**stream).time_base;
            let shift = ff::av_rescale_q(zero, (*first).time_base, base);
            for time in [&raw mut (*packet).pts, &raw mut (*packet).dts] {
                if *time != NO_TIME {
                    *time -= shift;
                }
            }
            if (*packet).pts == NO_TIME {
                (*packet).pts = (*packet).dts.max(*last);
            }
            // Sound from before the first picture, which nothing would show.
            if (*packet).pts < 0 {
                ff::av_packet_unref(packet);
                continue;
            }
            // Joined recordings can jump back, which no file may do.
            if (*packet).dts != NO_TIME {
                (*packet).dts = (*packet).dts.max(*last);
                (*packet).pts = (*packet).pts.max((*packet).dts);
                *last = (*packet).dts;
            }
            ff::av_packet_rescale_ts(packet, base, (**new).time_base);
            (*packet).stream_index = (**new).index;
            (*packet).pos = -1;
            // It takes what the packet holds, and leaves it empty.
            done(ff::av_interleaved_write_frame(making.0, packet))?;
            copied = true;
        }
        done(ff::av_write_trailer(context))?;
        done(ff::avio_closep(&raw mut (*context).pb))?;
        if copied { Ok(()) } else { Err(failed()) }
    }
}
