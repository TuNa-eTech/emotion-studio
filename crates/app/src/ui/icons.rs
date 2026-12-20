//! Icons the kit does not have. Drawn here on a 16 point grid.

use rune::{Color, Icon};

/// The colour of waveforms, on the dark ground of clips and tiles in both themes.
pub fn wave() -> Color {
    Color::srgb(0x5eead4)
}

const fn icon(name: &'static str, body: &'static str) -> Icon {
    Icon {
        name,
        view: 16.0,
        body,
    }
}

pub static PLAY: Icon = icon(
    "play",
    r#"<path d="M5 3.2v9.6L12.6 8z" fill="currentColor" stroke="currentColor" stroke-linejoin="round"/>"#,
);
pub static PAUSE: Icon = icon(
    "pause",
    r#"<path d="M4.5 3.5h2v9h-2zM9.5 3.5h2v9h-2z" fill="currentColor" stroke="currentColor" stroke-linejoin="round"/>"#,
);
pub static PREVIOUS: Icon = icon(
    "previous-frame",
    r#"<path d="M4 3.5v9M12 3.8v8.4L6.5 8z" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
pub static NEXT: Icon = icon(
    "next-frame",
    r#"<path d="M12 3.5v9M4 3.8v8.4L9.5 8z" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
pub static EXPAND: Icon = icon(
    "expand",
    r#"<path d="M9.500 3H13v3.500M6.500 13H3V9.500M13 3L9 7M3 13l4-4" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
pub static SHRINK: Icon = icon(
    "shrink",
    r#"<path d="M12.500 7H9V3.500M3.500 9H7v3.500M9 7l4-4M7 9l-4 4" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
pub static SIDEBAR: Icon = icon(
    "sidebar",
    r#"<path d="M3.5 3h9A1.5 1.5 0 0 1 14 4.5v7a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5v-7A1.5 1.5 0 0 1 3.5 3zM6.5 3v10" stroke="currentColor"/>"#,
);
pub static CHAT: Icon = icon(
    "chat",
    r#"<path d="M3.5 3h9A1.5 1.5 0 0 1 14 4.5v5a1.5 1.5 0 0 1-1.5 1.5H7.5L4.5 13.5V11h-1A1.5 1.5 0 0 1 2 9.500v-5A1.5 1.5 0 0 1 3.500 3z" stroke="currentColor" stroke-linejoin="round"/>"#,
);
pub static MEDIA: Icon = icon(
    "media",
    r#"<path d="M3.5 3h9A1.5 1.5 0 0 1 14 4.5v7a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5v-7A1.5 1.5 0 0 1 3.5 3zM2.500 11.500L6 8l2.500 2.500L10.500 8.500l3 3" stroke="currentColor" stroke-linejoin="round"/><circle cx="10.500" cy="5.800" r="1" fill="currentColor"/>"#,
);
pub static MORE: Icon = icon(
    "more",
    r#"<circle cx="3.500" cy="8" r="1.200" fill="currentColor"/><circle cx="8" cy="8" r="1.200" fill="currentColor"/><circle cx="12.500" cy="8" r="1.200" fill="currentColor"/>"#,
);
pub static SETTINGS: Icon = icon(
    "settings",
    r#"<path d="M2 5h6.500M12 5h2M2 11h2M7.500 11H14" stroke="currentColor" stroke-linecap="round"/><circle cx="10.200" cy="5" r="1.800" stroke="currentColor"/><circle cx="5.800" cy="11" r="1.800" stroke="currentColor"/>"#,
);
pub static SELECT: Icon = icon(
    "select",
    r#"<path d="M4 2.500l8.500 5-3.700 1.100L7 12.500z" stroke="currentColor" stroke-linejoin="round"/>"#,
);
pub static BLADE: Icon = icon(
    "blade",
    r#"<circle cx="4.200" cy="11.500" r="1.800" stroke="currentColor"/><circle cx="4.200" cy="4.500" r="1.800" stroke="currentColor"/><path d="M5.700 5.600L13.500 11.500M5.700 10.400L13.500 4.500" stroke="currentColor" stroke-linecap="round"/>"#,
);
pub static SPLIT: Icon = icon(
    "split",
    r#"<path d="M8 2v12M5.500 4.500h-2A1 1 0 0 0 2.500 5.500v5a1 1 0 0 0 1 1h2M10.500 4.500h2a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-2" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
pub static TRASH: Icon = icon(
    "trash",
    r#"<path d="M3 4.500h10M6.500 4.500v-1.500h3v1.500M4.500 4.500l.5 8.500h6l.5-8.500" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
pub static MAGNET: Icon = icon(
    "magnet",
    r#"<path d="M3.500 3v5a4.500 4.500 0 0 0 9 0V3H9.800v5a1.800 1.800 0 0 1-3.600 0V3zM3.500 5.500h2.700M9.800 5.500h2.700" stroke="currentColor" stroke-linejoin="round"/>"#,
);
pub static RIPPLE: Icon = icon(
    "ripple",
    r#"<path d="M2.500 3.500v9M13.500 4.500h-3.500v7h3.500M8 8H4.500M6.200 6L4.200 8l2 2" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
pub static SOUND: Icon = icon(
    "sound",
    r#"<path d="M2.500 6.200v3.600h2.300L8 12.500v-9L4.800 6.200zM10.500 6a2.800 2.800 0 0 1 0 4M12.300 4.200a5.400 5.400 0 0 1 0 7.600" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
pub static SILENT: Icon = icon(
    "silent",
    r#"<path d="M2.500 6.200v3.600h2.300L8 12.500v-9L4.800 6.200zM10.500 6.200l3.500 3.600M14 6.200l-3.500 3.600" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
pub static SEND: Icon = icon(
    "send",
    r#"<path d="M8 13V3.500M4 7.200L8 3.200l4 4" stroke="currentColor" stroke-width="1.500" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
pub static STOP: Icon = icon(
    "stop",
    r#"<rect x="4.500" y="4.500" width="7" height="7" rx="1.500" fill="currentColor"/>"#,
);
pub static PENCIL: Icon = icon(
    "pencil",
    r#"<path d="M3 13l.600-2.800L10.800 3l2.200 2.200L5.800 12.400z" stroke="currentColor" stroke-linejoin="round"/>"#,
);
pub static TERMINAL: Icon = icon(
    "terminal",
    r#"<path d="M3 4.500L6.500 8 3 11.500M8 12h5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
pub static HISTORY: Icon = icon(
    "history",
    r#"<path d="M3 8a5 5 0 1 0 1.500-3.600L3 5.800M3 3v2.800h2.800M8 5.500V8l1.800 1.200" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
pub static UNDO: Icon = icon(
    "undo",
    r#"<path d="M5.500 3L3 5.500 5.500 8M3 5.500h6a3.500 3.500 0 0 1 0 7H6" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
);
