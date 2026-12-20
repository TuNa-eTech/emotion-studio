//! What a clip draws: where it is, how it moves and how it grows.

use crate::{Content, Size};

impl Size {
    pub const ALL: [Self; 4] = [Self::Landscape, Self::Portrait, Self::Square, Self::Feed];

    /// Width and height of the composition.
    pub const fn pixels(self) -> [u32; 2] {
        match self {
            Self::Landscape => [1920, 1080],
            Self::Portrait => [1080, 1920],
            Self::Square => [1080, 1080],
            Self::Feed => [1080, 1350],
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Landscape => "16:9",
            Self::Portrait => "9:16",
            Self::Square => "1:1",
            Self::Feed => "4:5",
        }
    }
}

impl Content {
    pub fn shift(&mut self, [dx, dy]: [f32; 2]) {
        let (x, y) = self.origin();
        *x = tenths(*x + dx);
        *y = tenths(*y + dy);
    }

    /// Grows the content around a point that stays in place. `by` is a factor across and one
    /// down; what keeps its proportions uses the first.
    pub fn stretch(&mut self, fixed: [f32; 2], by: [f32; 2]) {
        let by = match self.keeps_proportions() {
            true => [by[0]; 2],
            false => by,
        };
        let (x, y) = self.origin();
        *x = tenths(fixed[0] + (*x - fixed[0]) * by[0]);
        *y = tenths(fixed[1] + (*y - fixed[1]) * by[1]);
        match self {
            Self::Rect { width, height, .. } => {
                *width = tenths(*width * by[0]);
                *height = tenths(*height * by[1]);
            }
            Self::Glow { radius, .. } => *radius = tenths(*radius * by[0]),
            Self::Text { size, .. } | Self::FrameCounter { size, .. } => {
                *size = tenths(*size * by[0]);
            }
        }
    }

    /// Only rectangles can change their shape.
    pub fn keeps_proportions(&self) -> bool {
        !matches!(self, Self::Rect { .. })
    }

    pub fn color(&self) -> &str {
        match self {
            Self::Rect { fill, .. } | Self::Text { fill, .. } | Self::FrameCounter { fill, .. } => {
                fill
            }
            Self::Glow { color, .. } => color,
        }
    }

    pub fn set_color(&mut self, to: &str) {
        let color = match self {
            Self::Rect { fill, .. } | Self::Text { fill, .. } | Self::FrameCounter { fill, .. } => {
                fill
            }
            Self::Glow { color, .. } => color,
        };
        *color = to.into();
    }

    /// The font size of what is written in letters.
    pub fn font_size(&self) -> Option<f32> {
        match self {
            Self::Text { size, .. } | Self::FrameCounter { size, .. } => Some(*size),
            Self::Rect { .. } | Self::Glow { .. } => None,
        }
    }

    pub fn set_font_size(&mut self, to: f32) {
        if let Self::Text { size, .. } | Self::FrameCounter { size, .. } = self {
            *size = to;
        }
    }

    /// The words the user can change.
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text { text, .. } => Some(text),
            _ => None,
        }
    }

    pub fn set_text(&mut self, to: &str) {
        if let Self::Text { text, .. } = self {
            *text = to.into();
        }
    }

    fn origin(&mut self) -> (&mut f32, &mut f32) {
        match self {
            Self::Rect { x, y, .. }
            | Self::Glow { x, y, .. }
            | Self::Text { x, y, .. }
            | Self::FrameCounter { x, y, .. } => (x, y),
        }
    }
}

/// Keeps long fractions out of the saved file.
fn tenths(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stretched_rectangle_keeps_the_opposite_corner() {
        let mut rect = Content::Rect {
            x: 100.0,
            y: 50.0,
            width: 200.0,
            height: 100.0,
            radius: 8.0,
            fill: "#fff".into(),
        };
        // Its bottom right corner stays, so it grows up and to the left.
        rect.stretch([300.0, 150.0], [2.0, 0.5]);
        let Content::Rect {
            x,
            y,
            width,
            height,
            ..
        } = rect
        else {
            unreachable!()
        };
        assert_eq!([x, y, width, height], [-100.0, 100.0, 400.0, 50.0]);
    }

    #[test]
    fn stretched_text_keeps_its_proportions() {
        let mut text = Content::Text {
            x: 960.0,
            y: 520.0,
            size: 100.0,
            fill: "#fff".into(),
            text: "Hi".into(),
        };
        text.stretch([900.0, 500.0], [1.5, 9.0]);
        assert_eq!(text.font_size(), Some(150.0));
        let (x, y) = text.origin();
        assert_eq!([*x, *y], [990.0, 530.0]);
    }
}
