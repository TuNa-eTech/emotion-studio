//! What timeline gestures do to clips. Nothing here changes a document: the results are
//! placements to draw while a drag lasts, and edits to apply when it ends.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use crate::{Clip, Edit, Placement, Project};

/// A drag on the timeline. `by` is in frames and may go too far: [`Project::place`] limits it.
#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    /// Moves clips together, `up` tracks towards the top of the picture.
    Move {
        clips: BTreeSet<String>,
        by: i64,
        up: i64,
    },
    /// Moves a clip's first frame. With `ripple` the clip stays where it is and gets shorter,
    /// and the clips after it on its track follow.
    TrimStart { clip: String, by: i64, ripple: bool },
    /// Moves a clip's end. With `ripple` the clips after it follow.
    TrimEnd { clip: String, by: i64, ripple: bool },
}

impl Project {
    /// Where a gesture puts every clip it touches. Clips on locked tracks stay.
    pub fn place(&self, gesture: &Gesture) -> BTreeMap<String, Placement> {
        match gesture {
            Gesture::Move { clips, by, up } => self.place_moved(clips, *by, *up),
            Gesture::TrimStart { clip, by, ripple } => self.place_trimmed(clip, |clip| {
                let by = (*by).clamp(-i64::from(clip.start), i64::from(clip.duration) - 1);
                let start = if *ripple { 0 } else { by };
                (start, -by, if *ripple { -by } else { 0 })
            }),
            Gesture::TrimEnd { clip, by, ripple } => self.place_trimmed(clip, |clip| {
                let by = (*by).max(1 - i64::from(clip.duration));
                (0, by, if *ripple { by } else { 0 })
            }),
        }
    }

    fn place_moved(&self, ids: &BTreeSet<String>, by: i64, up: i64) -> BTreeMap<String, Placement> {
        let moved: Vec<(&Clip, i64)> = self
            .clips
            .iter()
            .filter(|c| ids.contains(&c.id) && !self.is_locked(&c.track))
            .filter_map(|c| Some((c, self.track_index(&c.track)? as i64)))
            .collect();
        let Some(first) = moved.iter().map(|(c, _)| i64::from(c.start)).min() else {
            return BTreeMap::new();
        };
        let by = by.max(-first);
        let target = |index: i64| {
            let track = self.tracks.get(usize::try_from(index + up).ok()?)?;
            (!track.locked).then_some(track.id.as_str())
        };
        // The group keeps its shape, so one clip without a track to go to keeps all of them.
        let changes_track = moved.iter().all(|(_, index)| target(*index).is_some());
        moved
            .into_iter()
            .map(|(clip, index)| {
                let track = match target(index) {
                    Some(track) if changes_track => track,
                    _ => &clip.track,
                };
                (clip.id.clone(), shifted(clip, track, by, 0))
            })
            .collect()
    }

    /// `change` gives how far the start, the duration and the clips behind move.
    fn place_trimmed(
        &self,
        id: &str,
        change: impl FnOnce(&Clip) -> (i64, i64, i64),
    ) -> BTreeMap<String, Placement> {
        let Some(clip) = self.clip(id).filter(|c| !self.is_locked(&c.track)) else {
            return BTreeMap::new();
        };
        let (start, duration, behind) = change(clip);
        let mut placed = BTreeMap::new();
        if behind != 0 {
            let end = clip.end();
            for other in self.clips.iter().filter(|c| c.track == clip.track) {
                if other.start >= end && other.id != clip.id {
                    let to = shifted(other, &other.track, behind, 0);
                    placed.insert(other.id.clone(), to);
                }
            }
        }
        let to = shifted(clip, &clip.track, start, duration);
        placed.insert(clip.id.clone(), to);
        placed
    }

    /// The edits that make a gesture's placements real.
    pub fn placing(placed: BTreeMap<String, Placement>) -> impl Iterator<Item = Edit> {
        placed
            .into_iter()
            .map(|(clip, to)| Edit::Place { clip, to })
    }

    /// Removes clips. With `ripple` the clips behind them close the gaps this opens.
    pub fn removing(&self, ids: &BTreeSet<String>, ripple: bool) -> Vec<Edit> {
        let mut edits: Vec<Edit> = ids
            .iter()
            .map(|clip| Edit::Remove { clip: clip.clone() })
            .collect();
        if !ripple {
            return edits;
        }
        for track in &self.tracks {
            let on_track = || self.clips.iter().filter(|c| c.track == track.id);
            let spans = |removed: bool| {
                let spans = on_track().filter(|c| ids.contains(&c.id) == removed);
                joined(spans.map(|c| c.start..c.end()).collect())
            };
            let gaps = without(spans(true), &spans(false));
            for clip in on_track().filter(|c| !ids.contains(&c.id)) {
                let before = gaps.iter().take_while(|gap| gap.start < clip.start);
                let by: u32 = before.map(|gap| gap.end - gap.start).sum();
                if by > 0 {
                    edits.push(Edit::Place {
                        clip: clip.id.clone(),
                        to: shifted(clip, &clip.track, -i64::from(by), 0),
                    });
                }
            }
        }
        edits
    }

