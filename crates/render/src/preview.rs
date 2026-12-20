//! Renders preview frames on a worker thread. The worker always draws the frame that is due now,
//! so a slow frame is followed by a skip and playback keeps its speed.

use std::ops::Range;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use emotion_project::Project;
use fframes::{Previewer, RenderOptions};
use fframes_skia_renderer::SkiaFrameRenderer;
use fframes_skia_renderer::metal::SkiaMetalCtx;

use crate::{Composition, Error, HEIGHT, WIDTH, media};

/// One rendered frame, as packed BGRA in sRGB.
pub struct PreviewFrame {
    pub frame: u32,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    /// Time the worker spent on it, pixel copy included.
    pub cost: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transport {
    Paused {
        frame: u32,
    },
    /// `rate` is 1 at normal speed and negative when playing backwards.
    Playing {
        from: u32,
        since: Instant,
        rate: f64,
    },
}

impl Transport {
    /// The frame due at `now`. Playback loops over `span`, which is not empty.
    fn frame_at(self, now: Instant, fps: u32, span: &Range<u32>) -> u32 {
        match self {
            Self::Paused { frame } => frame,
            Self::Playing { from, since, rate } => {
                let from = if span.contains(&from) {
                    from
                } else {
                    span.start
                };
                let passed = now.saturating_duration_since(since).as_secs_f64();
                let moved = (passed * f64::from(fps) * rate).floor() as i64;
                let at = i64::from(from - span.start) + moved;
                span.start + at.rem_euclid(i64::from(span.end - span.start)) as u32
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PreviewStats {
    /// Frames drawn during playback.
    pub played: u64,
    /// Frames that were due during playback and never drawn.
    pub dropped: u64,
    pub last_cost: Duration,
}

struct State {
    project: Arc<Project>,
    /// Counts project changes, so the worker knows when to start over.
    revision: u64,
    transport: Transport,
    /// The part playback loops over. `None` is the whole video.
    region: Option<Range<u32>>,
    stats: PreviewStats,
    error: Option<String>,
    quit: bool,
}

impl State {
    fn span(&self) -> Range<u32> {
        let end = self.project.duration.max(1);
        match &self.region {
            Some(region) if region.start < region.end.min(end) => region.start..region.end.min(end),
            _ => 0..end,
        }
    }

    /// The frame due now.
    fn frame(&self) -> u32 {
        let last = self.project.duration.max(1) - 1;
        self.transport
            .frame_at(Instant::now(), self.project.fps, &self.span())
            .min(last)
    }

    fn play_from(&mut self, from: u32, rate: f64) {
        self.transport = Transport::Playing {
            from,
            since: Instant::now(),
            rate,
        };
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.lock());
        self.changed.notify_one();
    }
}

pub struct PreviewEngine {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl PreviewEngine {
    /// Starts the worker. `show` gets every rendered frame, on the worker thread.
    pub fn spawn(project: Arc<Project>, show: impl FnMut(PreviewFrame) + Send + 'static) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                project,
                revision: 0,
                transport: Transport::Paused { frame: 0 },
                region: None,
                stats: PreviewStats::default(),
                error: None,
                quit: false,
            }),
            changed: Condvar::new(),
        });
        let worker = std::thread::Builder::new()
            .name("preview".into())
            .spawn({
                let shared = shared.clone();
                move || {
                    if let Err(error) = run(&shared, show) {
                        shared.lock().error = Some(error.to_string());
                    }
                }
            })
            .expect("spawn the preview thread");
        Self {
            shared,
            worker: Some(worker),
        }
    }

    pub fn set_project(&self, project: Arc<Project>) {
        self.shared.update(|s| {
            s.project = project;
            s.revision += 1;
        });
    }

    /// Shows `frame`. Playback goes on from there if it was running.
    pub fn seek(&self, frame: u32) {
        self.shared.update(|s| {
            s.transport = match s.transport {
                Transport::Paused { .. } => Transport::Paused { frame },
                Transport::Playing { rate, .. } => Transport::Playing {
                    from: frame,
                    since: Instant::now(),
                    rate,
                },
            };
        });
    }

    pub fn play(&self) {
        self.play_at(1.0);
    }

    /// Plays at another speed. A negative `rate` plays backwards.
    pub fn play_at(&self, rate: f64) {
        self.shared.update(|s| {
            s.play_from(s.frame(), rate);
            s.stats = PreviewStats::default();
        });
    }

    /// Loops playback over a part of the video. `None` is all of it.
    pub fn set_region(&self, region: Option<Range<u32>>) {
        self.shared.update(|s| {
            let frame = s.frame();
            s.region = region;
            if let Transport::Playing { rate, .. } = s.transport {
                s.play_from(frame, rate);
            }
        });
    }

    pub fn pause(&self) {
        self.shared.update(|s| {
            s.transport = Transport::Paused { frame: s.frame() };
        });
    }

    pub fn is_playing(&self) -> bool {
        self.rate() != 0.0
    }

    /// The speed of playback: 0 while paused.
    pub fn rate(&self) -> f64 {
        match self.shared.lock().transport {
            Transport::Paused { .. } => 0.0,
            Transport::Playing { rate, .. } => rate,
        }
    }

    /// The frame due now.
    pub fn frame(&self) -> u32 {
        self.shared.lock().frame()
    }

    pub fn stats(&self) -> PreviewStats {
        self.shared.lock().stats
    }

