//! Renders preview frames on a worker thread. The worker always draws the frame that is due now,
//! so a slow frame is followed by a skip and playback keeps its speed.
//!
//! While there is something to hear, the frame that is due is the one whose sound comes out of
//! the speaker: ears notice a gap that eyes forgive.

use std::ops::Range;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use emotion_project::{Files, Project};
use fframes::{Previewer, RenderOptions, usvgr};
use fframes_skia_renderer::SkiaFrameRenderer;

use crate::backend::Context;
use crate::composition::{CLIP_ID, Glass, Lightened, with_composition};
use crate::sound::{self, OpenSpeaker, Speaker};
use crate::sources::{RATE, Sources};
use crate::{Error, preview_context};

/// How long the picture has to stand still before the videos in it are read from their own
/// files, which takes longer than from the light copies.
const SHARPEN_AFTER: Duration = Duration::from_millis(150);
/// A picture is begun this much before its sound, as drawing and showing it take time too.
const AHEAD: Duration = Duration::from_millis(10);

/// One rendered frame, as packed BGRA in sRGB.
pub struct PreviewFrame {
    pub frame: u32,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    /// Time the worker spent on it, pixel copy included.
    pub cost: Duration,
}

/// What the engine shows.
pub struct Shown {
    pub picture: PreviewFrame,
    /// Where the clips are, in drawing order. Only while paused, when the user can point at them.
    pub boxes: Option<Vec<ClipBox>>,
    /// The [`PreviewEngine::revision`] it was drawn from.
    pub revision: u64,
    /// False when a better picture of the same frame follows.
    pub sharp: bool,
}

/// Where a clip is in a frame, in composition pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipBox {
    pub clip: String,
    /// Left, top, width and height.
    pub rect: [f32; 4],
}

/// What playback goes by.
#[derive(Clone)]
pub(crate) enum Clock {
    Time(Instant),
    /// What the speaker has played since the start.
    Sound(Arc<dyn Speaker>),
    /// The sound is about to start, and the picture waits for it.
    Waiting,
}

#[derive(Clone)]
enum Transport {
    Paused {
        frame: u32,
    },
    /// `rate` is 1 at normal speed and negative when playing backwards.
    Playing {
        from: u32,
        clock: Clock,
        rate: f64,
    },
}

impl Transport {
    /// The frame due at `now`. Playback loops over `span`, which is not empty.
    fn frame_at(&self, now: Instant, fps: u32, span: &Range<u32>) -> u32 {
        match self {
            Self::Paused { frame } => *frame,
            Self::Playing { from, clock, rate } => {
                let from = if span.contains(from) {
                    *from
                } else {
                    span.start
                };
                let passed = match clock {
                    Clock::Time(since) => {
                        let passed = now.saturating_duration_since(*since).as_secs_f64();
                        passed * f64::from(fps)
                    }
                    Clock::Sound(speaker) => {
                        let heard = speaker.heard() as f64 / f64::from(RATE);
                        // Nothing is ahead of a sound that has not started.
                        let ahead = if heard > 0.0 {
                            AHEAD.as_secs_f64()
                        } else {
                            0.0
                        };
                        (heard + ahead) * f64::from(fps)
                    }
                    Clock::Waiting => 0.0,
                };
                let at = i64::from(from - span.start) + (passed * rate).floor() as i64;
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
    /// The longest a frame came after its sound.
    pub behind: Duration,
}

pub(crate) struct State {
    pub project: Arc<Project>,
    pub files: Arc<Files>,
    /// Counts changes to the project and the scale, so the worker knows when to start over.
    pub revision: u64,
    /// Whether `project` has something to hear, and there is a speaker for it.
    loud: bool,
    transport: Transport,
    /// Counts starts, stops and jumps, so the sound knows when to start over.
    pub run: u64,
    /// The part playback loops over. `None` is the whole video.
    region: Option<Range<u32>>,
    /// Size of the picture against the composition.
    scale: f64,
    stats: PreviewStats,
    error: Option<String>,
    pub quit: bool,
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
        // At other speeds it plays without sound.
        let clock = match self.loud && rate == 1.0 {
            true => Clock::Waiting,
            false => Clock::Time(Instant::now()),
        };
        self.transport = Transport::Playing { from, clock, rate };
        self.run += 1;
    }

    fn pause_at(&mut self, frame: u32) {
        self.transport = Transport::Paused { frame };
        self.run += 1;
    }

    fn set_project(&mut self, project: Arc<Project>) {
        let loud = project.heard().next().is_some();
        let (frame, span) = (self.frame(), self.span());
        let was_loud = std::mem::replace(&mut self.loud, loud);
        self.project = project;
        self.revision += 1;
        // The sound can go on with another mix, but not with another loop.
        if let Transport::Playing { rate, .. } = self.transport
            && (was_loud != loud || (loud && span != self.span()))
        {
            self.play_from(frame, rate);
        }
    }

    /// The run to play with sound, where it starts and what it loops over.
    pub fn sound_wanted(&self) -> Option<(u64, u32, Range<u32>)> {
        match &self.transport {
            Transport::Playing { from, clock, .. } if !matches!(clock, Clock::Time(_)) => {
                Some((self.run, *from, self.span()))
            }
            _ => None,
        }
    }

    pub fn set_clock(&mut self, to: Clock) {
        if let Transport::Playing { clock, .. } = &mut self.transport {
            *clock = to;
        }
    }

    /// Goes on by time when the sound of `run` cannot be played.
    pub fn play_without_sound(&mut self, run: u64) {
        if self.run == run {
            let from = self.frame();
            self.transport = Transport::Playing {
                from,
                clock: Clock::Time(Instant::now()),
                rate: 1.0,
            };
            self.run += 1;
        }
    }

    /// How long after its sound `frame` is shown, if it is shown now.
    fn behind(&self, frame: u32) -> Duration {
        match &self.transport {
            Transport::Playing { from, clock, .. } => {
                sound::behind(clock, *from, &self.span(), self.project.fps, frame)
            }
            Transport::Paused { .. } => Duration::ZERO,
        }
    }
}

pub(crate) struct Shared {
    state: Mutex<State>,
    pub changed: Condvar,
}

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn update(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.lock());
        self.changed.notify_all();
    }
}