    /// Closes the gap of `track` at `frame`. `None` when a clip is there, or nothing follows.
    pub fn closing_gap(&self, track: &str, frame: u32) -> Option<Vec<Edit>> {
        let clips = || self.clips.iter().filter(|c| c.track == track);
        if clips().any(|c| c.contains(frame)) {
            return None;
        }
        let from = clips().map(Clip::end).filter(|end| *end <= frame).max();
        let to = clips().map(|c| c.start).filter(|s| *s > frame).min()?;
        let by = i64::from(to - from.unwrap_or(0));
        let behind = clips().filter(|c| c.start >= to);
        let edits = behind.map(|clip| Edit::Place {
            clip: clip.id.clone(),
            to: shifted(clip, track, -by, 0),
        });
        Some(edits.collect())
    }

    pub fn clip(&self, id: &str) -> Option<&Clip> {
        self.clips.iter().find(|c| c.id == id)
    }

    pub fn track_index(&self, id: &str) -> Option<usize> {
        self.tracks.iter().position(|t| t.id == id)
    }

    pub fn is_locked(&self, track: &str) -> bool {
        self.tracks.iter().any(|t| t.id == track && t.locked)
    }

    /// Ids no clip or track has: `clip-1`, `clip-2`...
    pub fn free_ids(&self, kind: &'static str) -> impl Iterator<Item = String> + use<> {
        let taken: BTreeSet<String> = (self.clips.iter().map(|c| c.id.clone()))
            .chain(self.tracks.iter().map(|t| t.id.clone()))
            .collect();
        (1..)
            .map(move |n| format!("{kind}-{n}"))
            .filter(move |id| !taken.contains(id))
    }
}

fn shifted(clip: &Clip, track: &str, start: i64, duration: i64) -> Placement {
    let add = |value: u32, by: i64| {
        let sum = i64::from(value).saturating_add(by);
        // Half the range, so that start and duration still add up.
        sum.clamp(0, i64::from(u32::MAX / 2)) as u32
    };
    Placement {
        track: track.into(),
        start: add(clip.start, start),
        duration: add(clip.duration, duration).max(1),
    }
}

/// Sorts spans and merges those that touch.
fn joined(mut spans: Vec<Range<u32>>) -> Vec<Range<u32>> {
    spans.sort_by_key(|s| s.start);
    let mut out: Vec<Range<u32>> = Vec::new();
    for span in spans {
        match out.last_mut() {
            Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
            _ => out.push(span),
        }
    }
    out
}

