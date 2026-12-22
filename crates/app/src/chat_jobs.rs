//! Slow chat jobs run against a frozen document. A worker can only return
//! previews and proposed operations. The UI thread owns every project edit.
use crate::{
    chat_local::{Draft, Options, Review},
    local_tools::{self, Op},
    models::runtime,
};
use Op::*;
use emotion_project::{Clip, Edit, Files, Gesture, Project};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
pub struct Product {
    pub temp: Arc<tempfile::TempDir>,
    pub paths: Vec<PathBuf>,
    pub report: String,
    pub proposal: Vec<Op>,
    pub media: Option<PathBuf>,
    transcript: Option<(String, u32, u32)>,
    align: Option<(String, i64)>,
}
impl Product {
    pub fn integrate(&self, review: &mut Review) -> Result<(), String> {
        let mut p = (*review.doc).clone();
        if let Some((s, start, end)) = &self.transcript {
            local_tools::captions(&mut p, &mut review.plan, s, *start, *end)?;
        }
        if let Some((id, by)) = &self.align {
            let placements = p.place(&Gesture::Move {
                clips: BTreeSet::from([id.clone()]),
                by: *by,
                up: 0,
            });
            let start = i64::from(p.clip(id).ok_or("Missing recording")?.start);
            if *by != 0
                && !placements
                    .iter()
                    .any(|(clip, to)| clip == id && i64::from(to.start) == start + by)
            {
                return Err("Not enough space to align the second recording.".into());
            }
            for (clip, to) in placements {
                let edit = Edit::Place { clip, to };
                p.apply(edit.clone()).map_err(|e| e.to_string())?;
                review.plan.edits.push(edit)
            }
        }
        p.check().map_err(|e| e.to_string())?;
        review.plan.lines.push(self.report.clone());
        Ok(())
    }
}
pub(crate) fn valid_voice(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " ()-'.’".contains(c))
}

// Query the local speech synthesizer only once, off the UI thread. No audio is played.
#[derive(Default)]
pub struct Voices {
    loaded: Option<Vec<(String, String)>>,
    pending: Option<mpsc::Receiver<Vec<(String, String)>>>,
}
impl Voices {
    pub fn items(&self) -> &[(String, String)] {
        self.loaded.as_deref().unwrap_or_default()
    }
    pub fn load(&mut self, wake: Option<rune::Waker>) {
        if self.loaded.is_some() || self.pending.is_some() || !cfg!(target_os = "macos") {
            return;
        }
        if rune::is_headless() {
            self.loaded = Some(system_voices());
            return;
        }
        let (send, receive) = mpsc::channel();
        self.pending = Some(receive);
        std::thread::spawn(move || {
            let _ = send.send(system_voices());
            if let Some(w) = wake {
                w()
            }
        });
    }
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let Ok(voices) = rx.try_recv() else {
            return false;
        };
        self.loaded = Some(voices);
        self.pending = None;
        true
    }
}

fn system_voices() -> Vec<(String, String)> {
    let Ok(data) = Command::new("/usr/bin/sandbox-exec")
        .args([
            "-p",
            "(version 1)(allow default)(deny network*)",
            "/usr/bin/say",
            "-v",
            "?",
        ])
        .env_clear()
        .env("LANG", "en_US.UTF-8")
        .output()
    else {
        return vec![];
    };
    parse_voices(&String::from_utf8_lossy(&data.stdout))
}
fn parse_voices(text: &str) -> Vec<(String, String)> {
    let mut voices = text
        .lines()
        .filter_map(|line| {
            let (name, locale) = line
                .split_once('#')?
                .0
                .trim()
                .rsplit_once(char::is_whitespace)?;
            let name = name.trim();
            valid_voice(name).then(|| (name.to_owned(), locale.to_owned()))
        })
        .collect::<Vec<_>>();
    voices.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    voices.dedup();
    voices
}