pub struct PreviewEngine {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

impl PreviewEngine {
    /// Starts the workers. `show` gets every rendered frame, on a worker thread. `speaker` is
    /// opened on another one, the first time there is something to hear.
    pub fn spawn(
        project: Arc<Project>,
        files: Arc<Files>,
        scale: f64,
        speaker: OpenSpeaker,
        show: impl FnMut(Shown) + Send + 'static,
    ) -> Self {
        let loud = project.heard().next().is_some();
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                loud,
                project,
                files,
                revision: 0,
                transport: Transport::Paused { frame: 0 },
                run: 0,
                region: None,
                scale,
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
        let sound = std::thread::Builder::new()
            .name("sound".into())
            .spawn({
                let shared = shared.clone();
                move || sound::play(&shared, &speaker)
            })
            .expect("spawn the sound thread");
        Self {
            shared,
            workers: vec![worker, sound],
        }
    }

    pub fn set_project(&self, project: Arc<Project>) {
        self.shared.update(|s| s.set_project(project));
    }

    /// Shows another project, stopped at its start.
    pub fn open(&self, project: Arc<Project>, files: Arc<Files>) {
        self.shared.update(|s| {
            s.pause_at(0);
            s.region = None;
            s.files = files;
            s.set_project(project);
        });
    }

    /// Draws again, because files changed.
    pub fn reload(&self) {
        self.shared.update(|s| s.revision += 1);
    }

    /// Grows with every change to what is drawn, so frames can be told from older ones.
    pub fn revision(&self) -> u64 {
        self.shared.lock().revision
    }

    /// Draws at another size, 1 being the composition's. Smaller is faster.
    pub fn set_scale(&self, scale: f64) {
        self.shared.update(|s| {
            s.scale = scale;
            s.revision += 1;
        });
    }

