//! Phase 0 spike: a timeline that draws its own clips, with names and thumbnails, on top of Rune's
//! `TimelineState` (snapping, zoom, hit tests and drags).
//!
//! ```sh
//! cargo run --release -p emotion-studio --example timeline             # try it by hand
//! cargo run --release -p emotion-studio --example timeline -- --bench  # frame pacing in a window
//! cargo run --release -p emotion-studio --example timeline -- --cpu    # time spent per frame
//! ```

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use rune::image::Pixels;
use rune::{
    App, AppSpec, Color, Cursor, Cx, Drag, El, Env, Phase, PresentedOutcome, TextStyle, Tx, col,
    el, row, text,
};
use rune_kit::Kit;
use rune_kit::timeline::{
    ClipId, TimelineClip, TimelineDragKind, TimelineHit, TimelineState, TimelineTrack,
};

const SIZE: (f32, f32) = (1440.0, 640.0);
const TRACKS: usize = 10;
const CLIPS_PER_TRACK: usize = 20;
const TRACK: f32 = 56.0;
const HEADER: f32 = 96.0;
const RULER: f32 = 28.0;
const BAND: f32 = 16.0;
const PAD: f32 = 4.0;
const THUMB: f32 = 57.0;
const FPS: f64 = 30.0;

struct Spike {
    timeline: TimelineState,
    thumbs: Vec<Pixels>,
    bench: Option<Bench>,
}

impl Spike {
    fn new() -> Self {
        let mut timeline = TimelineState::new().with_fps(FPS).with_px_per_frame(1.2);
        timeline.set_viewport_size([SIZE.0 - HEADER, SIZE.1 - RULER]);
        let mut random = 7_u32;
        let mut next = |from: u32, to: u32| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            from + (random >> 16) % (to - from)
        };
        for t in 0..TRACKS {
            timeline.add_track(
                TimelineTrack::new(format!("t{t}"), format!("Track {}", t + 1))
                    .height(TRACK)
                    .allow_overlap(true),
            );
            let mut at = 0;
            for c in 0..CLIPS_PER_TRACK {
                at += i64::from(next(0, 24));
                let length = i64::from(next(30, 260));
                timeline.add_clip(
                    TimelineClip::new(format!("{t}-{c}"), format!("t{t}"), at, length)
                        .label(format!("Scene {}.{} opening shot", t + 1, c + 1)),
                );
                at += length;
            }
        }
        Self {
            timeline,
            thumbs: (0..24).map(thumbnail).collect(),
            bench: None,
        }
    }

    fn with_bench() -> Self {
        Self {
            bench: Some(Bench::default()),
            ..Self::new()
        }
    }

    fn poll(&mut self, _: f64, tx: &mut Tx) -> bool {
        let Some(bench) = &mut self.bench else {
            return false;
        };
        let Some(step) = bench.step() else {
            bench.report();
            tx.quit();
            return false;
        };
        step.apply(&mut self.timeline);
        tx.instant();
        tx.after_presented(move |s: &mut Self, outcome, _| {
            if let (Some(bench), PresentedOutcome::Presented(Some(at))) = (&mut s.bench, outcome) {
                bench.shown.entry(step.name()).or_default().push(at);
            }
        });
        tx.wake_after(Duration::from_millis(1));
        true
    }

    fn drag(&mut self, drag: &Drag, tx: &mut Tx) {
        let tl = &mut self.timeline;
        match drag.phase {
            Phase::Down => {
                let (clip_id, kind) = match tl.hit_test(drag.start_x, drag.start_y) {
                    TimelineHit::ClipTrimStart { clip_id, .. } => (
                        clip_id.clone(),
                        TimelineDragKind::TrimStart {
                            clip_id,
                            ripple: false,
                        },
                    ),
                    TimelineHit::ClipTrimEnd { clip_id, .. } => (
                        clip_id.clone(),
                        TimelineDragKind::TrimEnd {
                            clip_id,
                            ripple: false,
                        },
                    ),
                    TimelineHit::ClipBody {
                        clip_id, track_id, ..
                    } => (
                        clip_id.clone(),
                        TimelineDragKind::Move {
                            clip_id,
                            target_track_id: track_id,
                        },
                    ),
                    TimelineHit::TrackEmpty { .. } | TimelineHit::Empty { .. } => {
                        tl.clear_selection();
                        return;
                    }
                };
                tl.select_clip(&clip_id, drag.press_mods().cmd);
                let anchor = tl.x_to_frame(drag.start_x);
                let _ = tl.begin_drag(kind, anchor);
            }
            Phase::Move => {
                let delta = f64::from(drag.dx) / tl.px_per_frame();
                let track = tl.track_at_y(drag.start_y + drag.dy).map(|t| t.id.clone());
                tl.preview_drag(delta, track, tx.mods().alt, None);
            }
            Phase::Up if drag.cancelled() => {
                tl.cancel_interaction(tx);
            }
            Phase::Up => {
                tl.commit_drag();
            }
        }
        tx.instant();
    }
}

