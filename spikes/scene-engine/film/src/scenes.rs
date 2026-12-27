//! Two things the clips of the app cannot do: a shader, and a picture made in a loop.

use std::sync::LazyLock;

use fframes::{FFramesContext, Frame, Shader, ShaderUniforms, Svgr, svgr};
use studio_engine::Props;

const INNER: f32 = 130.0;

static PLASMA: LazyLock<Shader> = LazyLock::new(|| {
    Shader::shadertoy(
        r"
void mainImage(out vec4 c, in vec2 p) {
    vec2 u = p / iResolution.xy * 6.0;
    float t = iTime * 1.5;
    float v = sin(u.x + t) + sin(u.y * 1.3 - t) + sin((u.x + u.y) * 0.7 + t)
        + sin(length(u - 3.0) * 2.0 - t);
    c = vec4(0.5 + 0.5 * cos(vec3(0.0, 2.1, 4.2) + v + 0.6), 1.0);
}",
    )
});

pub fn plasma<'a>(_: &'a Props, frame: &Frame, _: &FFramesContext<'a, '_>) -> Svgr<'a> {
    let layer = PLASMA.draw(frame, ShaderUniforms::new());
    svgr!(<image href={layer.href()} x="0" y="0" width="1920" height="1080" />)
}

pub fn bars<'a>(props: &'a Props, frame: &Frame, _: &FFramesContext<'a, '_>) -> Svgr<'a> {
    let color = props.get("color").map_or("#ffffff", String::as_str);
    let time = frame.seconds();
    let bars: Svgr<'a> = (0..180)
        .map(|i| {
            let wave = ((time * 4.0 + i as f32 * 0.21).sin() + 1.0) / 2.0;
            let outer = INNER + 20.0 + 120.0 * wave;
            let turn = format!("translate(960 540) rotate({})", i * 2);
            let opacity = 0.4 + 0.25 * (i % 3) as f32;
            svgr!(
                <rect x="-3" y={-outer} width="6" height={outer - INNER} rx="3" fill={color}
                      opacity={opacity} transform={turn} />
            )
        })
        .collect();
    svgr!(<g>{bars}</g>)
}
