//! Colours and shapes: light paper with white cards, or the same roles in the dark.

use rune::{Color, ColorScheme};
use rune_kit::{Kit, PaletteFocus, PaletteSeed};

use crate::ui::icons::IN_CONTROLS;
use serde::{Deserialize, Serialize};

/// Corner radius of a panel.
pub const CARD_RADIUS: f32 = 20.0;
/// Behind the picture, in both themes, so nothing competes with the frame.
pub const STAGE: Color = Color::BLACK;

const ACCENT_ON_DARK: u32 = 0x4fc7b5;

/// Outlines over the picture, in both themes: bright, as pictures here are mostly dark.
pub fn on_stage() -> Color {
    Color::srgb(ACCENT_ON_DARK)
}

/// The user's choice in the settings menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::System => "Match system appearance",
            Self::Light => "Light appearance",
            Self::Dark => "Dark appearance",
        }
    }
}

impl From<Theme> for ColorScheme {
    fn from(theme: Theme) -> Self {
        match theme {
            Theme::System => Self::System,
            Theme::Light => Self::Light,
            Theme::Dark => Self::Dark,
        }
    }
}

/// `c.bg_base` is a card, `c.page` the paper around the cards.
pub fn kit(dark: bool) -> Kit {
    let (page, bg, fg, muted, accent) = if dark {
        (0x141312, 0x1e1d1b, 0xf3f0ea, 0xaaa499, ACCENT_ON_DARK)
    } else {
        (0xf0ede6, 0xfffefb, 0x1f1c18, 0x6a645b, 0x0b7567)
    };
    let seed = PaletteSeed {
        bg: Color::srgb(bg),
        fg: Color::srgb(fg),
        accent: Color::srgb(accent),
    };
    let mut kit = Kit::from_palette_focus(seed, PaletteFocus::Accent);
    kit.c.page = Color::srgb(page);
    // The kit picks one that is readable on cards only; the sidebar's text is on the page.
    kit.c.text_muted = Color::srgb(muted);
    // The kit's title bar fills itself with this one.
    kit.c.bg_deep = kit.c.page;
    kit.glyph = IN_CONTROLS;
    kit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_readable_on_cards_and_on_the_page() {
        for dark in [false, true] {
            let k = kit(dark);
            for surface in [k.c.bg_base, k.c.page] {
                for ink in [k.c.text_base, k.c.text_muted, k.c.text_accent] {
                    let (a, b) = (ink.luminance() + 0.05, surface.luminance() + 0.05);
                    let contrast = a.max(b) / a.min(b);
                    assert!(contrast >= 4.5, "dark {dark}: {contrast:.2}");
                }
            }
        }
    }
}