fn view(s: &Spike, cx: &mut Cx<Spike>) -> El {
    let k = Kit::neutral(false);
    let (width, height) = cx.window_size();
    let lanes = [(width - HEADER).max(1.0), (height - RULER).max(1.0)];
    s.timeline.set_viewport_size(lanes);
    let playhead = s.timeline.frame_to_x(s.timeline.playhead() as f64);
    row()
        .w_full()
        .h_full()
        .fill(k.c.bg_base)
        .child(headers(s, &k))
        .child(
            col()
                .w(lanes[0])
                .h_full()
                .child(ruler(s, lanes[0], &k))
                .child(self::lanes(s, lanes, &k))
                .child(
                    el().key("playhead")
                        .absolute(playhead, 0.0)
                        .size(2.0, height)
                        .fill(k.c.icon_accent),
                ),
        )
}

fn headers(s: &Spike, k: &Kit) -> El {
    let names = s.timeline.tracks().iter().enumerate().map(|(i, track)| {
        row()
            .key(format!("header-{i}"))
            .absolute(0.0, RULER + i as f32 * TRACK - s.timeline.scroll_y())
            .size(HEADER, TRACK)
            .px(12.0)
            .items_center()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
            .child(
                text(track.name.clone())
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            )
    });
    el().key("headers")
        .w(HEADER)
        .h_full()
        .clip_soft(0.0)
        .children(names)
}

