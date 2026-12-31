//! A captured original and a half-open interval. Times in this module are µs.
use super::Result;
use emotion_project::{Asset, Content, Files, Media, Project};
use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
    time::SystemTime,
};

const MISSING: &str = "Choose an available local video.";
const STALE: &str = "Source changed. Select the video and review the samples again.";

#[derive(PartialEq)]
struct Stamp {
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

fn stamp(path: &Path) -> Result<Stamp> {
    let m = fs::symlink_metadata(path).map_err(|_| MISSING)?;
    if !m.is_file() || m.len() == 0 {
        return Err(MISSING);
    }
    Ok(Stamp {
        len: m.len(),
        modified: m.modified().map_err(|_| MISSING)?,
        #[cfg(unix)]
        identity: {
            use std::os::unix::fs::MetadataExt;
            (m.dev(), m.ino(), m.ctime(), m.ctime_nsec())
        },
    })
}

pub struct Source {
    pub(super) path: PathBuf,
    signature: Stamp,
    pub(super) range: Range<u64>,
    timeline: Option<(u32, u32, u32)>,
}

fn micros(frame: u32, fps: u32) -> Result<u64> {
    if !(1..=1000).contains(&fps) {
        return Err("Invalid project frame rate.");
    }
    // FFmpeg settb=AVTB rounds timestamps to the nearest microsecond.
    // Both trim boundaries must use the very same clock.
    let fps = u64::from(fps);
    Ok((u64::from(frame) * 1_000_000 + fps / 2) / fps)
}

fn original(files: &Files, asset: &Asset) -> Result<PathBuf> {
    if files.assets.is_symlink() {
        return Err(MISSING);
    }
    let root = files.assets.canonicalize().map_err(|_| MISSING)?;
    if !matches!(asset.media, Media::Video { .. })
        || Path::new(&asset.file).file_name() != Some(asset.file.as_ref())
        || asset.file.contains(['/', '\\'])
    {
        return Err(MISSING);
    }
    let file = root.join(&asset.file);
    stamp(&file)?;
    Ok(file)
}

impl Source {
    /// Duration from the host's probe, not a limit for silently truncating long videos.
    pub fn file(file: &Path, duration_ms: u64) -> Result<Self> {
        let path = file.canonicalize().map_err(|_| MISSING)?;
        let end = duration_ms
            .checked_mul(1000)
            .filter(|&t| t > 0 && t < i64::MAX as u64)
            .ok_or(MISSING)?;
        Ok(Self {
            signature: stamp(&path)?,
            path,
            range: 0..end,
            timeline: None,
        })
    }

    pub fn media(files: &Files, asset: &Asset, fps: u32) -> Result<Self> {
        let path = original(files, asset)?;
        let end = micros(asset.media.frames().ok_or(MISSING)?, fps)?;
        Ok(Self {
            signature: stamp(&path)?,
            path,
            range: 0..end,
            timeline: None,
        })
    }

    pub fn clip(files: &Files, project: &Project, id: &str) -> Result<Self> {
        let clip = project.clip(id).ok_or(MISSING)?;
        let Content::Video { asset, from, .. } = &clip.content else {
            return Err(MISSING);
        };
        let mut source = Self::media(files, project.asset(asset).ok_or(MISSING)?, project.fps)?;
        let end = from.checked_add(clip.duration).ok_or(MISSING)?;
        source.range = micros(*from, project.fps)?..micros(end, project.fps)?.min(source.range.end);
        source.timeline = Some((clip.start, *from, project.fps));
        Ok(source)
    }

    /// Source milliseconds. A narrower request can never expand a captured trim.
    pub fn within(mut self, ms: Range<u64>) -> Result<Self> {
        let start = ms.start.saturating_mul(1000);
        let end = ms.end.saturating_mul(1000);
        if start >= end || start < self.range.start || end > self.range.end {
            return Err("Select a range inside the captured source.");
        }
        self.range = start..end;
        Ok(self)
    }

    pub fn check(&self) -> Result<()> {
        if self.path.canonicalize().ok().as_ref() != Some(&self.path)
            || stamp(&self.path).map_err(|_| STALE)? != self.signature
        {
            return Err(STALE);
        }
        Ok(())
    }

    pub(super) fn timeline_frame(&self, pts: u64) -> Option<u32> {
        let (start, from, fps) = self.timeline?;
        // Recover a project frame rounded down by at most half a microsecond.
        let ticks = pts
            .checked_mul(fps.into())?
            .checked_add(u64::from(fps) / 2)?;
        let frame = u32::try_from(ticks / 1_000_000).ok()?;
        start.checked_add(frame.checked_sub(from)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundaries_match_ffmpeg_microsecond_rounding() {
        for (fps, pts) in [
            (30, [33_333, 66_667, 100_000, 133_333]),
            (60, [16_667, 33_333, 50_000, 66_667]),
        ] {
            let mut source = Source::file(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("examples/brand_video/cases/1.mp4")
                    .as_path(),
                3000,
            )
            .unwrap();
            source.range = micros(1, fps).unwrap()..micros(4, fps).unwrap();
            source.timeline = Some((73, 1, fps));
            assert_eq!(source.range, pts[0]..pts[3]);
            for (i, t) in pts[..3].iter().enumerate() {
                assert_eq!(source.timeline_frame(*t), Some(73 + i as u32));
            }
            assert!(!source.range.contains(&pts[3]));
        }
    }
}
