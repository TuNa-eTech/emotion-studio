//! A number that counts up and settles.
//!
//! to: 0..1000
//! seconds: 0.5..5
use emotion_engine::prelude::*;

pub fn draw<'a>(scene: &Scene<'a>, _: &FFramesContext<'a, '_>) -> Svgr<'a> {
    let color = scene.text("color", "#66efcf");
    let seconds = scene.number("seconds", 2.0).max(0.1) as f32;
    let passed = (scene.seconds() / seconds).min(1.0);
    // Fast first, then slower and slower.
    let eased = 1.0 - (1.0 - passed).powi(4);
    let number = (scene.number("to", 100.0) as f32 * eased).round();

    let side = scene.width.min(scene.height);
    let (x, y) = (scene.width / 2.0, scene.height / 2.0);
    let radius = side * 0.3;
    let around = std::f32::consts::TAU * radius;
    svgr!(
        <g>
            <circle cx={x} cy={y} r={radius} fill="none" stroke={color} stroke-width={side * 0.02}
                    stroke-opacity="0.2" />
            <circle cx={x} cy={y} r={radius} fill="none" stroke={color} stroke-width={side * 0.02}
                    stroke-linecap="round" stroke-dasharray={format!("{} {around}", around * eased)}
                    transform={format!("rotate(-90 {x} {y})")} />
            <text x={x} y={y + side * 0.065} font-family="Inter" font-weight="500"
                  font-size={side * 0.18} fill="#ffffff" text-anchor="middle">
                {format!("{number}")}
            </text>
        </g>
    )
}