    /// Why the worker stopped, if it did.
    pub fn error(&self) -> Option<String> {
        self.shared.lock().error.clone()
    }
}

impl Drop for PreviewEngine {
    fn drop(&mut self) {
        self.shared.update(|s| s.quit = true);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// What the worker does next.
enum Next {
    /// `playing` is whether the frame counts as normal playback.
    Draw {
        frame: u32,
        playing: bool,
    },
    Reload,
    Quit,
}

fn run(shared: &Shared, mut show: impl FnMut(PreviewFrame)) -> Result<(), Error> {
    let mut draw = FrameRender::new()?;
    loop {
        let (project, revision) = {
            let state = shared.lock();
            (state.project.clone(), state.revision)
        };
        let next = draw.with_project(&project, |render| {
            let mut last: Option<(u32, bool)> = None;
            loop {
                let (frame, playing) = match wait(shared, revision, last.map(|(frame, _)| frame)) {
                    Next::Draw { frame, playing } => (frame, playing),
                    other => return Ok(other),
                };
                let picture = render(frame)?;
                let cost = picture.cost;
                show(picture);

                let mut state = shared.lock();
                state.stats.last_cost = cost;
                if playing {
                    state.stats.played += 1;
                    if let Some((before, true)) = last {
                        let length = state.span().end - state.span().start;
                        let step = (frame + length).saturating_sub(before) % length;
                        state.stats.dropped += u64::from(step.saturating_sub(1));
                    }
                }
                last = Some((frame, playing));
            }
        })?;
        if matches!(next, Next::Quit) {
            return Ok(());
        }
    }
}

/// Sleeps until another frame than `shown` is due, the project changes or the engine stops.
fn wait(shared: &Shared, revision: u64, shown: Option<u32>) -> Next {
    let mut state = shared.lock();
    loop {
        if state.quit {
            return Next::Quit;
        }
        if state.revision != revision {
            return Next::Reload;
        }
        let playing = matches!(state.transport, Transport::Playing { .. });
        let frame = state.frame();
        if Some(frame) != shown {
            // Other speeds skip frames on purpose, so they are not counted.
            let counted = matches!(state.transport, Transport::Playing { rate: 1.0, .. });
            return Next::Draw {
                frame,
                playing: counted,
            };
        }
        state = if playing {
            let nap = Duration::from_millis(1);
            shared
                .changed
                .wait_timeout(state, nap)
                .unwrap_or_else(PoisonError::into_inner)
                .0
        } else {
            shared
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner)
        };
    }
}

/// The GPU context of the preview. It stays alive when the project changes.
pub struct FrameRender {
    gpu: SkiaMetalCtx,
}

impl FrameRender {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            gpu: SkiaMetalCtx::new(WIDTH, HEIGHT)?,
        })
    }

    /// Prepares `project` and lends `f` a function that renders its frames.
    pub fn with_project<T>(
        &mut self,
        project: &Arc<Project>,
        f: impl FnOnce(&mut dyn FnMut(u32) -> Result<PreviewFrame, Error>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let media = media();
        let video = Composition::<WIDTH, HEIGHT>::new(project.clone());
        let options = RenderOptions {
            media: Some(&media),
            override_fps: Some(project.fps as usize),
            ..Default::default()
        };
        let mut previewer = Previewer::new(&video, &options)?;
        let mut renderer = SkiaFrameRenderer::new(&self.gpu);
        f(&mut |frame| {
            let started = Instant::now();
            let picture = previewer.render(frame as usize, &mut renderer)?;
            let mut bgra = picture.pixels;
            for pixel in bgra.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            Ok(PreviewFrame {
                frame,
                width: picture.width,
                height: picture.height,
                bgra,
                cost: started.elapsed(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(from: u32, since: Instant, rate: f64) -> Transport {
        Transport::Playing { from, since, rate }
    }

    #[test]
    fn playback_follows_the_clock_and_loops() {
        let since = Instant::now();
        let at = |ms| {
            playing(290, since, 1.0).frame_at(since + Duration::from_millis(ms), 30, &(0..300))
        };
        assert_eq!(at(0), 290);
        assert_eq!(at(101), 293);
        assert_eq!(at(501), 5);
    }

    #[test]
    fn playback_stays_in_its_region() {
        let since = Instant::now();
        let later = since + Duration::from_millis(1001);
        let region = 100..120;
        assert_eq!(playing(110, since, 1.0).frame_at(later, 30, &region), 100);
        // It starts over when the playhead is outside.
        assert_eq!(playing(5, since, 1.0).frame_at(since, 30, &region), 100);
    }

    #[test]
    fn playback_runs_backwards_and_faster() {
        let since = Instant::now();
        let later = since + Duration::from_millis(1001);
        assert_eq!(playing(100, since, 2.0).frame_at(later, 30, &(0..300)), 160);
        assert_eq!(playing(100, since, -1.0).frame_at(later, 30, &(0..300)), 69);
        assert_eq!(playing(10, since, -1.0).frame_at(later, 30, &(0..300)), 279);
    }

    #[test]
    fn a_pause_past_the_end_shows_the_last_frame() {
        let state = State {
            project: Arc::new(Project::demo()),
            revision: 0,
            transport: Transport::Paused { frame: 10_000 },
            region: None,
            stats: PreviewStats::default(),
            error: None,
            quit: false,
        };
        assert_eq!(state.frame(), 299);
    }
}