fn ruler(s: &Spike, width: f32, k: &Kit) -> El {
    let ticks = s
        .timeline
        .visible_ruler_ticks()
        .into_iter()
        .filter(|tick| tick.major && tick.x > -40.0 && tick.x < width)
        .map(|tick| {
            let seconds = tick.frame as f64 / FPS;
            text(format!(
                "{:02}:{:04.1}",
                (seconds / 60.0) as u32,
                seconds % 60.0
            ))
            .key(format!("tick-{}", tick.frame))
            .absolute(tick.x + 4.0, 8.0)
            .font(TextStyle::new(11.0, 400.0))
            .color(k.c.text_muted)
        });
    el().key("ruler")
        .size(width, RULER)
        .clip_soft(0.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .on_drag(|s: &mut Spike, drag: &mut Drag, tx: &mut Tx| {
            let frame = s.timeline.x_to_frame(drag.start_x + drag.dx);
            s.timeline.set_playhead(frame.max(0));
            tx.instant();
        })
        .children(ticks)
}

fn lanes(s: &Spike, size: [f32; 2], k: &Kit) -> El {
    let tl = &s.timeline;
    let tops: BTreeMap<&str, usize> = tl
        .tracks()
        .iter()
        .enumerate()
        .map(|(i, track)| (track.id.as_str(), i))
        .collect();
    let moved: BTreeMap<ClipId, _> = tl
        .active_preview()
        .map(|preview| preview.all_diffs())
        .unwrap_or_default()
        .into_iter()
        .map(|diff| (diff.clip_id.clone(), diff))
        .collect();
    let rows = (0..tl.tracks().len()).map(|i| {
        el().key(format!("lane-{i}"))
            .absolute(0.0, i as f32 * TRACK - tl.scroll_y())
            .size(size[0], TRACK)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
    });
    let clips = tl.clips().iter().filter_map(|clip| {
        let (track, start, length) = match moved.get(&clip.id) {
            Some(diff) => (&diff.after_track_id, diff.after_start, diff.after_duration),
            None => (&clip.track_id, clip.start, clip.duration),
        };
        let left = tl.frame_to_x(start as f64);
        let width = (length as f64 * tl.px_per_frame()) as f32;
        let top = tops[track.as_str()] as f32 * TRACK - tl.scroll_y();
        let seen = left < size[0] && left + width > 0.0 && top < size[1] && top + TRACK > 0.0;
        seen.then(|| draw_clip(s, clip, [left, top + PAD, width - 1.0], size[0], k))
    });
    el().key("lanes")
        .size(size[0], size[1])
        .clip_soft(0.0)
        .cursor(Cursor::Grab)
        .on_drag(|s: &mut Spike, drag: &mut Drag, tx: &mut Tx| s.drag(drag, tx))
        .on_wheel(|s: &mut Spike, event, tx| s.timeline.handle_wheel(event, tx))
        .on_magnify(|s: &mut Spike, event, tx| s.timeline.handle_magnify(event, tx))
        .children(rows)
        .children(clips)
}

fn draw_clip(s: &Spike, clip: &TimelineClip, at: [f32; 3], lane: f32, k: &Kit) -> El {
    let [left, top, width] = at;
    let width = width.max(2.0);
    let height = TRACK - PAD * 2.0;
    let selected = s.timeline.is_clip_selected(&clip.id);
    let key = clip.id.as_str();
    // Only the thumbnails in view: a long clip zoomed in would have hundreds.
    let first = (-left / THUMB).floor().max(0.0) as usize;
    let last = ((lane - left).min(width) / THUMB).ceil().max(0.0) as usize;
    let seed = clip.start as usize;
    let strip = (first..last).map(|i| {
        el().key(format!("{key}-{i}"))
            .absolute(i as f32 * THUMB, BAND)
            .size(THUMB, height - BAND)
            .pixels(&s.thumbs[(seed + i) % s.thumbs.len()])
    });
    let mut clip_el = el()
        .key(key)
        .label(clip.label.clone())
        .absolute(left, top)
        .size(width, height)
        .radius(8.0)
        .clip_rounded(8.0)
        .fill(Color::BLACK)
        .children(strip);
    if width > 28.0 {
        // The name stays in view while the clip is scrolled past the left edge. The clip cuts it
        // off: `truncate` would lay the text out again at every zoom step.
        let inset = (-left).max(0.0) + 8.0;
        clip_el = clip_el.child(
            text(clip.label.clone())
                .key(format!("{key}-name"))
                .absolute(inset, 1.0)
                .font(TextStyle::new(10.0, 600.0))
                .color(Color::WHITE),
        );
    }
    if selected {
        clip_el = clip_el.border(2.0, k.c.icon_accent);
    }
    clip_el
}

fn thumbnail(index: u32) -> Pixels {
    let (w, h) = (114, 64);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend([
                (index * 10 + x) as u8,
                (y * 3) as u8,
                (200 - index * 6) as u8,
                255,
            ]);
        }
    }
    Pixels::from_rgba(w, h, rgba)
}

/// Moves the timeline by itself, one step per frame, and notes when each frame was shown.
#[derive(Default)]
struct Bench {
    at: u32,
    shown: BTreeMap<&'static str, Vec<Instant>>,
}

#[derive(Clone, Copy)]
enum Step {
    Settle,
    Scroll,
    Zoom(u32),
    Drag(u32),
}

const STEPS: u32 = 300;

