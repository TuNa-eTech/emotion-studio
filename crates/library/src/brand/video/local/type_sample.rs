//! Trial typography only. No inference of a font name from source pixels.
use super::pixels::Color;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};
use ttf_parser::OutlineBuilder;

pub struct Typeface<'a> {
    pub label: &'a str,
    pub bytes: &'a [u8],
    pub substitute: bool,
}

impl Typeface<'static> {
    pub fn inter() -> Self {
        Self {
            label: "Inter Medium",
            bytes: include_bytes!("../../../../../render/assets/Inter-Medium.ttf"),
            substitute: true,
        }
    }
}

pub struct Trial {
    pub font: String,
    pub substitute: bool,
    pub short: Line,
    pub long: Line,
    pub estimated_size: f32,
    pub calibration_height: f32,
}

pub struct Line {
    pub text: &'static str,
    pub png: Vec<u8>,
    pub width_px: f32,
    pub height_px: f32,
    pub overflow: bool,
}

struct Outline {
    pen: PathBuilder,
    x: f32,
    y: f32,
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pen.move_to(self.x + x, self.y - y)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.pen.line_to(self.x + x, self.y - y)
    }
    fn quad_to(&mut self, x: f32, y: f32, u: f32, v: f32) {
        self.pen
            .quad_to(self.x + x, self.y - y, self.x + u, self.y - v)
    }
    fn curve_to(&mut self, x: f32, y: f32, u: f32, v: f32, a: f32, b: f32) {
        self.pen.cubic_to(
            self.x + x,
            self.y - y,
            self.x + u,
            self.y - v,
            self.x + a,
            self.y - b,
        )
    }
    fn close(&mut self) {
        self.pen.close()
    }
}

fn draw(face: &rustybuzz::Face<'_>, text: &str, em: f32, color: Color) -> Option<(Pixmap, f32)> {
    let mut input = rustybuzz::UnicodeBuffer::new();
    input.push_str(text);
    input.guess_segment_properties();
    let result = rustybuzz::shape(face, &[], input);
    let mut out = Outline {
        pen: PathBuilder::new(),
        x: 0.,
        y: 0.,
    };
    let mut pen = 0.;
    for (glyph, pos) in result.glyph_infos().iter().zip(result.glyph_positions()) {
        if glyph.glyph_id == 0 {
            return None;
        }
        out.x = pen + pos.x_offset as f32;
        out.y = -pos.y_offset as f32;
        face.outline_glyph(ttf_parser::GlyphId(glyph.glyph_id as u16), &mut out);
        pen += pos.x_advance as f32;
    }
    let path = out.pen.finish()?;
    let bounds = path.bounds();
    let scale = em / face.units_per_em() as f32;
    let w = (bounds.width() * scale).ceil() as u32;
    let h = (bounds.height() * scale).ceil() as u32;
    if w > 4096 || h > 512 || w < 2 || h < 2 {
        return None;
    }
    let mut pix = Pixmap::new(w, h)?;
    let mut paint = Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], 255);
    let transform = Transform::from_scale(scale, scale)
        .post_translate(-bounds.x() * scale, -bounds.y() * scale);
    pix.fill_path(&path, &paint, FillRule::Winding, transform, None);
    let density = pix.pixels().iter().filter(|p| p.alpha() >= 128).count() as f32 / (w * h) as f32;
    Some((pix, density))
}

impl Typeface<'_> {
    pub(super) fn trial(
        &self,
        canvas: [u32; 2],
        height: f32,
        density: f32,
        center: [f32; 2],
        color: Color,
    ) -> Option<Trial> {
        let face = rustybuzz::Face::from_slice(self.bytes, 0)?;
        // Compare the rendered cap height and ink coverage rather than equating
        // the measured run with an em size. Render at a bounded proof scale.
        let (proof, _) = draw(&face, "H850", 100., color)?;
        let px = height * 100. / proof.height() as f32;
        let zoom = px.min(144.) / px;
        let (confirm, coverage) = draw(&face, "H850", px * zoom, color)?;
        let calibration_height = confirm.height() as f32 / zoom;
        let estimated_size = px / canvas[0].min(canvas[1]) as f32;
        if estimated_size > 1.
            || (coverage - density).abs() > 0.23
            || (calibration_height / height - 1.).abs() > 0.15
        {
            return None;
        }
        let line = |text| -> Option<Line> {
            let (pix, _) = draw(&face, text, px * zoom, color)?;
            let width_px = pix.width() as f32 / zoom;
            let height_px = pix.height() as f32 / zoom;
            let fits = |axis: usize, span: f32| {
                span <= canvas[axis] as f32 * 2. * center[axis].min(1. - center[axis])
            };
            Some(Line {
                text,
                png: pix.encode_png().ok()?,
                width_px,
                height_px,
                overflow: !fits(0, width_px) || !fits(1, height_px),
            })
        };
        Some(Trial {
            font: self.label.to_owned(),
            substitute: self.substitute,
            short: line("Giá tốt")?,
            long: line("Ưu đãi đặc biệt cuối tuần")?,
            estimated_size,
            calibration_height,
        })
    }
}