    /// Shows `frame`. Playback goes on from there if it was running.
    pub fn seek(&self, frame: u32) {
        self.shared.update(|s| match s.transport {
            Transport::Paused { .. } => s.pause_at(frame),
            Transport::Playing { rate, .. } => s.play_from(frame, rate),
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
            let frame = s.frame();
            s.pause_at(frame);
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
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

/// What the worker does next.
enum Next {
    Draw {
        frame: u32,
        /// Not moving, so the user can point at what is in the frame.
        still: bool,
        /// From the videos' own files.
        sharp: bool,
        /// Whether the frame counts as normal playback.
        counted: bool,
    },
    Reload,
    Quit,
}

fn run(shared: &Shared, mut show: impl FnMut(Shown)) -> Result<(), Error> {
    let mut draw = FrameRender::live()?;
    loop {
        let (project, files, scale, revision) = {
            let state = shared.lock();
            let (project, files) = (state.project.clone(), state.files.clone());
            (project, files, state.scale, state.revision)
        };
        let next = draw.with_project(&project, &files, scale, |frames| {
            let mut shown: Option<Last> = None;
            let mut before: Option<u32> = None;
            loop {
                let (frame, still, sharp, counted) = match wait(shared, revision, shown) {
                    Next::Draw {
                        frame,
                        still,
                        sharp,
                        counted,
                    } => (frame, still, sharp, counted),
                    other => return Ok(other),
                };
                let sharp = sharp || !frames.has_light(frame);
                let picture = frames.render(frame, sharp)?;
                let cost = picture.cost;
                let boxes = if still {
                    Some(frames.boxes(frame)?)
                } else {
                    None
                };
                show(Shown {
                    picture,
                    boxes,
                    revision,
                    sharp,
                });

                let mut state = shared.lock();
                state.stats.last_cost = cost;
                if counted {
                    state.stats.played += 1;
                    state.stats.behind = state.stats.behind.max(state.behind(frame));
                    if let Some(before) = before {
                        let length = state.span().end - state.span().start;
                        let step = (frame + length).saturating_sub(before) % length;
                        state.stats.dropped += u64::from(step.saturating_sub(1));
                    }
                }
                before = counted.then_some(frame);
                shown = Some(Last {
                    frame,
                    still,
                    sharp,
                    at: Instant::now(),
                });
            }
        })?;
        if matches!(next, Next::Quit) {
            return Ok(());
        }
    }
}

/// The last frame that was shown.
#[derive(Clone, Copy)]
struct Last {
    frame: u32,
    still: bool,
    sharp: bool,
    at: Instant,
}

/// Sleeps until another frame than `shown` is due, the project changes or the engine stops. The
/// frame playback stops at is drawn again, as a still one, and once more if it can be sharper.
fn wait(shared: &Shared, revision: u64, shown: Option<Last>) -> Next {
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
        let same = shown.filter(|s| s.frame == frame && (playing || s.still));
        let rough = same.filter(|s| !playing && !s.sharp);
        let left = rough.map(|s| SHARPEN_AFTER.saturating_sub(s.at.elapsed()));
        if same.is_none() || left == Some(Duration::ZERO) {
            return Next::Draw {
                frame,
                still: !playing,
                sharp: left.is_some(),
                // Other speeds skip frames on purpose, so they are not counted.
                counted: matches!(state.transport, Transport::Playing { rate: 1.0, .. }),
            };
        }
        let nap = if playing {
            Some(Duration::from_millis(1))
        } else {
            left
        };
        state = if let Some(nap) = nap {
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

/// The GPU context of the preview and the pictures it has decoded. They stay when the project
/// changes.
pub struct FrameRender {
    context: Context,
    sources: Sources,
}

impl FrameRender {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            context: preview_context()?,
            sources: Sources::default(),
        })
    }

    /// For what is watched and not kept. A scene that fails shows why in its place, and one that
    /// is not compiled yet is drawn with the code from before.
    pub fn live() -> Result<Self, Error> {
        Ok(Self {
            context: preview_context()?,
            sources: Sources::live(&Arc::default()),
        })
    }

    /// Prepares `project` and lends `f` its frames, drawn at `scale`.
    pub fn with_project<T>(
        &mut self,
        project: &Arc<Project>,
        files: &Arc<Files>,
        scale: f64,
        f: impl FnOnce(&mut dyn Frames) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let scenes = self.sources.of(files).load_scenes(project, scale)?;
        let sources = self.sources.load_pictures(project)?;
        let media = sources.provider(project);
        let options = RenderOptions {
            media: Some(&media),
            override_fps: Some(project.fps as usize),
            scale_resolution: scale,
            ..Default::default()
        };
        with_composition!(project.clone(), &media, scenes.clone(), scale, video => f(&mut Drawing {
            video: &video,
            previewer: Previewer::new(&video, &options)?,
            renderer: SkiaFrameRenderer::new(&self.context),
        }))
    }

    /// Like [`Self::with_project`], on glass instead of a background, for a layer that the app
    /// puts into its own picture.
    pub fn with_layers<T>(
        &mut self,
        project: &Arc<Project>,
        files: &Arc<Files>,
        scale: f64,
        f: impl FnOnce(&mut dyn Frames) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let scenes = self.sources.of(files).load_scenes(project, scale)?;
        let sources = self.sources.load_pictures(project)?;
        let media = sources.provider(project);
        let options = RenderOptions {
            media: Some(&media),
            override_fps: Some(project.fps as usize),
            scale_resolution: scale,
            ..Default::default()
        };
        with_composition!(project.clone(), &media, scenes.clone(), scale, video => {
            let video = Glass(video);
            f(&mut Drawing {
                video: &video,
                previewer: Previewer::new(&video, &options)?,
                renderer: SkiaFrameRenderer::new(&self.context),
            })
        })
    }
}

/// The frames of one project.
pub trait Frames {
    /// Draws a frame. Unless it is `sharp`, videos come from their light copies, if they have one.
    fn render(&mut self, frame: u32, sharp: bool) -> Result<PreviewFrame, Error>;

    /// Whether a frame shows a video that has a light copy.
    fn has_light(&self, frame: u32) -> bool;

    /// Where the clips are in a frame, in drawing order.
    fn boxes(&mut self, frame: u32) -> Result<Vec<ClipBox>, Error>;
}

struct Drawing<'a, 'media, V: Lightened> {
    video: &'a V,
    previewer: Previewer<'a, 'media, V>,
    renderer: SkiaFrameRenderer<'a, Context>,
}

impl<'a, 'media: 'a, V: Lightened> Frames for Drawing<'a, 'media, V> {
    fn render(&mut self, frame: u32, sharp: bool) -> Result<PreviewFrame, Error> {
        let started = Instant::now();
        self.video.set_light(!sharp);
        let picture = self.previewer.render(frame as usize, &mut self.renderer)?;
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
    }

    fn has_light(&self, frame: u32) -> bool {
        self.video.has_light(frame)
    }

    fn boxes(&mut self, frame: u32) -> Result<Vec<ClipBox>, Error> {
        let mut boxes = Vec::new();
        find_clips(self.previewer.svg_tree(frame as usize)?.root(), &mut boxes);
        Ok(boxes)
    }
}

fn find_clips(group: &usvgr::Group, boxes: &mut Vec<ClipBox>) {
    for node in group.children() {
        let usvgr::Node::Group(child) = node else {
            continue;
        };
        match child.id().strip_prefix(CLIP_ID) {
            Some(clip) => {
                let rect = child.abs_bounding_box();
                boxes.push(ClipBox {
                    clip: clip.into(),
                    rect: [rect.x(), rect.y(), rect.width(), rect.height()],
                });
            }
            None => find_clips(child, boxes),
        }
    }
}

#[cfg(test)]
mod tests {
    use emotion_project::{Content, Edit, Size};

    use super::*;

    fn playing(from: u32, since: Instant, rate: f64) -> Transport {
        let clock = Clock::Time(since);
        Transport::Playing { from, clock, rate }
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
            files: Arc::default(),
            revision: 0,
            loud: false,
            run: 0,
            transport: Transport::Paused { frame: 10_000 },
            region: None,
            scale: 1.0,
            stats: PreviewStats::default(),
            error: None,
            quit: false,
        };
        assert_eq!(state.frame(), 299);
    }
    #[test]
    fn boxes_follow_the_clips_at_every_size_and_scale() {
        let mut project = Project::demo();
        let mut draw = FrameRender::new().unwrap();
        for size in Size::ALL {
            project.apply(Edit::SetSize { size }).unwrap();
            let [width, height] = size.pixels();
            for scale in [1.0, 0.5] {
                let project = Arc::new(project.clone());
                let (picture, boxes) = draw
                    .with_project(&project, &Arc::default(), scale, |f| {
                        Ok((f.render(75, true)?, f.boxes(75)?))
                    })
                    .unwrap();
                // fframes rounds to even sizes.
                for (side, full) in [(picture.width, width), (picture.height, height)] {
                    assert!((f64::from(side) - f64::from(full) * scale).abs() <= 1.0);
                }

                let order: Vec<&str> = boxes.iter().map(|b| b.clip.as_str()).collect();
                let drawn: Vec<&str> = project.visible_at(75).map(|c| c.id.as_str()).collect();
                assert_eq!(order, drawn);
                let find = |id: &str| boxes.iter().find(|b| b.clip == id).unwrap().rect;

                // A rectangle is where the document says.
                let clip = project.clip("tile-10").unwrap();
                let [dx, dy] = clip.offset_at(75);
                let Content::Rect {
                    x,
                    y,
                    width: w,
                    height: h,
                    ..
                } = clip.content
                else {
                    unreachable!()
                };
                for (a, b) in find("tile-10").into_iter().zip([x + dx, y + dy, w, h]) {
                    assert!((a - b).abs() < 0.1, "{a} {b}");
                }
                // Text is set around its middle.
                let [x, _, w, h] = find("title");
                assert!((x + w / 2.0 - width as f32 / 2.0).abs() < 1.0);
                assert!(w > 900.0 && h > 100.0, "{w} {h}");
            }
        }
    }
}