pub struct Job {
    receive: mpsc::Receiver<Result<Product, String>>,
    stop: Arc<AtomicBool>,
    label: &'static str,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop()
    }
}
impl Job {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release)
    }
    pub fn status(&self) -> &'static str {
        self.label
    }
    pub fn poll(&self) -> Option<Result<Product, String>> {
        match self.receive.try_recv() {
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err("Worker stopped.".into())),
            Ok(Ok(product)) if self.stop.load(Ordering::Acquire) => {
                Some(Err(if self.label == Eleven.label() {
                    format!("Stopped. {} Check provider history.", product.report)
                } else {
                    "Stopped. Nothing applied.".into()
                }))
            }
            Ok(result) => Some(result),
        }
    }
    pub fn start(
        r: &Review,
        files: Arc<Files>,
        access: Options,
        wake: Option<rune::Waker>,
    ) -> Result<Self, String> {
        let op = r.plan.jobs.first().copied().unwrap_or(Still);
        if op == Eleven {
            crate::services::validate(&access)?
        }
        let (mut doc, draft, frames) = (r.doc.clone(), r.draft.clone(), r.plan.frames.clone());
        if !frames.is_empty() {
            for edit in &r.plan.edits {
                Arc::make_mut(&mut doc)
                    .apply(edit.clone())
                    .map_err(|e| e.to_string())?;
            }
        }
        let (send, receive) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        std::thread::Builder::new()
            .name("chat tool".into())
            .spawn(move || {
                let _ = send.send(run(doc, files, draft, access, frames, flag));
                if let Some(w) = wake {
                    w()
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            receive,
            stop,
            label: op.label(),
        })
    }
}
fn io(e: std::io::Error) -> String {
    e.to_string()
}
struct Worker<'a> {
    runtimes: &'a [Option<PathBuf>; 2],
    dir: &'a Path,
    stop: &'a AtomicBool,
}
impl Worker<'_> {
    fn check(&self) -> Result<(), String> {
        if self.stop.load(Ordering::Acquire) {
            Err("Stopped.".into())
        } else {
            Ok(())
        }
    }
    fn call(&self, name: &str, args: &[&OsStr], stdout: Option<&Path>) -> Result<(), String> {
        self.check()?;
        let bin = runtime::binary(self.runtimes, name)
            .filter(|p| p.is_file())
            .or_else(|| runtime::external(name))
            .ok_or_else(|| format!("{name} is unavailable. Check Settings → Local models."))?;
        if !cfg!(target_os = "macos") {
            return Err("Offline workers require macOS.".into());
        }
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        cmd.args(["-p", "(version 1)(allow default)(deny network*)"])
            .arg(bin)
            .args(args)
            .env_clear()
            .env("PATH", "/usr/bin:/opt/homebrew/bin:/usr/local/bin")
            .env("HOME", self.dir)
            .env("TMPDIR", self.dir)
            .env("HF_HUB_OFFLINE", "1")
            .env("LANG", "en_US.UTF-8")
            .current_dir(self.dir)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(if let Some(p) = stdout {
                Stdio::from(std::fs::File::create(p).map_err(io)?)
            } else {
                Stdio::null()
            });
        let mut child = cmd
            .spawn()
            .map_err(|_| format!("Cannot start {name} in offline mode."))?;
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().map_err(io)? {
                return if status.success() {
                    Ok(())
                } else {
                    Err(format!(
                        "{name} failed. Check the file, model and local runtime."
                    ))
                };
            }
            if self.stop.load(Ordering::Acquire) || start.elapsed() > Duration::from_secs(1800) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Worker stopped or timed out.".into());
            }
            std::thread::sleep(Duration::from_millis(40))
        }
    }
    fn audio(
        &self,
        p: &Project,
        files: &Files,
        c: &Clip,
        output: &Path,
        filter: &str,
    ) -> Result<(), String> {
        let input = source(p, files, c)?;
        let seconds = |n: u32| format!("{:.7}", f64::from(n) / f64::from(p.fps));
        let start = seconds(c.content.from());
        let length = seconds(c.duration);
        self.call(
            "ffmpeg",
            &[
                "-nostdin".as_ref(),
                "-protocol_whitelist".as_ref(),
                "file".as_ref(),
                "-ss".as_ref(),
                start.as_ref(),
                "-i".as_ref(),
                input.as_os_str(),
                "-t".as_ref(),
                length.as_ref(),
                "-vn".as_ref(),
                "-af".as_ref(),
                filter.as_ref(),
                output.as_os_str(),
            ],
            None,
        )
    }
}
fn source(p: &Project, files: &Files, c: &Clip) -> Result<PathBuf, String> {
    let a = c
        .content
        .asset()
        .and_then(|id| p.asset(id))
        .ok_or("Missing source")?;
    let path = files.asset(a);
    if !path.is_file() || path.is_symlink() {
        return Err("Missing source".into());
    }
    Ok(path)
}
/// Cheap file sanity check. The offline runtime performs full compatibility checks.
pub fn model_size(path: &Path, name: &str) -> Result<u64, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(io)?;
    let meta = file.metadata().map_err(io)?;
    let mut magic = [0u8; 4];
    if !meta.is_file() || file.read_exact(&mut magic).is_err() {
        return Err("Choose a readable local model.".into());
    }
    let valid = match name {
        "Language" => &magic == b"GGUF",
        "Whisper" => &magic == b"lmgg" || &magic == b"ggml",
        _ => meta.len() > 1024,
    };
    if !valid {
        return Err(format!("Invalid {name} model. Check the format."));
    }
    Ok(meta.len())
}
fn model(path: &Option<PathBuf>, name: &str) -> Result<PathBuf, String> {
    let path = path
        .as_ref()
        .filter(|p| p.is_file())
        .ok_or_else(|| format!("Choose the {name} model file under Settings → Local models."))?;
    model_size(path, name)?;
    Ok(path.clone())
}

