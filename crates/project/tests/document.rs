//! Checks on the saved form of a project and on clip edits, over generated inputs.

use emotion_project::{Placement, Project};
use proptest::prelude::*;

/// The JSON form is what saved projects will contain. A change to this snapshot breaks old files:
/// review it with `cargo insta review` and add a migration if needed.
#[test]
fn the_demo_project_saves_as_this_json() {
    insta::assert_json_snapshot!(Project::demo());
}

proptest! {
    #[test]
    fn a_placed_clip_shows_exactly_where_it_was_placed(
        clip in 0..Project::demo().clips.len(),
        track in 0..Project::demo().tracks.len(),
        start in 0u32..600,
        duration in 1u32..300,
    ) {
        let mut project = Project::demo();
        let id = project.clips[clip].id.clone();
        let track = project.tracks[track].id.clone();
        project.place_clip(&id, Placement { track: track.clone(), start, duration });

        let placed = project.clips.iter().find(|c| c.id == id).unwrap();
        prop_assert_eq!((&placed.track, placed.start, placed.duration), (&track, start, duration));
        if start > 0 {
            prop_assert!(!project.visible_at(start - 1).any(|c| c.id == id));
        }
        prop_assert!(project.visible_at(start).any(|c| c.id == id));
        prop_assert!(project.visible_at(start + duration - 1).any(|c| c.id == id));
        prop_assert!(!project.visible_at(start + duration).any(|c| c.id == id));
    }

    #[test]
    fn opacity_and_offset_stay_in_range(frame in 0u32..1000) {
        let project = Project::demo();
        for clip in &project.clips {
            let opacity = clip.opacity_at(frame);
            prop_assert!((0.0..=1.0).contains(&opacity), "{} at {frame}: {opacity}", clip.id);
            let [x, y] = clip.offset_at(frame);
            prop_assert!(x.is_finite() && y.is_finite());
        }
    }
}
