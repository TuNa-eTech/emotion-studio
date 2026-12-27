// The app would write this file: one line for each scene.
mod scenes;

use fframes::{FFramesContext, Frame, Svgr};
use studio_engine::{Props, Scenes};

struct Film;

impl Scenes for Film {
    fn draw<'a>(
        &'a self,
        name: &str,
        props: &'a Props,
        frame: &Frame,
        ctx: &FFramesContext<'a, '_>,
    ) -> Option<Svgr<'a>> {
        Some(match name {
            "plasma" => scenes::plasma(props, frame, ctx),
            "bars" => scenes::bars(props, frame, ctx),
            "panics" => panic!("a scene with a mistake"),
            "hangs" => loop {
                std::thread::park();
            },
            _ => return None,
        })
    }
}

fn main() -> std::process::ExitCode {
    studio_engine::run(&Film)
}
