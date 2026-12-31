//! Source measurements on the harness thread. Decode incrementally on a cache miss:
//! preloading two hours of stereo samples would take several GiB.
use crate::dna::video;
use emotion_project::{Media, Project};
use emotion_render::{PEAKS, RATE};
const HZ: f64 = PEAKS as f64;
use serde::Deserialize;
use serde_json::Value;
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum What {
    Pauses,
    Loudness,
    Cuts,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    id: String,
    what: Vec<What>,
    from: Option<f64>,
    to: Option<f64>,
    min_pause: Option<f64>,
    threshold_db: Option<f64>,
}

fn decode(
    bin: &Path,
    path: &Path,
    range: Option<(f64, f64)>,
    stop: &impl Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let mut command = Command::new(bin);
    command.env_clear().args([
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file,pipe",
        "-format_whitelist",
        "wav,flac,mp3,ogg,aac,aiff,caf,mov,matroska,webm,avi,mpegts,mpeg,mp4,m4a,3gp,3g2,mj2",
    ]);
    if let Some((start, _)) = range {
        command.arg("-ss").arg(start.to_string());
    }
    command.arg("-i").arg(path);
    if let Some((start, end)) = range {
        command.args([
            "-t",
            &(end - start).to_string(),
            "-map",
            "0:v:0",
            "-vf",
            "fps=4,scale=32:18:flags=area",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ]);
    } else {
        command.args([
            "-map",
            "0:a:0",
            "-ar",
            &RATE.to_string(),
            "-ac",
            "2",
            "-f",
            "f32le",
        ]);
    }
    let mut child = command
        .arg("pipe:1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Cannot start media runtime.")?;
    let mut stream = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut data = Vec::new();
        if range.is_some() {
            let _ = stream.take(128 << 20).read_to_end(&mut data);
        } else {
            let mut buf = [0; (RATE / PEAKS) as usize * 8];
            while data.len() < 16_000_000 {
                let mut n = 0;
                while n < buf.len() {
                    match stream.read(&mut buf[n..]) {
                        Ok(0) | Err(_) => break,
                        Ok(k) => n += k,
                    }
                }
                if n == 0 {
                    break;
                }
                data.push(emotion_render::peak(
                    buf[..n]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| f32::from_le_bytes(*b)),
                ));
            }
        }
        data
    });
    loop {
        if stop() || reader.is_finished() {
            let _ = child.kill();
            break;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(_) => {
                let _ = child.kill();
                break;
            }
        }
    }
    let _ = child.wait();
    reader.join().map_err(|_| "Cannot decode media.".into())
}

