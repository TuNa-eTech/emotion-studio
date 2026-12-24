//! What the tabs of the preview panel and the fields of the post do.

use crate::post::{Field, Tab};
use crate::review::{Leave, Mode};
use crate::studio::Studio;

impl Studio {
    /// Shows a tab of the preview panel. The video stops behind another one.
    pub fn show_tab(&mut self, tab: Tab) {
        if tab == self.post.tab {
            return;
        }
        if tab != Tab::Video {
            if self.hold_review(Leave::Tab(tab)) {
                return;
            }
            // Nothing half done stays behind where nobody sees it.
            self.choose_tool(Mode::Select);
        }
        self.post.stop_typing();
        self.post.tab = tab;
        if self.on_cover() {
            self.leave_cover();
        }
        if tab == Tab::Cover {
            self.open_cover();
        }
    }

    /// Whether a point of the window is over the video or the cover, which take files.
    pub fn is_over_stage(&self, at: [f32; 2]) -> bool {
        self.post.tab != Tab::Post && self.canvas.is_over(at)
    }

    /// Keeps what was just typed. The picture stays as it is, so the preview is not told.
    pub fn write_post(&mut self, field: Field) {
        if self.locked() {
            return self.post.show(&self.history.project().post);
        }
        if self.post.write(field, &mut self.history) {
            self.save_soon();
        }
    }
}
