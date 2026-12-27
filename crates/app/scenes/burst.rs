//! A ring of bars that breathe, one after the other.
//!
//! count: 12..180
//! speed: 0..8
use emotion_engine::prelude::*;

pub fn draw<'a>(scene: &Scene<'a>, _: &FFramesContext<'a, '_>) -> Svgr<'a> {
    let color = scene.text("color", "#66efcf");
    let count = scene.number("count", 90.0).clamp(1.0, 720.0) as u32;
    let time = scene.seconds() * scene.number("speed", 4.0) as f32;
    let side = scene.width.min(scene.height);
    let (inner, thick) = (side * 0.2, side * 0.7 / count as f32);

    let bars: Svgr<'a> = (0..count)
        .map(|n| {
            let turn = n as f32 / count as f32;
            // Seven waves around the ring.
            let wave = (time + turn * 7.0 * std::f32::consts::TAU).sin() / 2.0 + 0.5;
            let length = side * (0.03 + 0.17 * wave);
            svgr!(
                <rect x={-thick / 2.0} y={-inner - length} width={thick} height={length}
                      rx={thick / 2.0} fill={color} opacity={0.45 + 0.55 * wave}
                      transform={format!("rotate({})", turn * 360.0)} />
            )
        })
        .collect();
    let middle = format!("translate({} {})", scene.width / 2.0, scene.height / 2.0);
    svgr!(<g transform={middle}>{bars}</g>)
}
