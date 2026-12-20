//! Builds the timeline widget's state from a project.

use emotion_project::{Content, Project};
use rune_kit::timeline::{ClipTone, TimelineClip, TimelineState, TimelineTrack};

pub fn from_project(project: &Project) -> TimelineState {
    let mut timeline = TimelineState::new()
        .with_fps(f64::from(project.fps))
        .with_px_per_frame(3.4);
    // The widget lists tracks top down, the project bottom up.
    for track in project.tracks.iter().rev() {
        // A project may stack clips on one track; the widget refuses that by default.
        timeline.add_track(
            TimelineTrack::new(track.id.as_str(), track.name.as_str())
                .allow_overlap(true)
                .locked(track.locked)
                .muted(track.muted),
        );
    }
    for clip in &project.clips {
        let tone = match clip.content {
            Content::Rect { .. } => ClipTone::Accent,
            Content::Glow { .. } => ClipTone::Neutral,
            Content::Text { .. } => ClipTone::Success,
            Content::FrameCounter { .. } => ClipTone::Info,
        };
        timeline.add_clip(
            TimelineClip::new(
                clip.id.as_str(),
                clip.track.as_str(),
                i64::from(clip.start),
                i64::from(clip.duration),
            )
            .label(clip.label.as_str())
            .tone(tone),
        );
    }
    timeline
}

/// A new mirror of `project` that keeps what the user sees: zoom, scroll, playhead, selection.
pub fn refresh(old: &TimelineState, project: &Project) -> TimelineState {
    let mut timeline = from_project(project);
    timeline.set_viewport_size(old.viewport().viewport_size);
    timeline.set_px_per_frame(old.px_per_frame());
    timeline.set_scroll_frame(old.scroll_frame());
    timeline.set_scroll_y(old.scroll_y());
    timeline.set_playhead(old.playhead());
    for clip in old.selected_clips() {
        timeline.select_clip(clip, true);
    }
    timeline
}
