//! Answers the app: a line in, a line and pixels out.

use std::fs::File;
use std::io::{BufRead, Write};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use emotion_project::{Files, Project};
use emotion_render::{FrameRender, Frames};
use emotion_scenes::wire::{Ask, Reply, VERSION};

use crate::Result;

pub fn serve(files: Files) -> Result<()> {
    let files = Arc::new(files);
    let mut out = Out(own_output()?);
    out.say(&Reply::Hello(VERSION), &[])?;

    // On a thread of its own, so that a scene that hangs does not outlive the app.
    let (sender, asks) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let ask = line.map_err(drop);
            let Ok(ask) = ask.and_then(|line| serde_json::from_str(&line).map_err(drop)) else {
                break;
            };
            if sender.send(ask).is_err() {
                return;
            }
        }
        std::process::exit(0);
    });

    let mut render = FrameRender::new()?;
    let mut next = asks.recv().ok();
    while let Some(ask) = next.take() {
        let Ask::Open { project, scale } = ask else {
            return Err("nothing is open".into());
        };
        let project: Arc<Project> = Arc::from(project);
        let opened = render.with_layers(&project, &files, scale, |frames| {
            Ok(answer(frames, &asks, &mut out))
        });
        next = match opened {
            Ok(next) => next?,
            Err(error) => {
                out.say(&Reply::Failed(error.to_string()), &[])?;
                asks.recv().ok()
            }
        };
    }
    Ok(())
}

/// Draws until another project is opened.
fn answer(frames: &mut dyn Frames, asks: &Receiver<Ask>, out: &mut Out) -> Result<Option<Ask>> {
    out.say(&Reply::Opened, &[])?;
    while let Ok(ask) = asks.recv() {
        let Ask::Frame { frame, light } = ask else {
            return Ok(Some(ask));
        };
        match frames.render(frame, !light) {
            Ok(picture) => {
                let mut pixels = picture.bgra;
                premultiply(&mut pixels);
                let (width, height) = (picture.width, picture.height);
                out.say(&Reply::Frame { width, height }, &pixels)?;
            }
            Err(error) => out.say(&Reply::Failed(reason(&error.to_string())), &[])?,
        }
    }
    Ok(None)
}

/// What the scene said when it panicked. fframes puts the frame before it, but here that is one of
/// the reel, which nobody knows.
fn reason(error: &str) -> String {
    let said = error.split_once("render_frame panicked at frame ");
    let said = said.and_then(|(_, rest)| rest.split_once("s): "));
    said.map_or(error, |(_, said)| said).trim().to_owned()
}

/// BGRA to RGBA with the colors times the alpha, as the app puts it into its picture.
fn premultiply(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        let alpha = u32::from(pixel[3]);
        if alpha != 255 {
            for color in &mut pixel[..3] {
                *color = ((u32::from(*color) * alpha + 127) / 255) as u8;
            }
        }
    }
}

struct Out(File);

impl Out {
    fn say(&mut self, reply: &Reply, pixels: &[u8]) -> Result<()> {
        let mut line = serde_json::to_vec(reply)?;
        line.push(b'\n');
        self.0.write_all(&line)?;
        self.0.write_all(pixels)?;
        Ok(self.0.flush()?)
    }
}

/// The pipe to the app. What a scene prints goes to standard error instead of between the
/// pictures.
#[cfg(unix)]
fn own_output() -> Result<File> {
    let pipe = rustix::io::dup(std::io::stdout())?;
    rustix::stdio::dup2_stdout(std::io::stderr())?;
    Ok(File::from(pipe))
}

#[cfg(not(unix))]
fn own_output() -> Result<File> {
    Err("The app cannot run scenes on this system yet.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_is_told_in_its_own_words() {
        let error = "\nFailure\nrender_frame panicked at frame 3 (0.100s): too many: 4";
        assert_eq!(reason(error), "too many: 4");
        assert_eq!(reason("No encoder"), "No encoder");
    }

    #[test]
    fn colors_are_multiplied_with_their_alpha_and_red_comes_first() {
        let mut pixels = [10, 20, 30, 255, 100, 50, 200, 128, 9, 9, 9, 0];
        premultiply(&mut pixels);
        assert_eq!(pixels, [30, 20, 10, 255, 100, 25, 50, 128, 0, 0, 0, 0]);
    }
}
