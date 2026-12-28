//! Local-only, bounded estimates. The worker returns evidence, never edits or media.
use super::references::observation;
use super::*;
use crate::models::runtime;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub struct Job {
    cancelled: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<Vec<Rule>, String>>,
    pub done: usize,
    pub total: usize,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Measure {
    Rhythm,
    Palette,
    Both,
}
pub(crate) const FRAME: usize = 32 * 18 * 3;
pub(crate) const FPS: usize = 4;
const MAX_SECONDS: usize = 300;

pub(crate) fn cut_indices(data: &[u8]) -> Vec<usize> {
    let mut cuts = Vec::new();
    for (i, pair) in data.as_chunks::<FRAME>().0.windows(2).enumerate() {
        let diff = pair[0]
            .iter()
            .zip(&pair[1])
            .map(|(a, b)| a.abs_diff(*b) as usize)
            .sum::<usize>();
        if diff > FRAME * 53 && cuts.last().is_none_or(|&t| i > t) {
            cuts.push(i + 1)
        }
    }
    cuts
}

fn measurements(data: &[u8], label: &str, mode: Measure) -> Vec<Rule> {
    let frames = data.as_chunks::<FRAME>().0.iter();
    let n = frames.len();
    let mut result = Vec::new();
    if n == 0 {
        return result;
    }
    let cuts = if mode == Measure::Palette {
        vec![]
    } else {
        cut_indices(data)
    };
    let mut colors = [0u64; 3];
    for frame in frames {
        if mode != Measure::Rhythm {
            for px in frame.as_chunks::<3>().0 {
                for c in 0..3 {
                    colors[c] += u64::from(px[c])
                }
            }
        }
    }
    let source = format!("{label} · 0–{:.2}s · 4 samples/s", n as f64 / FPS as f64);
    if mode != Measure::Palette {
        let mean = format!("{:.2}", n as f64 / (FPS * (cuts.len() + 1)) as f64);
        let marks = cuts
            .iter()
            .take(10)
            .map(|i| format!("{:.2}s", *i as f64 / FPS as f64))
            .collect::<Vec<_>>()
            .join(", ");
        result.push(observation(
            "shot_seconds",
            &mean,
            &format!("Try an average shot length of {mean}s."),
            &format!(
                "{source} · estimate from {} possible cuts {marks}",
                cuts.len()
            ),
        ));
    }
    if mode != Measure::Rhythm {
        let [r, g, b] = colors.map(|c| c / (n * FRAME / 3) as u64);
        let hex = format!("#{r:02X}{g:02X}{b:02X}");
        result.push(observation(
            "mean_rgb",
            &hex,
            &format!("Use {hex} as a general color reference."),
            &format!("{source} · sample mean RGB"),
        ));
    }
    result
}

fn sample(
    bin: &Path,
    path: &Path,
    mode: Measure,
    cancelled: &AtomicBool,
) -> Result<Vec<Rule>, String> {
    let (data, label) = sample_frames(bin, path, cancelled)?;
    Ok(measurements(&data, &label, mode))
}

pub(crate) fn sample_frames(
    bin: &Path,
    path: &Path,
    cancelled: &AtomicBool,
) -> Result<(Vec<u8>, String), String> {
    let path = path
        .canonicalize()
        .map_err(|_| "Reference file is missing.")?;
    if !path.is_file() {
        return Err("Choose a local video file.".into());
    }
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let output = temp.path().join("frames.rgb");
    let mut child = Command::new(bin)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            "mov,matroska,webm,avi,mpegts,mpeg,mov,mp4,m4a,3gp,3g2,mj2",
            "-i",
        ])
        .arg(&path)
        .args([
            "-map",
            "0:v:0",
            "-t",
            &MAX_SECONDS.to_string(),
            "-an",
            "-sn",
            "-vf",
            "fps=4,scale=32:18:flags=area",
            "-frames:v",
            &(MAX_SECONDS * FPS).to_string(),
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ])
        .arg(&output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Can't launch the media runtime.")?;
    let start = Instant::now();
    loop {
        if cancelled.load(Ordering::Acquire) || start.elapsed().as_secs() > 120 {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Reference analysis stopped or timed out.".into());
        }
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => break,
            Ok(Some(_)) => {
                return Err("Can't decode this video. Try another local reference.".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.to_string());
            }
        }
    }
    let data = std::fs::read(output).map_err(|e| e.to_string())?;
    if data.len() < FRAME {
        return Err("Video is too short to sample.".into());
    }
    let digest = format!("{:x}", Sha256::digest(&data));
    let label = format!(
        "{} · {}",
        path.file_name().unwrap_or_default().to_string_lossy(),
        &digest[..8]
    );
    Ok((data, label))
}
impl Studio {
    pub fn choose_dna_video(&mut self, tx: &mut Tx, mode: Measure) {
        let Some(id) = self.dna.current.as_ref().map(|p| p.id.clone()) else {
            return;
        };
        let options = rune::FileDialogOptions::default().filter("Video", &crate::importer::VIDEOS);
        tx.open_files(options, move |s: &mut Studio, answer, _| {
            if s.dna.current.as_ref().is_none_or(|p| p.id != id) {
                return;
            }
            match answer {
                Ok(Some(paths)) if !paths.is_empty() => s.start_dna_video(paths, mode),
                Err(e) => s.dna.error = Some(e.to_string()),
                _ => {}
            }
        });
    }
    fn start_dna_video(&mut self, paths: Vec<PathBuf>, mode: Measure) {
        let Some(bin) = runtime::binary(&self.chat.choice.access.runtimes, "ffmpeg")
            .filter(|p| p.is_file())
            .or_else(|| runtime::external("ffmpeg"))
        else {
            self.dna.error = Some("Install the media runtime in Settings → Local models.".into());
            return;
        };
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.dna.job = Some(Job {
            cancelled: stop.clone(),
            rx,
            total: paths.len(),
            done: 0,
        });
        std::thread::spawn(move || {
            for path in paths {
                if stop.load(Ordering::Acquire)
                    || tx.send(sample(&bin, &path, mode, &stop)).is_err()
                {
                    break;
                }
            }
        });
    }
    pub fn poll_dna_video(&mut self, tx: &mut Tx) -> bool {
        let Some(job) = self.dna.job.as_mut() else {
            return false;
        };
        match job.rx.try_recv() {
            Ok(result) => {
                job.done += 1;
                match result {
                    Ok(rules) => self.add_sources(rules),
                    Err(e) => self.dna.error = Some(e),
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.dna.job = None;
                return true;
            }
            Err(mpsc::TryRecvError::Empty) => {
                tx.wake_after(Duration::from_millis(100));
                return false;
            }
        }
        tx.wake_after(Duration::from_millis(50));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_cut_and_selective_source() {
        let data = [vec![0; FRAME * 4], vec![255; FRAME * 4]].concat();
        let rules = measurements(&data, "Test", Measure::Rhythm);
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].value, "1.00");
        assert!(rules[0].source.contains("1.00s"));
        assert_eq!(
            measurements(&data, "Test", Measure::Palette)[0].value,
            "#7F7F7F"
        );
    }
    #[test]
    fn local_video_cut_and_cancel() {
        let Some(bin) = runtime::external("ffmpeg") else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("contrast.mov");
        assert!(
            Command::new(&bin)
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=black:s=64x64:d=1:r=24",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=white:s=64x64:d=1:r=24",
                    "-filter_complex",
                    "[0:v][1:v]concat=n=2:v=1:a=0",
                    "-c:v",
                    "mpeg4"
                ])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        let rules = sample(&bin, &path, Measure::Both, &AtomicBool::new(false)).unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].value, "1.00");
        assert!(sample(&bin, &path, Measure::Both, &AtomicBool::new(true)).is_err());
        assert!(
            sample(
                &bin,
                &tmp.path().join("missing"),
                Measure::Both,
                &AtomicBool::new(false)
            )
            .is_err()
        );
    }
}
