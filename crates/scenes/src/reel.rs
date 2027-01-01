//! The scenes of a project, laid end to end, as the program draws them.
//!
//! The app keeps the timeline: it puts each scene where its clip is, over and under the other
//! clips. So the program needs to know nothing but which frame of which scene to draw, alone and
//! as large as the video.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use emotion_project::{Content, Media, Project, Track};

use crate::host::{Hosts, Trouble};
use crate::wire::Ask;

/// The longest side of a picture. A scene in a larger box is enlarged.
const LONGEST: f64 = 3840.0;

/// A picture of a scene, as packed premultiplied RGBA.
#[derive(Debug, PartialEq)]
pub struct Layer {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub struct Reel {
    hosts: Arc<Hosts>,
    id: u64,
    /// The message that shows it to a program.
    open: String,
    project: Project,
    scale: f64,
    /// Where each clip begins.
    starts: HashMap<String, u32>,
    /// Scenes that end their program. They are not tried again, as each try takes seconds.
    broken: Mutex<HashMap<String, String>>,
}

impl Reel {
    /// The scenes of `project` for an output `scale` times its size.
    pub fn new(hosts: &Arc<Hosts>, project: &Project, scale: f64) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let (project, starts, scale) = lay_out(project, scale);
        let ask = Ask::Open {
            project: Box::new(project.clone()),
            scale,
        };
        // Numbers, words and maps always become JSON.
        let open = serde_json::to_string(&ask).unwrap_or_default();
        Self {
            hosts: hosts.clone(),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            open,
            project,
            scale,
            starts,
            broken: Mutex::default(),
        }
    }

    /// Whether another project is drawn in the same way.
    pub fn is_of(&self, project: &Project, scale: f64) -> bool {
        let (project, _, scale) = lay_out(project, scale);
        self.project == project && self.scale == scale
    }

    pub fn hosts(&self) -> &Arc<Hosts> {
        &self.hosts
    }

    /// Draws a clip `at` frames after its start.
    pub fn draw(&self, clip: &str, at: u32, light: bool) -> Result<Layer, String> {
        let broken = || self.broken.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(why) = broken().get(clip) {
            return Err(why.clone());
        }
        let start = self.starts.get(clip).ok_or("there is no such scene")?;
        let frame = start.saturating_add(at);
        let drawn = self.hosts.draw(self.id, &self.open, frame, light);
        drawn.map_err(|trouble| match trouble {
            Trouble::Frame(why) => why,
            Trouble::Program(why) => {
                broken().insert(clip.into(), why.clone());
                why
            }
        })
    }
}

/// The size a scene draws in: it has the shape of its box and is as large as fits into the video.
/// So a scene looks the same however large its box is, and one over the whole video has its size.
pub fn canvas([w, h]: [f32; 2], [width, height]: [f32; 2]) -> [f32; 2] {
    let grown = (width / w).min(height / h);
    // Steps, so that a box that grows evenly keeps its canvas.
    [w, h].map(|side| ((side * grown * 10.0).round() / 10.0).max(0.1))
}

fn lay_out(project: &Project, scale: f64) -> (Project, HashMap<String, u32>, f64) {
    let [width, height] = project.size.pixels().map(|side| side as f32);
    let mut starts = HashMap::new();
    let mut end = 0_u32;
    let mut largest = 0_f32;
    let mut clips = Vec::new();
    for clip in &project.clips {
        let mut clip = clip.clone();
        let Content::Scene {
            x,
            y,
            width: w,
            height: h,
            ..
        } = &mut clip.content
        else {
            continue;
        };
        largest = largest.max(*w / width).max(*h / height);
        (*x, *y) = (0.0, 0.0);
        [*w, *h] = canvas([*w, *h], [width, height]);
        starts.insert(clip.id.clone(), end);
        clip.start = end;
        end = end.saturating_add(clip.duration);
        clip.track = "scenes".into();
        clip.label = String::new();
        clip.motion = [[0.0; 2]; 2];
        clip.fade = [0; 2];
        clips.push(clip);
    }
    let mut assets = project.assets.clone();
    // The code can name a font by its family, which no clip tells.
    assets.retain(|asset| {
        asset.media == Media::Font || clips.iter().any(|clip| clip.content.uses(&asset.id))
    });
    let track = Track {
        id: "scenes".into(),
        ..Track::default()
    };
    let reel = Project {
        size: project.size,
        fps: project.fps,
        duration: end,
        clips,
        tracks: vec![track],
        assets,
        ..Project::new("Scenes")
    };
    let most = LONGEST / f64::from(width.max(height));
    // A small box needs fewer pixels, a large one more. In steps, so that not every move of a
    // handle is another reel.
    let largest = (largest * 4.0).ceil() / 4.0;
    let scale = (scale * f64::from(largest)).min(most).max(0.01);
    (reel, starts, scale)
}

#[cfg(test)]
mod tests {
    use emotion_project::Clip;

    use super::*;

    #[test]
    fn only_scenes_are_in_the_reel_and_moving_one_changes_nothing() {
        let mut project = Project::demo();
        for (id, start) in [("a", 10), ("b", 5)] {
            project.clips.push(Clip {
                id: id.into(),
                track: "shapes".into(),
                label: id.into(),
                start,
                duration: 50,
                content: Content::Scene {
                    scene: "bars".into(),
                    x: 100.0,
                    y: 0.0,
                    width: 960.0,
                    height: 270.0,
                    source_duration: None,
                    from: 3,
                    props: Default::default(),
                },
                motion: [[5.0, 0.0], [0.0, 0.0]],
                fade: [4, 4],
            });
        }
        let (reel, starts, scale) = lay_out(&project, 1.0);
        assert_eq!((starts["a"], starts["b"], reel.duration), (0, 50, 100));
        assert_eq!(reel.clips.len(), 2);
        assert_eq!(reel.clips[1].content.from(), 3);
        assert_eq!(scale, 0.5);
        reel.check().unwrap();

        let moved = project.clips.last_mut().unwrap();
        moved.start = 90;
        moved.content.shift([10.0, 20.0]);
        assert_eq!(lay_out(&project, 1.0).0, reel);
    }

    #[test]
    fn a_canvas_has_the_shape_of_its_box() {
        let video = [1920.0, 1080.0];
        assert_eq!(canvas([1920.0, 1080.0], video), video);
        assert_eq!(canvas([480.0, 270.0], video), video);
        assert_eq!(canvas([300.0, 300.0], video), [1080.0, 1080.0]);
        assert_eq!(canvas([3840.0, 540.0], video), [1920.0, 270.0]);
        // Nothing can be drawn in a box without a size, and nothing breaks.
        assert!(
            canvas([0.0, 10.0], video)
                .iter()
                .all(|side| side.is_finite())
        );
    }
}
