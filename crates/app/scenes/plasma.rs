//! Colors that flow into each other, drawn by a shader.
//!
//! speed: 0..4
//! zoom: 1..12
use std::sync::LazyLock;

use emotion_engine::prelude::*;

static PLASMA: LazyLock<Shader> = LazyLock::new(|| {
    Shader::shadertoy(
        r"
uniform float speed;
uniform float zoom;
uniform vec4 tint;

void mainImage(out vec4 c, in vec2 p) {
    vec2 u = p / iResolution.y * zoom;
    float t = iTime * speed;
    float v = sin(u.x + t) + sin(u.y * 1.3 - t) + sin((u.x + u.y) * 0.7 + t)
        + sin(length(u - zoom * 0.5) * 2.0 - t);
    float light = 0.5 + 0.5 * cos(v + 0.6);
    c = vec4(mix(tint.rgb * 0.18, tint.rgb, light * light), 1.0);
}",
    )
});

pub fn draw<'a>(scene: &Scene<'a>, _: &FFramesContext<'a, '_>) -> Svgr<'a> {
    let tint = Color::hex(scene.text("color", "#3269db"));
    let uniforms = ShaderUniforms::new()
        .float("speed", scene.number("speed", 1.0) as f32)
        .float("zoom", scene.number("zoom", 5.0) as f32)
        .color("tint", tint);
    let layer = PLASMA.draw(&scene.frame, uniforms);
    svgr!(<image href={layer.href()} width={scene.width} height={scene.height} preserveAspectRatio="none" />)
}
