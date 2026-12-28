//! The sound of a project: what is mixed, and playing it. Export and preview share the mixer, so
//! they sound the same.

use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use emotion_project::Project;
use fframes::media::PreloadedAudioData;
use fframes::{
    AudioMap, AudioMixOptions, AudioMixer, AudioTimelineSamples, AudioTimestamp, AudioTrack,
    MediaProvider, TimeBase,
};

use crate::Error;
use crate::preview::{Clock, Shared};
use crate::sources::{RATE, Sources};

/// Where the sound goes. The app has the real one, so that this crate does not know the UI.
///
/// Samples are 32 bit, left and right in turn, [`RATE`] pairs per second.
pub trait Speaker: Send + Sync {
    /// Takes pairs of samples behind those it has. Returns how many pairs fitted.
    fn push(&self, samples: &[f32]) -> usize;

    fn play(&self);

    /// Stops and drops what is waiting. [`Self::heard`] starts again at 0.
    fn stop(&self);

    /// Pairs that came out so far.
    fn heard(&self) -> u64;

    /// Whether it will never play again, as when the device is gone.
    fn is_lost(&self) -> bool;
}

/// Opens the speaker when there is something to play. `None` when there is none.
pub type OpenSpeaker = Box<dyn Fn() -> Option<Arc<dyn Speaker>> + Send>;

/// How often the speaker is filled. It holds several times as much.
const REFILL: Duration = Duration::from_millis(10);
/// Pairs mixed at once.
const BLOCK: usize = 1024;

/// Every clip that can be heard, as fframes mixes it.
pub(crate) fn audio_map(project: &Project) -> AudioMap<'_> {
    let fps = project.fps as f32;
    let tracks: Vec<AudioTrack<'_>> = project
        .heard()
        .map(|(clip, asset, volume)| {
            let range = AudioTimestamp::Frame(clip.start as usize)
                ..AudioTimestamp::Frame(clip.end() as usize);
            AudioTrack::new(&asset.id, range)
                .volume(volume)
                .offset(clip.content.from() as f32 / fps)
                .fade_in(clip.fade[0] as f32 / fps)
                .fade_out(clip.fade[1] as f32 / fps)
        })
        .collect();
    match tracks.is_empty() {
        true => AudioMap::none(),
        false => tracks.into(),
    }
}

fn mixer<'m>(project: &Project, media: &'m dyn MediaProvider<'m>) -> Result<AudioMixer<'m>, Error> {
    let base = TimeBase {
        fps: project.fps as usize,
        sample_rate: RATE as usize,
    };
    let map = audio_map(project);
    // No range ends with the file, so nobody asks for a length.
    let map = map.resolve_with_scenes::<AudioTimelineSamples>(None, &base, |_| Ok(0.0))?;
    let total = sample(project.duration, project.fps) as usize;
    Ok(AudioMixer::new(
        map.as_ref(),
        Some(media),
        RATE as usize,
        0..total,
        total,
        AudioMixOptions::default(),
    ))
}

/// The first sample of a frame.
fn sample(frame: u32, fps: u32) -> u64 {
    u64::from(frame) * u64::from(RATE) / u64::from(fps.max(1))
}

/// Part of a project that plays, over and over.
#[derive(Clone, Debug, PartialEq)]
struct Loop {
    from: u64,
    span: Range<u64>,
}

impl Loop {
    fn new(from: u32, span: &Range<u32>, fps: u32) -> Self {
        let from = if span.contains(&from) {
            from
        } else {
            span.start
        };
        Self {
            from: sample(from, fps),
            span: sample(span.start, fps)..sample(span.end, fps),
        }
    }

    /// Where the sample is that comes after `played`, and how many follow it without a jump.
    fn at(&self, played: u64) -> (u64, u64) {
        let length = self.span.end - self.span.start;
        let at = self.span.start + (self.from - self.span.start + played) % length;
        (at, self.span.end - at)
    }
}

