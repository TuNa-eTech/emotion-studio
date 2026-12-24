//! The cover on the stage. While its tab is open the stage shows a scene in place of the video,
//! a document with the cover's layers as clips, so pointing and dragging work as in the video.

use std::sync::Arc;

use emotion_project::{Author, Cover, Edit, History, Project};

use crate::timeline::{Selection, Timeline};

#[derive(Default)]
pub struct Shown {
    /// Only while the tab is open.
    pub scene: Option<Arc<Project>>,
    /// The frame under the layers, with the scrubbing going on.
    pub frame: u32,
    /// Clips of the scene. The timeline keeps its own selection.
    pub selected: Selection,
    /// The document before and after stepping through frames.
    stepping: Option<[Arc<Project>; 2]>,
}

impl Shown {
    /// Shows the cover of `project`, or the video at the playhead if there is none.
    pub fn show(&mut self, project: &Project, playhead: u32) {
        let last = project.duration.saturating_sub(1);
        self.frame = project.cover_frame().unwrap_or(playhead.min(last));
        let scene = project.cover_scene();
        self.selected.retain(|id| scene.clip(id).is_some());
        self.scene = Some(Arc::new(scene));
    }

    /// What the stage points at: layers of the cover, or clips while it shows the video.
    pub fn pick<'a>(&'a mut self, timeline: &'a mut Timeline) -> &'a mut Selection {
        match self.scene {
            Some(_) => {
                // Only one of them is what the Delete key means.
                timeline.selected.clear();
                &mut self.selected
            }
            None => &mut timeline.selected,
        }
    }

    /// The cover to change: that of the document, or a new one with the frame shown.
    pub fn cover(&self, project: &Project) -> Cover {
        project.cover.clone().unwrap_or(Cover {
            frame: self.frame,
            ..Cover::default()
        })
    }

    /// Goes some frames on. Steps in a row are one to undo. Returns whether anything changed.
    pub fn step(&mut self, by: i64, history: &mut History) -> bool {
        let now = history.project().clone();
        let stepping = self.stepping.take();
        let stepping = stepping.filter(|[_, after]| Arc::ptr_eq(after, &now));
        let before = stepping.map_or_else(|| now.clone(), |[before, _]| before);
        let mut project = Project::clone(&now);
        let mut cover = self.cover(&now);
        cover.frame = clamped(i64::from(self.frame) + by, &now);
        if let Err(error) = project.apply(Edit::SetCover(Some(cover))) {
            tracing::warn!(%error, "cover refused");
            return false;
        }
        let changed = history.take(FRAME, Author::You, &before, project);
        self.stepping = Some([before, history.project().clone()]);
        changed
    }
}

pub const FRAME: &str = "Change cover frame";

/// The nearest frame there is.
pub fn clamped(frame: i64, project: &Project) -> u32 {
    frame.clamp(0, i64::from(project.duration.max(1)) - 1) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(playhead: u32) -> (Shown, History) {
        let history = History::new(Arc::new(Project::demo()));
        let mut shown = Shown::default();
        shown.show(history.project(), playhead);
        (shown, history)
    }

    fn step(shown: &mut Shown, history: &mut History, by: i64) {
        shown.step(by, history);
        shown.show(history.project(), 40);
    }

    #[test]
    fn without_a_cover_it_starts_from_the_playhead() {
        let (shown, history) = open(40);
        assert_eq!(shown.frame, 40);
        assert_eq!(shown.cover(history.project()).frame, 40);
        assert_eq!(history.project().cover, None);
    }

    #[test]
    fn steps_in_a_row_are_undone_at_once() {
        let (mut shown, mut history) = open(40);
        for _ in 0..3 {
            step(&mut shown, &mut history, 1);
        }
        assert_eq!(shown.frame, 43);
        assert!(history.undo());
        assert_eq!(history.project().cover, None);
        assert!(!history.undo());
    }

    #[test]
    fn a_change_in_between_keeps_its_own_step() {
        let (mut shown, mut history) = open(40);
        step(&mut shown, &mut history, 1);
        let title = "Tea".to_owned();
        let edit = Edit::Rename { title };
        history.edit("Rename", Author::You, [edit]).unwrap();
        step(&mut shown, &mut history, 1);
        assert!(history.undo());
        assert_eq!(history.project().title, "Tea");
        assert_eq!(history.project().cover_frame(), Some(41));
    }

    #[test]
    fn steps_stop_at_the_ends() {
        let (mut shown, mut history) = open(40);
        step(&mut shown, &mut history, -100);
        assert_eq!(shown.frame, 0);
        step(&mut shown, &mut history, 1_000_000);
        assert_eq!(shown.frame, history.project().duration - 1);
    }

    #[test]
    fn a_layer_that_is_gone_is_not_selected() {
        let (mut shown, history) = open(0);
        shown.selected.insert("layer:gone".into());
        shown.show(history.project(), 0);
        assert!(shown.selected.is_empty());
    }
}