/// The parts of `spans` that `cover` leaves free. Both are sorted and do not overlap.
fn without(spans: Vec<Range<u32>>, cover: &[Range<u32>]) -> Vec<Range<u32>> {
    let mut out = Vec::new();
    for mut span in spans {
        for over in cover {
            if over.end <= span.start || over.start >= span.end {
                continue;
            }
            if over.start > span.start {
                out.push(span.start..over.start);
            }
            span.start = over.end.min(span.end);
        }
        if !span.is_empty() {
            out.push(span);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Content, Track};

    /// Tracks `a` (bottom) and `b`, with clips given as id, track, start and end.
    fn project(clips: &[(&str, &str, u32, u32)]) -> Project {
        let mut project = Project::new("test");
        let track = |id: &str| Track {
            id: id.into(),
            ..Track::default()
        };
        project.tracks = vec![track("a"), track("b")];
        project.clips = clips
            .iter()
            .map(|(id, track, start, end)| Clip {
                id: (*id).into(),
                track: (*track).into(),
                label: String::new(),
                start: *start,
                duration: end - start,
                content: Content::Glow {
                    x: 0.0,
                    y: 0.0,
                    radius: 1.0,
                    color: "#fff".into(),
                },
                motion: [[0.0; 2]; 2],
                fade: [0, 0],
            })
            .collect();
        project
    }

    fn ids(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    /// Clips as id, track, start and end, after `edits`.
    fn after(project: &Project, edits: Vec<Edit>) -> Vec<(String, String, u32, u32)> {
        let mut project = project.clone();
        for edit in edits {
            project.apply(edit).unwrap();
        }
        let clips = project.clips.into_iter();
        clips
            .map(|c| (c.id.clone(), c.track.clone(), c.start, c.end()))
            .collect()
    }

    fn row(id: &str, track: &str, start: u32, end: u32) -> (String, String, u32, u32) {
        (id.into(), track.into(), start, end)
    }

    fn dragged(project: &Project, gesture: Gesture) -> Vec<(String, String, u32, u32)> {
        after(project, Project::placing(project.place(&gesture)).collect())
    }

    #[test]
    fn a_group_moves_together_and_stops_at_the_start() {
        let p = project(&[("x", "a", 10, 20), ("y", "a", 30, 40), ("z", "b", 0, 5)]);
        let clips = ids(&["x", "y"]);
        let moved = dragged(
            &p,
            Gesture::Move {
                clips,
                by: -25,
                up: 1,
            },
        );
        let z = row("z", "b", 0, 5);
        assert_eq!(moved, [row("x", "b", 0, 10), row("y", "b", 20, 30), z]);
    }

    #[test]
    fn a_group_with_no_track_to_go_to_stays_on_its_tracks() {
        let p = project(&[("x", "a", 10, 20), ("y", "b", 10, 20)]);
        let clips = ids(&["x", "y"]);
        let moved = dragged(
            &p,
            Gesture::Move {
                clips,
                by: 5,
                up: 1,
            },
        );
        assert_eq!(moved, [row("x", "a", 15, 25), row("y", "b", 15, 25)]);
    }

    #[test]
    fn clips_on_locked_tracks_do_not_move_and_take_no_others() {
        let mut p = project(&[("x", "a", 10, 20), ("y", "b", 10, 20)]);
        p.tracks[1].locked = true;
        let clips = ids(&["x", "y"]);
        let moved = dragged(
            &p,
            Gesture::Move {
                clips,
                by: 5,
                up: 1,
            },
        );
        assert_eq!(moved, [row("x", "a", 15, 25), row("y", "b", 10, 20)]);
    }

    #[test]
    fn trimming_keeps_one_frame_and_ripple_takes_the_rest_along() {
        let p = project(&[("x", "a", 10, 20), ("y", "a", 25, 30), ("z", "b", 25, 30)]);
        let clip = || "x".to_owned();
        let z = || row("z", "b", 25, 30);
        let start = |by, ripple| {
            dragged(
                &p,
                Gesture::TrimStart {
                    clip: clip(),
                    by,
                    ripple,
                },
            )
        };
        let end = |by, ripple| {
            dragged(
                &p,
                Gesture::TrimEnd {
                    clip: clip(),
                    by,
                    ripple,
                },
            )
        };

        assert_eq!(
            start(4, false),
            [row("x", "a", 14, 20), row("y", "a", 25, 30), z()]
        );
        assert_eq!(start(-50, false)[0], row("x", "a", 0, 20));
        assert_eq!(start(50, false)[0], row("x", "a", 19, 20));
        assert_eq!(
            start(4, true),
            [row("x", "a", 10, 16), row("y", "a", 21, 26), z()]
        );

        assert_eq!(
            end(3, false),
            [row("x", "a", 10, 23), row("y", "a", 25, 30), z()]
        );
        assert_eq!(end(-50, false)[0], row("x", "a", 10, 11));
        assert_eq!(
            end(3, true),
            [row("x", "a", 10, 23), row("y", "a", 28, 33), z()]
        );
    }

    #[test]
    fn removing_with_ripple_closes_only_the_gap_it_opens() {
        let p = project(&[
            ("x", "a", 0, 10),
            ("cut", "a", 10, 20),
            ("over", "a", 15, 18),
            ("y", "a", 25, 30),
            ("z", "b", 25, 30),
        ]);
        let left = after(&p, p.removing(&ids(&["cut"]), true));
        // 10..15 and 18..20 become free, so `over` moves by 5 and `y` by 7.
        assert_eq!(
            left,
            [
                row("x", "a", 0, 10),
                row("over", "a", 10, 13),
                row("y", "a", 18, 23),
                row("z", "b", 25, 30)
            ]
        );
        let left = after(&p, p.removing(&ids(&["cut"]), false));
        assert_eq!(left[2], row("y", "a", 25, 30));
    }

    #[test]
    fn closing_a_gap_moves_everything_behind_it() {
        let p = project(&[("x", "a", 5, 10), ("y", "a", 20, 30), ("z", "a", 40, 50)]);
        let closed = after(&p, p.closing_gap("a", 12).unwrap());
        assert_eq!(
            closed,
            [
                row("x", "a", 5, 10),
                row("y", "a", 10, 20),
                row("z", "a", 30, 40)
            ]
        );
        let first = after(&p, p.closing_gap("a", 0).unwrap());
        assert_eq!(first[0], row("x", "a", 0, 5));
        assert_eq!(p.closing_gap("a", 25), None, "a clip is there");
        assert_eq!(p.closing_gap("a", 60), None, "nothing follows");
        assert_eq!(p.closing_gap("b", 0), None, "an empty track");
    }
}
