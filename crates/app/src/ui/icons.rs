//! The app's icons: Phosphor Icons 2.1.1 (`assets/phosphor`, MIT), drawn in the colour of the
//! element. A file is named as in `@phosphor-icons/core`: without a suffix it is the regular
//! weight, `-bold` is for small icons, `-fill` for what plays and stops.

use rune::{Color, Icon};
use rune_kit::Glyphs;

/// The colour of waveforms, on the dark ground of clips and tiles in both themes.
pub fn wave() -> Color {
    Color::srgb(0x5eead4)
}

macro_rules! phosphor {
    ($($name:ident = $file:literal;)*) => {
        $(pub static $name: Icon = Icon::svg(
            concat!("phosphor-", $file),
            include_str!(concat!("../../assets/phosphor/", $file, ".svg")),
        );)*

        #[cfg(test)]
        const ALL: &[&Icon] = &[$(&$name),*];
    };
}

phosphor! {
    // Playing and the stage
    PLAY = "play-fill";
    PAUSE = "pause-fill";
    STOP = "stop-fill";
    PREVIOUS = "skip-back";
    NEXT = "skip-forward";
    EXPAND = "arrows-out-simple";
    SHRINK = "arrows-in-simple";
    ARROW = "arrow-up-right";
    RECTANGLE = "rectangle";
    ELLIPSE = "circle";
    ERASER = "eraser";
    REDO = "arrow-u-up-right";
    EDIT_TEXT = "cursor-text";

    // The timeline
    SELECT = "cursor";
    BLADE = "scissors";
    SPLIT = "square-split-horizontal";
    TRASH = "trash";
    MAGNET = "magnet";
    RIPPLE = "arrow-line-left";
    SOUND = "speaker-high";
    SILENT = "speaker-slash";
    EYE = "eye";
    EYE_OFF = "eye-slash";
    LOCK = "lock-simple";
    FIT = "corners-out";

    // The chat
    CHAT = "chat-circle";
    SEND = "arrow-up-bold";
    PENCIL = "pencil-simple";
    TERMINAL = "terminal";
    CODE = "code";
    HISTORY = "clock-counter-clockwise";
    UNDO = "arrow-u-up-left";
    SPARKLE = "sparkle";

    // Places
    SIDEBAR = "sidebar-simple";
    COMPUTER = "desktop";
    ACCOUNT = "user-circle";
    WALLET = "wallet";
    HOME = "house";
    BRAND = "palette";
    DNA = "dna";
    TEMPLATE = "layout";
    BOOKMARK = "bookmark-simple";
    PUBLISH = "paper-plane-tilt";
    PROJECTS = "cards-three";
    IMPORT = "download-simple";
    EXPORT = "export";
    ARCHIVE = "archive";
    SETTINGS = "gear-six";
    FOLDER = "folder";
    FOLDER_OPEN = "folder-open";
    MEDIA = "image";
    SCREENSHOT = "file-image";
    DOCUMENT = "file-text";
    LOGO = "shapes";
    TEXT = "text-t";
    FONT = "text-aa";
    TYPOGRAPHY = "text-align-center";
    MUSIC = "music-notes";
    RULES = "list-checks";
    GLOBE = "globe";
    DEMO = "monitor-play";
    SPEAKER = "user-sound";
    CAPTIONS = "closed-captioning";
    AD = "megaphone";

    // Signs
    PLUS = "plus";
    MINUS = "minus";
    CLOSE = "x";
    FAILED = "x-circle";
    CLEAR = "x-circle-fill";
    CHECK = "check-bold";
    MORE = "dots-three-bold";
    SEARCH = "magnifying-glass";
    COPY = "copy";
    UP = "caret-up";
    DOWN = "caret-down";
    LEFT = "caret-left";
    RIGHT = "caret-right";
    SMALL_DOWN = "caret-down-bold";
    SMALL_RIGHT = "caret-right-bold";
    DOWN_FULL = "caret-down-fill";
    RIGHT_FULL = "caret-right-fill";
}

/// The same icons for what the kit draws inside its own controls.
pub const IN_CONTROLS: Glyphs = Glyphs {
    check: &CHECK,
    check_small: &CHECK,
    chevron_down: &DOWN,
    chevron_up: &UP,
    caret_right: &RIGHT_FULL,
    triangle_down: &DOWN_FULL,
    triangle_right: &RIGHT_FULL,
    close: &CLOSE,
    clear: &CLEAR,
    copy: &COPY,
    search: &SEARCH,
    lock: &LOCK,
    eye: &EYE,
    eye_off: &EYE_OFF,
    circle_x: &FAILED,
    dash: &MINUS,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_drawn_in_the_colour_of_its_element() {
        for icon in ALL {
            assert_eq!(
                icon.view_box(),
                Some([0.0, 0.0, 256.0, 256.0]),
                "{}",
                icon.name
            );
            assert!(
                icon.body.contains(r#"fill="currentColor""#),
                "{}",
                icon.name
            );
        }
    }
}