fn run(
    doc: Arc<Project>,
    files: Arc<Files>,
    d: Draft,
    access: Options,
    frames: Vec<u32>,
    stop: Arc<AtomicBool>,
) -> Result<Product, String> {
    files.ensure_cache().map_err(io)?;
    let temp = tempfile::Builder::new()
        .prefix("chat-")
        .tempdir_in(access.scratch.as_ref().unwrap_or(&files.cache))
        .map_err(io)?;
    let mut out = Product {
        temp: Arc::new(temp),
        paths: vec![],
        report: String::new(),
        media: None,
        proposal: vec![],
        transcript: None,
        align: None,
    };
    let dir = out.temp.path();
    let w = Worker {
        dir,
        stop: &stop,
        runtimes: &access.runtimes,
    };
    for n in frames {
        w.check()?;
        let path = dir.join(format!("frame-{n}.png"));
        emotion_render::still(doc.clone(), &files, n, 0.5, &path).map_err(|e| e.to_string())?;
        out.paths.push(path)
    }
    if !out.paths.is_empty() {
        out.report = format!("Rendered {} PNG previews.", out.paths.len());
        return Ok(out);
    }
    let step = d.steps.first().ok_or("No steps")?;
    let clips = local_tools::targets(&doc, &d, step)?;
    let clip = || clips.first().ok_or("Select a source clip.");
    let words = d.request.words.as_str();
    match step.op {
        Transcribe => {
            let model = model(&access.whisper, "Whisper")?;
            let clip = clip()?;
            let wav = dir.join("speech.wav");
            w.audio(
                &doc,
                &files,
                clip,
                &wav,
                "aresample=16000,aformat=channel_layouts=mono",
            )?;
            if access.runtimes[runtime::MEDIA].is_some() {
                w.call(
                    "python3",
                    &[
                        "-I".as_ref(),
                        "-B".as_ref(),
                        "-c".as_ref(),
                        include_str!("models/runtime/transcribe.py").as_ref(),
                        model.as_os_str(),
                        wav.as_os_str(),
                    ],
                    None,
                )?;
            } else {
                w.call(
                    "whisper-cli",
                    &[
                        "-ng".as_ref(),
                        "-m".as_ref(),
                        model.as_os_str(),
                        "-l".as_ref(),
                        "auto".as_ref(),
                        "-osrt".as_ref(),
                        "-of".as_ref(),
                        "speech".as_ref(),
                        "-f".as_ref(),
                        wav.as_os_str(),
                    ],
                    None,
                )?;
            }
            let path = dir.join("speech.srt");
            let s = std::fs::read_to_string(&path).map_err(io)?;
            out.report = format!(
                "Review {} captions before adding them.",
                local_tools::subtitles(&s, doc.fps)?.len()
            );
            out.transcript = Some((s, clip.start, clip.end()));
            out.paths.push(path);
        }
        Clean | AudioFx => {
            let path = dir.join(if step.op == Clean {
                "Clean.wav"
            } else {
                "Normalized.wav"
            });
            w.audio(
                &doc,
                &files,
                clip()?,
                &path,
                if step.op == Clean {
                    "afftdn=nf=-25"
                } else {
                    "loudnorm=I=-16:TP=-1.5:LRA=11,aresample=48000"
                },
            )?;
            out.media = Some(path);
        }
        Speak => {
            let input = dir.join("voice.txt");
            let path = dir.join("Voiceover.wav");
            std::fs::write(&input, words).map_err(io)?;
            let mut args: Vec<&OsStr> = vec![
                "--file-format=WAVE".as_ref(),
                "--data-format=LEI16@22050".as_ref(),
            ];
            if let Some(name) = &step.voice {
                if !valid_voice(name) {
                    return Err("Invalid system voice name.".into());
                }
                args.extend([OsStr::new("-v"), OsStr::new(name)]);
            }
            args.extend([
                "-o".as_ref(),
                path.as_os_str(),
                "-f".as_ref(),
                input.as_os_str(),
            ]);
            w.call("say", &args, None)?;
            out.media = Some(path)
        }
        Eleven => {
            let (bytes, id) = crate::services::voice(&access, words, &stop)?;
            let path = dir.join("ElevenLabs.mp3");
            std::fs::write(&path, bytes).map_err(io)?;
            out.report = format!("Provider request {id}. ");
            out.media = Some(path);
        }
        Sync => {
            let [first, second] = clips.as_slice() else {
                return Err("Choose two recordings.".into());
            };
            if first.track == second.track || doc.is_locked(&second.track) {
                return Err("Choose two different tracks and unlock the second.".into());
            }
            let mut envelopes = vec![];
            for (i, c) in clips.iter().enumerate() {
                let mut clip = c.clone();
                clip.duration = clip.duration.min(doc.fps * 90);
                let path = dir.join(format!("sync-{i}.wav"));
                w.audio(
                    &doc,
                    &files,
                    &clip,
                    &path,
                    "aresample=16000,aformat=channel_layouts=mono",
                )?;
                let data = std::fs::read(path).map_err(io)?;
                let start = data
                    .windows(4)
                    .position(|b| b == b"data")
                    .ok_or("No audio data")?
                    + 8;
                let samples = data.get(start..).ok_or("No audio data")?;
                envelopes.push(
                    samples
                        .as_chunks::<320>()
                        .0
                        .iter()
                        .map(|frame| {
                            frame
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() as f64)
                                .sum::<f64>()
                        })
                        .collect::<Vec<_>>(),
                );
            }
            let lag = align(&envelopes[0], &envelopes[1])?;
            let desired =
                i64::from(first.start) + (lag as f64 * f64::from(doc.fps) / 100.).round() as i64;
            if desired < 0 {
                return Err("Move the first recording right to leave enough room.".into());
            }
            let by = desired - i64::from(second.start);
            out.report = format!(
                "Keep {} fixed. Move {} by {by} frames.",
                first.label, second.label
            );
            out.align = Some((second.id.clone(), by));
        }
        Cutout => {
            let path = dir.join("Cutout.png");
            let image = source(&doc, &files, clip()?)?;
            let mask = model(&access.mask, "U²-Net")?;
            w.call(
                "python3",
                &[
                    "-I".as_ref(),
                    "-c".as_ref(),
                    include_str!("cutout.py").as_ref(),
                    mask.as_os_str(),
                    image.as_os_str(),
                    path.as_os_str(),
                ],
                None,
            )?;
            out.media = Some(path)
        }
        Prompt => {
            let path = dir.join("steps.txt");
            let llm = model(&access.llm, "Language")?;
            let input = dir.join("prompt.txt");
            let managed = access.runtimes[runtime::LANGUAGE].is_some();
            let prompt = if managed && llm.ends_with("qwen2.5-0.5b-instruct-q4_k_m.gguf") {
                format!(
                    "<|im_start|>system\nMap the user's editing request to a short JSON array of tool IDs. Use only requested actions, in order. IDs: split = chia clip, trim = cắt đầu, trim-end = cắt cuối, gain = chỉnh âm lượng, fade = fade in, fade-out = fade out, music = hạ nhạc nền, mute = tắt tiếng, duplicate = nhân đôi, check = kiểm tra dự án, inspect = xem thông tin clip.<|im_end|>\n<|im_start|>user\n{words}<|im_end|>\n<|im_start|>assistant\n"
                )
            } else {
                format!(
                    "Choose only editing tool IDs from: split, trim, trim-end, gain, fade, fade-out, music, mute, duplicate, check, inspect. Respond with a JSON array of strings only. User: {words}"
                )
            };
            std::fs::write(&input, prompt).map_err(io)?;
            let mut args: Vec<&OsStr> = vec![
                "-m".as_ref(),
                llm.as_os_str(),
                "-f".as_ref(),
                input.as_os_str(),
                "-n".as_ref(),
                "96".as_ref(),
                "--no-display-prompt".as_ref(),
                "--no-conversation".as_ref(),
                "-st".as_ref(),
            ];
            if managed {
                args.extend(
                    [
                        "-c",
                        "2048",
                        "-ngl",
                        "0",
                        "--grammar",
                        include_str!("models/runtime/edits.gbnf"),
                        "--temp",
                        "0",
                    ]
                    .map(OsStr::new),
                );
            }
            w.call("llama-cli", &args, Some(&path))?;
            let reply = std::fs::read_to_string(path).map_err(io)?;
            out.proposal = parse_proposal(&reply)?;
            out.report = format!(
                "Proposed only · {}",
                out.proposal
                    .iter()
                    .map(|o| o.label())
                    .collect::<Vec<_>>()
                    .join(" → ")
            );
        }
        _ => return Err("Not a worker operation".into()),
    }
    w.check()?;
    if let Some(path) = &out.media {
        let probe = emotion_render::probe(path).map_err(
            |_| "Could not validate the output. Check provider history before retrying.",
        )?;
        match probe {
            emotion_render::Probe::Audio { seconds } if seconds.is_finite() && seconds > 0. => {
                out.report.push_str(&format!("Audio · {seconds:.2} s"))
            }
            emotion_render::Probe::Image { size } if step.op == Cutout => out
                .report
                .push_str(&format!("Image · {} × {}", size[0], size[1])),
            _ => return Err("Output format or duration invalid.".into()),
        }
        out.paths.push(path.clone());
    }
    Ok(out)
}

