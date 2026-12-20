//! `--timeline-test`: moves a timeline of 200 clips by itself, one step per frame, and prints
//! how evenly the frames reached the screen. Nothing it does is saved.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use emotion_project::{Clip, Content, Project, Track};
use rune::{PresentedOutcome, Tx};

use crate::studio::Studio;
use crate::timeline::TRACK;

const TRACKS: u32 = 10;
const CLIPS: u32 = 20;
/// Frames each motion lasts.
const STEPS: u32 = 300;
/// Frames to wait for the window to settle.
const SETTLE: u32 = 60;

#[derive(Default)]
pub struct Bench {
    at: u32,
    shown: BTreeMap<&'static str, Vec<Instant>>,
}

impl Bench {
    /// Ten tracks of twenty clips, each with a picture of its own.
    pub fn project() -> Project {
        let track = |t: u32| Track {
            id: format!("track-{t}"),
            name: format!("Track {t}"),
            ..Track::default()
        };
        let clip = |t: u32, c: u32| Clip {
            id: format!("clip-{t}-{c}"),
            track: format!("track-{t}"),
            label: format!("Scene {t}.{c} opening shot"),
            start: c * 90,
            duration: 60 + (t * 7 + c * 5) % 30,
            content: Content::Rect {
                x: 60.0 * c as f32,
                y: 80.0 * t as f32,
                width: 700.0,
                height: 400.0,
                radius: 40.0,
                fill: ["#4f46e5", "#db2777", "#0ea5e9"][(t + c) as usize % 3].into(),
            },
            motion: [[0.0; 2]; 2],
            fade: [0, 0],
        };
        Project {
            duration: CLIPS * 90,
            tracks: (0..TRACKS).map(track).collect(),
            clips: (0..TRACKS)
                .flat_map(|t| (0..CLIPS).map(move |c| clip(t, c)))
                .collect(),
            ..Project::new("Timeline test")
        }
    }

    /// Runs the next step and quits after the last. Called by `poll`.
    pub fn step(s: &mut Studio, tx: &mut Tx) -> bool {
        let Some(bench) = &mut s.bench else {
            return false;
        };
        let at = bench.at;
        bench.at += 1;
        let Some(step) = at.checked_sub(SETTLE) else {
            tx.wake_after(Duration::from_millis(1));
            return true;
        };
        let (timeline, project) = (&mut s.timeline, s.history.project());
        let (name, i) = (step / STEPS, step % STEPS);
        let name = match name {
            0 => {
                if i == 0 {
                    timeline.zoom(3.0, 0.0);
                }
                timeline.pan(if i < STEPS / 2 { -9.0 } else { 9.0 }, 0.0);
                "scroll"
            }
            1 => {
                if i == 0 {
                    // Starts with all clips in view, the worst case.
                    timeline.zoom_to_fit();
                }
                let out = (i / 75) % 2 == 1;
                timeline.zoom(if out { 1.0 / 1.03 } else { 1.03 }, 400.0);
                "zoom"
            }
            2 => {
                if i == 0 {
                    timeline.zoom_to_fit();
                    let clip = &project.clips[TRACKS as usize * CLIPS as usize / 2 + 5];
                    let x = timeline.camera().x(clip.start) + 20.0;
                    // The middle track, counted from the top.
                    timeline.press(x, 4.5 * TRACK, false, project);
                }
                let y = ((i / 40) as f32 % 5.0 + 0.5) * TRACK;
                timeline.drag_to(100.0 + (i * 3 % 400) as f32, y, false, project);
                "drag"
            }
            _ => {
                timeline.cancel_drag();
                bench.report();
                s.bench = None;
                tx.quit();
                return false;
            }
        };
        tx.instant();
        tx.after_presented(move |s: &mut Studio, outcome, _| {
            if let (Some(bench), PresentedOutcome::Presented(Some(at))) = (&mut s.bench, outcome) {
                bench.shown.entry(name).or_default().push(at);
            }
        });
        tx.wake_after(Duration::from_millis(1));
        true
    }

    fn report(&self) {
        for (name, shown) in &self.shown {
            let mut gaps: Vec<f64> = shown
                .windows(2)
                .map(|w| (w[1] - w[0]).as_secs_f64() * 1000.0)
                .collect();
            gaps.sort_by(f64::total_cmp);
            let late = gaps.iter().filter(|gap| **gap > 25.0).count();
            let at = |q: f64| {
                let index = (gaps.len().saturating_sub(1) as f64 * q) as usize;
                gaps.get(index).copied().unwrap_or_default()
            };
            println!(
                "{name}: {} frames shown, {late} late; gap p50 {:.1} p95 {:.1} max {:.1} ms",
                shown.len(),
                at(0.5),
                at(0.95),
                at(1.0)
            );
        }
    }
}
