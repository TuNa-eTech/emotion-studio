//! Read only a bounded video stream. Both pipes stay in memory. No source
//! metadata, file names or FFmpeg diagnostics are returned to the caller.
use super::{Result, Source};
use image::RgbImage;
use std::{
    io::Read,
    ops::Range,
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const BAD: &str = "Could not read video timestamps or pixels. Check the file and FFmpeg runtime.";
const HALT: &str = "Video analysis stopped or timed out.";
pub(super) const W: usize = 96;
pub(super) const H: usize = 54;
const FRAME: usize = W * H * 3;
const LIMIT: usize = 16_000_000;

pub(super) struct Decoder<'a> {
    binary: &'a Path,
    cancelled: &'a AtomicBool,
    start: Instant,
}
fn read(stream: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    stream
        .take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| BAD)?;
    if data.len() > limit {
        return Err("Video exceeds the local analysis limit.");
    }
    Ok(data)
}

impl<'a> Decoder<'a> {
    pub fn new(binary: &'a Path, cancelled: &'a AtomicBool) -> Self {
        Self {
            binary,
            cancelled,
            start: Instant::now(),
        }
    }

    pub fn active(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Acquire) || self.start.elapsed() > Duration::from_secs(120)
        {
            Err(HALT)
        } else {
            Ok(())
        }
    }

    fn fetch(&self, src: &Source, range: Range<u64>, scan: bool) -> Result<(Vec<u64>, Vec<u8>)> {
        self.active()?;
        src.check()?;
        if range.start < src.range.start || range.end > src.range.end || range.is_empty() {
            return Err("Choose a time inside the clip.");
        }
        // Keep presentation timestamps even on VFR input. Seek slightly early
        // for rounding at the demuxer, then trim exactly on the display clock.
        let seek = range.start.saturating_sub(100_000);
        let mut filter = format!(
            "settb=AVTB,trim=start_pts={}:end_pts={}",
            range.start, range.end
        );
        let (count, limit) = if scan {
            // Keep a denser tail to catch short closing cards.
            filter += &format!(
                ",select='isnan(prev_selected_t)+gte(t-prev_selected_t,0.24)+gte(pts,{})*gte(t-prev_selected_t,0.04)',scale={W}:{H}:flags=area",
                range.end.saturating_sub(300_000)
            );
            (1260, 1260 * FRAME)
        } else {
            // Automatic rotation is applied by FFmpeg before these filters.
            filter += ",scale='round(iw*if(gt(sar,0),sar,1))':ih,setsar=1";
            (1, LIMIT * 3 + 100)
        };
        let mut cmd = Command::new(self.binary);
        cmd.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .args([
                "-nostdin",
                "-v",
                "quiet",
                "-copyts",
                "-start_at_zero",
                "-ss",
                &format!("{seek}us"),
                "-t",
                &format!("{}us", range.end - seek + 100_000),
                "-protocol_whitelist",
                "file",
                "-format_whitelist",
                "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpegts,mpeg",
                "-max_pixels",
                &LIMIT.to_string(),
                "-threads",
                "2",
                "-i",
            ])
            .arg(&src.path)
            .args([
                "-map",
                "0:V:0",
                "-an",
                "-sn",
                "-dn",
                "-vf",
                &filter,
                "-frames:v",
                &count.to_string(),
                "-enc_time_base",
                "1:1000000",
                "-fps_mode",
                "passthrough",
                "-stats_mux_pre",
                "pipe:2",
                "-stats_mux_pre_fmt",
                "{pts}",
                "-pix_fmt",
                "rgb24",
                "-threads",
                "1",
            ]);
        if scan {
            cmd.args(["-f", "rawvideo"]);
        } else {
            cmd.args(["-c:v", "ppm", "-f", "image2pipe"]);
        }
        let mut child = cmd
            .arg("pipe:1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| "Install the FFmpeg media runtime.")?;
        let pixels = child.stdout.take().unwrap();
        let clock = child.stderr.take().unwrap();
        let (data, times) = thread::scope(|s| -> Result<_> {
            let data = s.spawn(|| read(pixels, limit));
            let times = s.spawn(|| read(clock, 32768));
            loop {
                match (self.active(), child.try_wait()) {
                    (Ok(()), Ok(Some(code))) if code.success() => break,
                    (Ok(()), Ok(None)) => thread::sleep(Duration::from_millis(10)),
                    (status, _) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        status?;
                        return Err(BAD);
                    }
                }
            }
            Ok((
                data.join().map_err(|_| BAD)??,
                times.join().map_err(|_| BAD)??,
            ))
        })?;
        src.check()?;
        self.active()?;
        let times = std::str::from_utf8(&times)
            .map_err(|_| BAD)?
            .lines()
            .map(|t| t.parse::<u64>().map_err(|_| BAD))
            .collect::<Result<Vec<_>>>()?;
        if times.is_empty()
            || times.iter().any(|t| !range.contains(t))
            || times.windows(2).any(|t| t[0] >= t[1])
        {
            return Err(BAD);
        }
        Ok((times, data))
    }

    pub fn scan(&self, src: &Source) -> Result<(Vec<u64>, Vec<u8>)> {
        let (times, data) = self.fetch(src, src.range.clone(), true)?;
        if data.len() != times.len() * FRAME {
            return Err(BAD);
        }
        Ok((times, data))
    }

    pub fn frame(&self, src: &Source, range: Range<u64>) -> Result<(u64, RgbImage)> {
        let (times, data) = self.fetch(src, range, false)?;
        let mut parts = data.splitn(4, |&b| b == b'\n');
        if parts.next() != Some(b"P6".as_slice()) {
            return Err(BAD);
        }
        let dims = std::str::from_utf8(parts.next().ok_or(BAD)?).map_err(|_| BAD)?;
        let (w, h) = dims.split_once(' ').ok_or(BAD)?;
        let w: u32 = w.parse().map_err(|_| BAD)?;
        let h: u32 = h.parse().map_err(|_| BAD)?;
        if parts.next() != Some(b"255".as_slice())
            || w == 0
            || h == 0
            || w.max(h) > 8192
            || times.len() != 1
        {
            return Err(BAD);
        }
        let rgb = RgbImage::from_raw(w, h, parts.next().ok_or(BAD)?.to_vec()).ok_or(BAD)?;
        Ok((times[0], rgb))
    }
}