pub(crate) fn measure(
    folder: &Path,
    p: &Project,
    args: &Value,
    bin: Option<&Path>,
    cancel: impl Fn() -> bool,
) -> Result<String, String> {
    let deadline = Instant::now() + Duration::from_secs(60);
    let stop = || cancel() || Instant::now() >= deadline;
    if cancel() {
        return Err("Stopped.".into());
    }
    let q: Query =
        serde_json::from_value(args.clone()).map_err(|_| "Invalid analysis arguments.")?;
    let clip = p.clip(&q.id);
    let asset = p
        .asset(
            clip.map_or(Some(q.id.as_str()), |c| c.content.asset())
                .ok_or("Clip has no source file.")?,
        )
        .ok_or("Unknown asset or clip.")?;
    let root = folder.canonicalize().map_err(|_| "Project is missing.")?;
    let files = crate::tools::files(&root);
    let local = |path: std::path::PathBuf| {
        path.canonicalize()
            .ok()
            .filter(|f| f.starts_with(&root) && f.is_file())
    };
    let path = local(files.asset(asset)).ok_or("Source file is missing or outside the project.")?;
    let fps = f64::from(p.fps);
    let length = f64::from(
        asset
            .media
            .frames()
            .ok_or("A picture, font or document has no length.")?,
    ) / fps;
    let trim = clip.map_or(0., |c| f64::from(c.content.from()) / fps);
    let start = q.from.unwrap_or(0.).max(trim);
    let end =
        q.to.unwrap_or(length)
            .min(length)
            .min(clip.map_or(length, |c| trim + f64::from(c.duration) / fps));
    let min = q.min_pause.unwrap_or(0.4);
    let db = q.threshold_db.unwrap_or(-30.);
    if start >= end || min <= 0. || db > 0. || q.what.is_empty() {
        return Err("Check the file range, measurements and pause settings.".into());
    }
    let time = |s: f64| match clip {
        Some(c) => format!(
            "{s:.3}s/f{}",
            c.start.saturating_add(((s - trim) * fps).round() as u32)
        ),
        None => format!("{s:.3}s"),
    };
    let external = crate::models::runtime::external("ffmpeg");
    let runtime = || {
        bin.or(external.as_deref())
            .ok_or("Install the media runtime in Settings.")
    };
    let mut lines = vec![format!("File {}–{}", time(start), time(end))];
    let mut count = 0;
    let mut entry = |lines: &mut Vec<String>, s: String| {
        count += 1;
        if count <= 200 {
            lines.push(s)
        }
    };
    if q.what.contains(&What::Loudness) || q.what.contains(&What::Pauses) {
        if !asset.media.has_sound() {
            lines.push("This file has no sound.".into())
        } else {
            let peaks = match local(files.peaks(asset))
                .filter(|f| {
                    f.metadata()
                        .is_ok_and(|m| m.len() > 0 && m.len() <= 16_000_000)
                })
                .and_then(|f| std::fs::read(f).ok())
            {
                Some(v) => v,
                None => decode(runtime()?, &path, None, &stop)?,
            };
            let lo = (start * HZ).floor() as usize;
            let hi = ((end * HZ).ceil() as usize).min(peaks.len());
            let part = peaks.get(lo..hi).unwrap_or_default();
            let seconds = |i: usize| (((lo + i) as f64) / HZ).clamp(start, end);
            let at = |i: usize| time(seconds(i));
            if part.is_empty() {
                lines.push("No audio decoded in range.".into())
            } else {
                if hi < (end * HZ).floor() as usize {
                    lines.push(format!("Audio ends at {}.", at(part.len())))
                }
                if q.what.contains(&What::Loudness) {
                    let level = |v: u8| format!("{:.1} dB", 20. * (f64::from(v) / 255.).log10());
                    let peak = *part.iter().max().unwrap();
                    entry(
                        &mut lines,
                        format!(
                            "Loudest {} {}",
                            at(part.iter().position(|&v| v == peak).unwrap()),
                            level(peak)
                        ),
                    );
                    let step = part.len().div_ceil(60);
                    for (i, chunk) in part.chunks(step).enumerate() {
                        entry(
                            &mut lines,
                            format!("{} {}", at(i * step), level(*chunk.iter().max().unwrap())),
                        )
                    }
                }
                if q.what.contains(&What::Pauses) {
                    let threshold = f64::from(*peaks.iter().max().unwrap()) * 10f64.powf(db / 20.);
                    let mut first = 0;
                    lines.push("Pauses".into());
                    for (i, v) in part.iter().enumerate() {
                        if i % 4096 == 0 && cancel() {
                            return Err("Stopped.".into());
                        }
                        if f64::from(*v) > threshold || i + 1 == part.len() {
                            let last = i + usize::from(f64::from(*v) <= threshold);
                            if seconds(last) - seconds(first) + 1e-9 >= min {
                                entry(&mut lines, format!("{}–{}", at(first), at(last)))
                            }
                            first = i + 1;
                        }
                    }
                }
            }
        }
    }
    if q.what.contains(&What::Cuts) && !stop() {
        if matches!(asset.media, Media::Video { .. }) {
            let data = decode(runtime()?, &path, Some((start, end)), &stop)?;
            lines.push(
                if data.is_empty() {
                    "Cannot decode video."
                } else {
                    "Estimated cuts"
                }
                .into(),
            );
            for i in video::cut_indices(&data) {
                entry(&mut lines, time(start + i as f64 / video::FPS as f64))
            }
        } else {
            lines.push("This file has no video.".into())
        }
    }
    if count > 200 {
        lines.push(format!("{} entries omitted.", count - 200))
    }
    if cancel() {
        return Err("Stopped.".into());
    }
    if stop() {
        lines.push("Time limit reached. Partial results.".into())
    }
    Ok(lines.join("\n"))
}
#[cfg(test)]
mod tests;