fn parse_proposal(reply: &str) -> Result<Vec<Op>, String> {
    let bad = "The model did not return a supported edit list. Choose tools in + → Tools.";
    let from = reply.find('[').ok_or(bad)?;
    let end = reply[from..].find(']').ok_or(bad)?;
    let ids: Vec<String> = serde_json::from_str(&reply[from..=from + end]).map_err(|_| bad)?;
    if ids.is_empty() || ids.len() > 12 {
        return Err(bad.into());
    }
    ids.iter()
        .map(|id| {
            [
                Split, TrimIn, TrimOut, Gain, FadeIn, FadeOut, Music, Mute, Duplicate, Check,
                Inspect,
            ]
            .into_iter()
            .find(|o| o.id() == id)
            .ok_or_else(|| bad.into())
        })
        .collect()
}
/// Cross-correlate 10 ms amplitude envelopes, with at least one second
/// and half the shorter recording in common. Reject silence and weak matches.
fn align(a: &[f64], b: &[f64]) -> Result<i32, String> {
    let shortest = a.len().min(b.len());
    let mut best = (0.45, None, 0);
    let search = 1000.min(shortest as i32 / 2);
    for lag in -search..=search {
        let a = &a[lag.max(0) as usize..];
        let b = &b[(-lag).max(0) as usize..];
        let n = a.len().min(b.len());
        if n < 100 {
            continue;
        }
        let mean = |s: &[f64]| s[..n].iter().sum::<f64>() / n as f64;
        let (ma, mb) = (mean(a), mean(b));
        let (mut aa, mut bb, mut ab) = (0., 0., 0.);
        for (x, y) in a.iter().zip(b) {
            let (x, y) = (x - ma, y - mb);
            aa += x * x;
            bb += y * y;
            ab += x * y
        }
        let score = ab / (aa * bb).sqrt();
        // Repeated beats can give equally good matches. Keep the longest overlap.
        if score > best.0 + 1e-8
            || (best.1.is_some() && (score - best.0).abs() <= 1e-8 && n > best.2)
        {
            best = (score, Some(lag), n)
        }
    }
    best.1
        .ok_or_else(|| "No reliable sync point in the first 90 seconds.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn voice_list_keeps_multiword_names_and_removes_duplicate_locales() {
        let voices = parse_voices(
            "Linh (Vietnamese (Vietnam)) vi_VN # Xin chào\nLinh (Vietnamese (Vietnam)) vi_VN # Chào\nSam   en_US # Hi\ninvalid",
        );
        assert_eq!(
            voices,
            vec![
                ("Sam".into(), "en_US".into()),
                ("Linh (Vietnamese (Vietnam))".into(), "vi_VN".into())
            ]
        );
        assert!(!valid_voice("../other"));
    }
    #[test]
    fn refuse_wrong_or_removed_model_before_starting_worker() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.gguf");
        std::fs::write(&file, b"xxxx").unwrap();
        assert!(model_size(&file, "Language").is_err());
        std::fs::write(&file, b"GGUF header").unwrap();
        assert_eq!(model_size(&file, "Language").unwrap(), 11);
        std::fs::remove_file(&file).unwrap();
        assert!(model(&Some(file), "Language").is_err());
    }
    #[test]
    fn proposals_are_just_registered_edits() {
        assert_eq!(
            parse_proposal(r#"["split","music"]"#).unwrap(),
            [Split, Music]
        );
        for bad in [
            "[]",
            r#"["unknown"]"#,
            r#"["elevenlabs"]"#,
            r#"["export"]"#,
            r#"["shell","split"]"#,
        ] {
            assert!(parse_proposal(bad).is_err());
        }
    }
    #[test]
    fn reject_silence_and_find_offset_in_either_direction() {
        let a = (0..320)
            .map(|i| f64::from((i * i + 3 * i) % 109))
            .collect::<Vec<_>>();
        assert_eq!(align(&a, &a[23..]).unwrap(), 23);
        assert_eq!(align(&a[23..], &a).unwrap(), -23);
        assert!(align(&a, &[0.; 200]).is_err());
        assert!(align(&a, &a[..50]).is_err());
    }
    #[test]
    fn cancellation_stops_before_spawn_or_result() {
        let stop = Arc::new(AtomicBool::new(false));
        let (send, receive) = mpsc::channel();
        let j = Job {
            receive,
            stop: stop.clone(),
            label: "test",
        };
        j.stop();
        let w = Worker {
            runtimes: &[None, None],
            stop: &stop,
            dir: Path::new("."),
        };
        assert!(
            w.call("not-a-program", &[], None)
                .unwrap_err()
                .contains("Stopped")
        );
        send.send(Err("Stopped.".into())).unwrap();
        assert!(j.poll().unwrap().err().unwrap().contains("Stopped"));
    }
}
