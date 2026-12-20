//! Icons the kit does not have. Drawn here on a 16 point grid.

use rune::Icon;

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