/// Runs the thread that plays the sound, until the engine stops.
pub(crate) fn play(shared: &Shared, open: &OpenSpeaker) {
    let mut sources = Sources::default();
    let mut speaker: Option<Arc<dyn Speaker>> = None;
    let mut loaded = None;
    // The run being played, and how much of it was given to the speaker.
    let mut run = None;
    let mut played = 0;
    let mut waiting: Vec<f32> = Vec::new();
    loop {
        let mut state = shared.lock();
        let (project, files, revision, wanted) = loop {
            if state.quit {
                if let Some(speaker) = &speaker {
                    speaker.stop();
                }
                return;
            }
            let wanted = state.sound_wanted();
            if run.is_some() && wanted.as_ref().map(|w| w.0) != run {
                // Silence first: opening files may take a moment.
                if let Some(speaker) = &speaker {
                    speaker.stop();
                }
                run = None;
            }
            if wanted.is_some() || loaded != Some(state.revision) {
                let (project, files) = (state.project.clone(), state.files.clone());
                break (project, files, state.revision, wanted);
            }
            state = shared
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        };
        drop(state);

        let sources = sources.of(&files).load_sounds(&project);
        loaded = Some(revision);
        let Some((wanted, from, span)) = wanted else {
            continue;
        };
        if speaker.as_ref().is_none_or(|s| s.is_lost()) {
            speaker = open();
        }
        let media = sources.provider(&project);
        let mixed = mixer(&project, &media);
        let (Some(out), Ok(mut mixer)) = (&speaker, mixed) else {
            shared.update(|s| s.play_without_sound(wanted));
            continue;
        };
        if run != Some(wanted) {
            out.stop();
            waiting.clear();
            (run, played) = (Some(wanted), 0);
        }
        let part = Loop::new(from, &span, project.fps);
        let mut started = played > 0;
        // Until something changes.
        loop {
            while fill(out.as_ref(), &mut mixer, &part, &mut played, &mut waiting) {}
            if !started {
                started = true;
                let mut state = shared.lock();
                if state.run == wanted {
                    out.play();
                    state.set_clock(Clock::Sound(out.clone()));
                }
                drop(state);
                shared.changed.notify_all();
            }
            let state = shared.lock();
            if state.quit || state.run != wanted || state.revision != revision {
                break;
            }
            if out.is_lost() {
                drop(state);
                shared.update(|s| s.play_without_sound(wanted));
                run = None;
                break;
            }
            let _ = shared.changed.wait_timeout(state, REFILL);
        }
    }
}

/// Gives the speaker the next block. Returns whether it may take more.
fn fill(
    speaker: &dyn Speaker,
    mixer: &mut AudioMixer<'_>,
    part: &Loop,
    played: &mut u64,
    waiting: &mut Vec<f32>,
) -> bool {
    if waiting.is_empty() {
        let (at, left) = part.at(*played);
        let length = BLOCK.min(left as usize);
        let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
        mixer.render(at as usize, &mut l[..length], &mut r[..length]);
        waiting.extend(
            l[..length]
                .iter()
                .zip(&r[..length])
                .flat_map(|(l, r)| [*l, *r]),
        );
        *played += length as u64;
    }
    let taken = speaker.push(waiting);
    waiting.drain(..(taken * 2).min(waiting.len()));
    waiting.is_empty()
}

/// Waveform values per second.
pub const PEAKS: u32 = 100;

/// The waveform of a file: how far it goes from the middle in every hundredth of a second, 255
/// being full scale.
pub fn peaks(path: &Path) -> Result<Vec<u8>, Error> {
    let sound = PreloadedAudioData::decode_raw_file_stereo(Some(RATE), &path.to_path_buf())?;
    let (left, right) = sound.channels();
    let size = (RATE / PEAKS) as usize;

    let parts = left.chunks(size).zip(right.chunks(size));
    let peaks = parts.map(|(l, r)| peak(l.iter().chain(r).copied()));
    Ok(peaks.collect())
}

/// Full-scale peak for one waveform bucket across all channels.
pub fn peak(samples: impl Iterator<Item = f32>) -> u8 {
    (samples.fold(0.0_f32, |max, s| max.max(s.abs())).min(1.0) * 255.).round() as u8
}

/// How far behind the sound a frame was shown.
pub(crate) fn behind(
    clock: &Clock,
    from: u32,
    span: &Range<u32>,
    fps: u32,
    frame: u32,
) -> Duration {
    let Clock::Sound(speaker) = clock else {
        return Duration::ZERO;
    };
    let part = Loop::new(from, span, fps);
    let length = part.span.end - part.span.start;
    let (now, _) = part.at(speaker.heard());
    let late = (now + length - sample(frame, fps)) % length;
    // A frame shown a moment early is not a whole round late.
    match late > length / 2 {
        true => Duration::ZERO,
        false => Duration::from_secs_f64(late as f64 / f64::from(RATE)),
    }
}
