//! Renders preview frames on a worker thread. The worker always draws the frame that is due now,
//! so a slow frame is followed by a skip and playback keeps its speed.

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
    Paused { frame: u32 },
    Playing { from: u32, since: Instant },
}

impl Transport {
    /// The frame due at `now`. Playback loops.
    fn frame_at(self, now: Instant, project: &Project) -> u32 {
        let duration = project.duration.max(1);
        match self {
            Self::Paused { frame } => frame.min(duration - 1),
            Self::Playing { from, since } => {
                let passed = now.saturating_duration_since(since).as_secs_f64();
                ((u64::from(from) + (passed * f64::from(project.fps)) as u64) % u64::from(duration))
                    as u32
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
    stats: PreviewStats,
    error: Option<String>,
    quit: bool,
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
                Transport::Playing { .. } => Transport::Playing {
                    from: frame,
                    since: Instant::now(),
                },
            };
        });
    }

    pub fn play(&self) {
        self.shared.update(|s| {
            let from = s.transport.frame_at(Instant::now(), &s.project);
            s.transport = Transport::Playing {
                from,
                since: Instant::now(),
            };
            s.stats = PreviewStats::default();
        });
    }

    pub fn pause(&self) {
        self.shared.update(|s| {
            s.transport = Transport::Paused {
                frame: s.transport.frame_at(Instant::now(), &s.project),
            };
        });
    }

    pub fn is_playing(&self) -> bool {
        matches!(self.shared.lock().transport, Transport::Playing { .. })
    }

    /// The frame due now.
    pub fn frame(&self) -> u32 {
        let state = self.shared.lock();
        state.transport.frame_at(Instant::now(), &state.project)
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
    Draw { frame: u32, playing: bool },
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
                        let step = (frame + project.duration - before) % project.duration;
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
        let frame = state.transport.frame_at(Instant::now(), &state.project);
        if Some(frame) != shown {
            return Next::Draw { frame, playing };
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

    #[test]
    fn playback_follows_the_clock_and_loops() {
        let project = Project::demo();
        let since = Instant::now();
        let playing = Transport::Playing { from: 290, since };
        assert_eq!(playing.frame_at(since, &project), 290);
        assert_eq!(
            playing.frame_at(since + Duration::from_millis(101), &project),
            293
        );
        assert_eq!(
            playing.frame_at(since + Duration::from_millis(501), &project),
            5
        );
    }

    #[test]
    fn a_pause_past_the_end_shows_the_last_frame() {
        let project = Project::demo();
        let paused = Transport::Paused { frame: 10_000 };
        assert_eq!(
            paused.frame_at(Instant::now(), &project),
            project.duration - 1
        );
    }
}
