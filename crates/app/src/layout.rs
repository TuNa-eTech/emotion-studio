//! Sizes of the five zones. Pure, so the folding rules can be tested without a window.
//!
//! The side panels never push the preview below [`PREVIEW_MIN`]: they narrow first, then fold
//! into a strip.

use serde::{Deserialize, Serialize};

pub const WINDOW: (f32, f32) = (1440.0, 900.0);
/// At this size the sidebar and one side panel still fit next to the preview.
pub const WINDOW_MIN: (f32, f32) = (860.0, 560.0);
/// The header, which replaces the window's title bar.
pub const HEADER: f32 = 48.0;
/// Space between panels and around them.
pub const GAP: f32 = 14.0;
/// Width of a folded side panel.
pub const STRIP: f32 = 44.0;
/// The title row of a panel, and all that a folded timeline shows.
pub const PANEL_HEAD: f32 = 44.0;

const SIDEBAR: f32 = 220.0;
const PREVIEW_MIN: f32 = 200.0;
/// The least height left for the panels above the timeline.
const TOP_MIN: f32 = 240.0;

const CHAT: Rule = Rule::new(0.24, 280.0, 720.0);
const MEDIA: Rule = Rule::new(0.20, 268.0, 620.0);
const TIMELINE: Rule = Rule::new(0.34, 160.0, f32::INFINITY);

/// A panel's default share of the space, and its bounds in points.
struct Rule {
    share: f32,
    min: f32,
    max: f32,
}

impl Rule {
    const fn new(share: f32, min: f32, max: f32) -> Self {
        Self { share, min, max }
    }

    fn size(&self, chosen: Option<f32>, space: f32) -> f32 {
        chosen
            .unwrap_or(space * self.share)
            .clamp(self.min, self.max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Panel {
    Sidebar,
    Chat,
    Media,
    Timeline,
}

/// What the user chose, saved between runs. [`layout`] decides what fits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panels {
    pub sidebar_open: bool,
    /// A deliberate request to expand the sidebar overrides automatic folding.
    pub sidebar_pinned: bool,
    pub chat_open: bool,
    pub media_open: bool,
    pub timeline_open: bool,
    /// Sizes set by dragging. `None` follows the window.
    pub chat_width: Option<f32>,
    pub media_width: Option<f32>,
    pub timeline_height: Option<f32>,
    pub timeline_expanded: bool,
    /// When both side panels do not fit, chat stays open instead of media. Set to the panel the
    /// user opened last, so that opening one always works.
    pub prefers_chat: bool,
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            sidebar_open: true,
            sidebar_pinned: false,
            chat_open: true,
            media_open: true,
            timeline_open: true,
            chat_width: None,
            media_width: None,
            timeline_height: None,
            timeline_expanded: false,
            prefers_chat: true,
        }
    }
}

impl Panels {
    pub fn set_open(&mut self, panel: Panel, open: bool) {
        match panel {
            Panel::Sidebar => {
                self.sidebar_open = open;
                self.sidebar_pinned = open;
            }
            Panel::Chat => self.chat_open = open,
            Panel::Media => self.media_open = open,
            Panel::Timeline => self.timeline_open = open,
        }
        match panel {
            Panel::Chat if open => self.prefers_chat = true,
            Panel::Media if open => self.prefers_chat = false,
            _ => {}
        }
    }

    pub fn set_size(&mut self, panel: Panel, size: f32) {
        match panel {
            Panel::Sidebar => {}
            Panel::Chat => self.chat_width = Some(size),
            Panel::Media => self.media_width = Some(size),
            Panel::Timeline => {
                self.timeline_height = Some(size);
                self.timeline_expanded = false;
            }
        }
    }
}

/// One panel as drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    /// Width, or the timeline's height.
    pub size: f32,
    pub open: bool,
    /// The sizes a drag may reach without folding another panel.
    pub limits: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub sidebar: Zone,
    pub chat: Zone,
    pub media: Zone,
    pub timeline: Zone,
    pub preview: f32,
    /// Width of everything right of the sidebar.
    pub content: f32,
    /// Height of the panels above the timeline.
    pub top: f32,
}