impl Step {
    fn at(index: u32) -> Option<Self> {
        match index {
            0..60 => Some(Self::Settle),
            i if i < 60 + STEPS => Some(Self::Scroll),
            i if i < 60 + STEPS * 2 => Some(Self::Zoom(i - 60 - STEPS)),
            i if i < 60 + STEPS * 3 => Some(Self::Drag(i - 60 - STEPS * 2)),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Settle => "settle",
            Self::Scroll => "scroll",
            Self::Zoom(_) => "zoom",
            Self::Drag(_) => "drag",
        }
    }

    fn apply(self, tl: &mut TimelineState) {
        match self {
            Self::Settle => {}
            Self::Scroll => {
                tl.pan_by_px(-9.0, 0.0);
            }
            Self::Zoom(i) => {
                if i == 0 {
                    // Starts with all 200 clips in view, the worst case.
                    tl.fit_content(12.0);
                }
                let out = (i / 75) % 2 == 1;
                tl.zoom_around_x(if out { 1.0 / 1.03 } else { 1.03 }, 400.0);
            }
            Self::Drag(i) => {
                if i == 0 {
                    tl.fit_content(12.0);
                    let clip_id = ClipId::new("4-9");
                    tl.select_clip(&clip_id, false);
                    let target_track_id = tl.tracks()[4].id.clone();
                    let kind = TimelineDragKind::Move {
                        clip_id,
                        target_track_id,
                    };
                    tl.begin_drag(kind, 0).expect("the clip exists");
                }
                let track = tl.tracks()[(i as usize / 40) % TRACKS].id.clone();
                let delta = f64::from(i * 3 % 400) / tl.px_per_frame();
                tl.preview_drag(delta, Some(track), false, None);
            }
        }
    }
}

impl Bench {
    fn step(&mut self) -> Option<Step> {
        let step = Step::at(self.at);
        self.at += 1;
        step
    }

    fn report(&self) {
        for (name, shown) in self.shown.iter().filter(|(name, _)| **name != "settle") {
            let mut gaps: Vec<Duration> = shown.windows(2).map(|w| w[1] - w[0]).collect();
            let late = gaps.iter().filter(|gap| ms(**gap) > 25.0).count();
            println!(
                "{name}: {} frames shown, {late} late; gap {}",
                shown.len(),
                spread(&mut gaps)
            );
        }
    }
}

/// Time the UI thread spends on a frame (state, view, layout, paint list), without a window.
fn measure_cpu() {
    let spec = AppSpec::<Spike> {
        poll: Some(Spike::poll),
        ..AppSpec::new("Timeline spike", SIZE, Spike::with_bench, view)
    };
    let mut runtime = App::new(spec).headless_runtime(SIZE, Env::new(false, 2.0));
    let mut costs: BTreeMap<&str, Vec<Duration>> = BTreeMap::new();
    for index in 0.. {
        let Some(step) = Step::at(index) else { break };
        let started = Instant::now();
        runtime.frame(1.0 / 60.0);
        costs
            .entry(step.name())
            .or_default()
            .push(started.elapsed());
    }
    for (name, mut costs) in costs {
        println!("{name}: {}", spread(&mut costs));
    }
}

fn spread(times: &mut [Duration]) -> String {
    if times.is_empty() {
        return "nothing measured".into();
    }
    times.sort();
    let at = |q: f64| ms(times[((times.len() - 1) as f64 * q) as usize]);
    format!(
        "p50 {:.2} p95 {:.2} p99 {:.2} max {:.2} ms",
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0)
    )
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn main() {
    let has = |flag: &str| std::env::args().any(|arg| arg == flag);
    if has("--cpu") {
        return measure_cpu();
    }
    let init = if has("--bench") {
        Spike::with_bench
    } else {
        Spike::new
    };
    rune::run(AppSpec::<Spike> {
        poll: Some(Spike::poll),
        ..AppSpec::new("Timeline spike", SIZE, init, view)
    });
}