pub fn layout((width, height): (f32, f32), panels: &Panels) -> Layout {
    let automatic = panels.chat_width.is_none() && panels.media_width.is_none();
    let chat_want = if panels.chat_open {
        CHAT.size(panels.chat_width, width).min(480.)
    } else {
        STRIP
    };
    let media_want = if panels.media_open {
        MEDIA.size(panels.media_width, width).min(384.)
    } else {
        STRIP
    };
    let expanded = panels.sidebar_open
        && (panels.sidebar_pinned
            || width - SIDEBAR - 5. * GAP - chat_want - media_want
                >= if automatic { 360. } else { PREVIEW_MIN });
    let sidebar = if expanded { SIDEBAR } else { STRIP };
    let content = (width - sidebar - 3.0 * GAP).max(0.0);

    // What chat and media may share.
    let minimum = if automatic && !panels.sidebar_pinned {
        360.
    } else {
        PREVIEW_MIN
    };
    let room = content - 2.0 * GAP - minimum;
    let fits = |chat: bool, media: bool| {
        let chat = if chat { CHAT.min } else { STRIP };
        let media = if media { MEDIA.min } else { STRIP };
        chat + media <= room
    };
    let (mut chat_open, mut media_open) = (panels.chat_open, panels.media_open);
    if !fits(chat_open, media_open) {
        // Both open and only one fits: the one the user wants less folds first.
        let keeps_chat = chat_open && (panels.prefers_chat || !media_open);
        chat_open = keeps_chat && fits(true, false);
        media_open = media_open && !keeps_chat && fits(false, true);
    }
    let mut chat = if chat_open {
        if automatic {
            chat_want
        } else {
            CHAT.size(panels.chat_width, width)
        }
    } else {
        STRIP
    };
    let mut media = if media_open {
        if automatic {
            media_want
        } else {
            MEDIA.size(panels.media_width, width)
        }
    } else {
        STRIP
    };
    if media_open {
        media = media.min(room - chat).max(MEDIA.min);
    }
    if chat_open {
        chat = chat.min(room - media).max(CHAT.min);
    }

    // Manual sizes can use the full range without persisting automatic changes.
    let room = content - 2.0 * GAP - PREVIEW_MIN;
    let body = (height - HEADER - GAP).max(0.0);
    let tallest = (body - GAP - TOP_MIN).min(body * 0.57).max(TIMELINE.min);
    let timeline = if panels.timeline_open {
        if panels.timeline_expanded {
            tallest
        } else if let Some(height) = panels.timeline_height {
            height.clamp(TIMELINE.min, tallest)
        } else {
            // Borrow up to eight points to avoid clipping the last track.
            let want = TIMELINE.size(None, body);
            let (bars, row) = if height <= 680. {
                (68., 46.)
            } else {
                (76., 50.)
            };
            let whole = bars + ((want - bars) / row).ceil() * row + 2.;
            if whole - want <= 8. {
                whole.min(tallest)
            } else {
                want.min(tallest)
            }
        }
    } else {
        PANEL_HEAD
    };

    Layout {
        sidebar: Zone {
            size: sidebar,
            open: expanded,
            limits: (sidebar, sidebar),
        },
        chat: Zone {
            size: chat,
            open: chat_open,
            limits: (CHAT.min, CHAT.max.min(room - media).max(CHAT.min)),
        },
        media: Zone {
            size: media,
            open: media_open,
            limits: (MEDIA.min, MEDIA.max.min(room - chat).max(MEDIA.min)),
        },
        timeline: Zone {
            size: timeline,
            open: panels.timeline_open,
            limits: (TIMELINE.min, tallest),
        },
        preview: (content - 2.0 * GAP - chat - media).max(0.0),
        content,
        top: (body - GAP - timeline).max(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(width: f32, panels: &Panels) -> Layout {
        layout((width, 900.0), panels)
    }

    #[test]
    fn opens_every_panel_when_the_window_is_wide_enough() {
        for width in [1280.0, 1440.0, 1920.0] {
            let l = at(width, &Panels::default());
            assert!(l.chat.open && l.media.open, "{width}: {l:?}");
        }
        let l = at(1920.0, &Panels::default());
        assert!((l.chat.size - 1920.0 * 0.24).abs() < 0.01);
        assert!((l.media.size - 1920.0 * 0.20).abs() < 0.01);
    }

    #[test]
    fn folds_media_first_and_then_chat() {
        let l = at(1024.0, &Panels::default());
        assert!(l.chat.open && l.media.open && !l.sidebar.open);
        assert_eq!(l.preview, 362.);
        let l = at(860.0, &Panels::default());
        assert!(l.chat.open && !l.media.open, "{l:?}");
        let l = at(730.0, &Panels::default());
        assert!(!l.chat.open && !l.media.open, "{l:?}");
    }

    #[test]
    fn opening_a_panel_always_shows_it() {
        for width in [WINDOW_MIN.0, 1024.0, 1280.0, 1440.0, 1920.0] {
            let mut panels = Panels::default();
            panels.set_open(Panel::Media, true);
            assert!(at(width, &panels).media.open, "{width}");
            panels.set_open(Panel::Chat, true);
            assert!(at(width, &panels).chat.open, "{width}");
        }
    }

    #[test]
    fn zones_fill_the_window_and_leave_room_for_the_preview() {
        let flags = [false, true];
        let sizes = [None, Some(0.0), Some(400.0), Some(5000.0)];
        for width in (WINDOW_MIN.0 as u32..2600).step_by(37) {
            for height in (WINDOW_MIN.1 as u32..1600).step_by(97) {
                for bits in 0..32 {
                    let on = |bit: usize| flags[bits >> bit & 1];
                    for size in sizes {
                        let panels = Panels {
                            sidebar_open: on(0),
                            sidebar_pinned: false,
                            chat_open: on(1),
                            media_open: on(2),
                            timeline_open: on(3),
                            prefers_chat: on(4),
                            chat_width: size,
                            media_width: size,
                            timeline_height: size,
                            timeline_expanded: false,
                        };
                        let (w, h) = (width as f32, height as f32);
                        let l = layout((w, h), &panels);
                        let across =
                            5.0 * GAP + l.sidebar.size + l.chat.size + l.preview + l.media.size;
                        assert!((across - w).abs() < 0.01, "{w}x{h} {panels:?} {l:?}");
                        let down = HEADER + l.top + GAP + l.timeline.size + GAP;
                        assert!((down - h).abs() < 0.01, "{w}x{h} {panels:?} {l:?}");
                        assert!(l.preview >= PREVIEW_MIN - 0.01, "{w} {panels:?} {l:?}");
                        assert!(l.top >= TOP_MIN - 0.01, "{h} {panels:?} {l:?}");
                        for zone in [l.chat, l.media, l.timeline] {
                            let (min, max) = zone.limits;
                            assert!(min <= max);
                            assert!(!zone.open || (min..=max + 0.01).contains(&zone.size));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_drag_to_the_limit_keeps_the_other_panel() {
        let mut panels = Panels::default();
        let before = at(1440.0, &panels);
        panels.set_size(Panel::Chat, before.chat.limits.1);
        let after = at(1440.0, &panels);
        assert_eq!(after.chat.size, before.chat.limits.1);
        assert_eq!(
            after.media,
            Zone {
                limits: after.media.limits,
                ..before.media
            }
        );
    }

    #[test]
    fn missing_fields_in_saved_panels_use_the_defaults() {
        let saved: Panels = serde_json::from_str(r#"{"chat_open":false}"#).unwrap();
        assert_eq!(
            saved,
            Panels {
                chat_open: false,
                ..Panels::default()
            }
        );
    }
}
