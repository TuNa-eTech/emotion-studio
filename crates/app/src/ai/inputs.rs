//! Resolve references exclusively against a send-time snapshot. The agent
//! can select a pin and its role, never additional layers, sound or a file path.
use crate::{request::Attachment, timeline_refs::Reference};
use emotion_ai_core::{
    Answer,
    visual::{Pin, Role},
};
use emotion_project::{Asset, Clip, Files, Media, Project};
use emotion_render::{Export, Progress, Quality};
use serde::Serialize;
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

const CHANGED: &str = "Reference changed or missing. Refresh it before sending.";
const INVALID: &str = "Choose an image, a video or a single timeline clip.";
const FAILED: &str = "Couldn’t prepare the reference. Check its original file and disk space.";

#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Source {
    Media(String),
    Timeline(Box<Reference>),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Input {
    pub name: String,
    pub source: Source,
    pub role: Role,
    pub sound: bool,
    pub preview: bool,
    pub video: bool,
}

pub fn available(p: &Project, attachments: &[Attachment]) -> Vec<Input> {
    attachments
        .iter()
        .filter_map(|a| {
            let (source, role, sound, preview, video) = match a {
                Attachment::Asset { id, .. } => {
                    let media = p.asset(id).map(|v| v.media);
                    // Fonts and documents are for the agent, not for a generator.
                    if media.is_some_and(|m| !m.is_playable()) {
                        return None;
                    }
                    let video = !matches!(media, Some(Media::Image { .. }));
                    (Source::Media(id.clone()), None, false, false, video)
                }
                Attachment::Timeline(t) => {
                    let video = t.range.is_some()
                        || t.ids().any(|id| {
                            p.clip(id).is_some_and(|c| {
                                matches!(c.content, emotion_project::Content::Video { .. })
                            })
                        });
                    (
                        Source::Timeline(t.clone()),
                        t.role,
                        t.sound,
                        t.preview,
                        video,
                    )
                }
                _ => return None,
            };
            Some(Input {
                name: a.name().to_owned(),
                source,
                role: role.unwrap_or(if video {
                    Role::VideoReference
                } else {
                    Role::Reference
                }),
                sound,
                preview,
                video,
            })
        })
        .collect()
}

pub fn resolve(available: &[Input], pins: &[Pin]) -> Answer<Vec<Input>> {
    pins.iter()
        .map(|pin| {
            let mut input = available
                .get(pin.reference.checked_sub(1).ok_or(INVALID)?)
                .ok_or(INVALID)?
                .clone();
            if let Source::Timeline(t) = &input.source
                && t.role.is_some_and(|role| role != pin.role)
            {
                return Err("Keep the selected frame role.".into());
            }
            input.role = pin.role;
            input.sound &= pin.role.video();
            Ok(input)
        })
        .collect()
}

impl Input {
    pub fn verify(&self, p: &Project, files: &Files, project: &str) -> Answer<()> {
        let (scene, _) = self.scene(p, project)?;
        for asset in &scene.assets {
            original(files, asset)?;
        }
        Ok(())
    }
    pub fn scene(&self, p: &Project, project: &str) -> Answer<(Project, Range<u32>)> {
        let (mut scene, range) = match &self.source {
            Source::Media(id) => {
                let asset = p.asset(id).ok_or(CHANGED)?;
                if asset.media.size().is_none()
                    || self.role == Role::VideoReference
                        && !matches!(asset.media, Media::Video { .. })
                {
                    return Err(INVALID.into());
                }
                let mut scene = Project::new("");
                scene.fps = p.fps;
                scene.size = p.size;
                scene.duration = asset.media.frames().unwrap_or(1);
                scene.assets.push(asset.clone());
                scene.clips.push(Clip {
                    id: "input".into(),
                    track: scene.tracks[0].id.clone(),
                    label: "".into(),
                    start: 0,
                    duration: scene.duration,
                    content: asset.content(scene.size.pixels()).ok_or(INVALID)?,
                    motion: [[0.; 2]; 2],
                    fade: [0; 2],
                });
                let range = 0..scene.duration;
                (scene, range)
            }
            Source::Timeline(t) => {
                if t.project != project || !t.check_input(p) {
                    return Err(CHANGED.into());
                }
                let mut scene = p.clone();
                let mut ids = t.ids();
                let single = ids
                    .next()
                    .and_then(|id| p.clip(id))
                    .filter(|_| ids.next().is_none());
                let range = t
                    .range
                    .clone()
                    .or_else(|| single.map(|c| c.start..c.end()))
                    .unwrap_or(t.frame..t.frame + 1);
                if range.is_empty() || range.end > p.duration {
                    return Err(CHANGED.into());
                }
                if !self.preview {
                    let c = single.ok_or("Choose one source clip or switch to Preview.")?;
                    if c.start > range.start
                        || c.end() < range.end
                        || c.content.asset().is_none()
                        || (self.role == Role::VideoReference
                            || self.role == Role::Source && self.video)
                            && !matches!(c.content, emotion_project::Content::Video { .. })
                    {
                        return Err(INVALID.into());
                    }
                    scene.clips.retain(|v| v.id == c.id);
                    scene.tracks.retain(|track| track.id == c.track);
                    for track in &mut scene.tracks {
                        track.hidden = false;
                    }
                }
                (scene, range)
            }
        };
        // Preserve original coordinates, in-points, motion and fades. There is
        // no playback-rate override in the current v5 project document.
        if !self.sound || !self.role.video() {
            for track in &mut scene.tracks {
                track.muted = true;
            }
        }
        scene
            .clips
            .retain(|c| c.start < range.end && c.end() > range.start);
        scene
            .assets
            .retain(|a| scene.clips.iter().any(|c| c.content.uses(&a.id)));
        scene.cover = None;
        Ok((scene, range))
    }
}

fn original(files: &Files, a: &Asset) -> Answer<PathBuf> {
    let path = files.asset(a);
    if files.assets.is_symlink()
        || path.parent() != Some(files.assets.as_path())
        || !a.file.starts_with(&format!("{}.", a.id))
        || !path.symlink_metadata().is_ok_and(|m| m.is_file())
        || emotion_library::fingerprint(&path).map_err(|_| CHANGED)? != a.id
    {
        return Err(CHANGED.into());
    }
    Ok(path)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    pub role: Role,
    pub mime_type: &'static str,
    pub size_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub duration_ms: Option<u32>,
    pub has_audio: bool,
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(skip)]
    pub hash: String,
}
pub struct Bundle {
    _temp: tempfile::TempDir,
    pub files: Vec<Prepared>,
}
impl Bundle {
    pub fn prepare(
        p: &Project,
        files: &Arc<Files>,
        project: &str,
        inputs: &[Input],
    ) -> Answer<Self> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let prepared = inputs
            .iter()
            .enumerate()
            .map(|(i, input)| prepare(p, files, project, input, dir.path(), i))
            .collect::<Answer<Vec<_>>>()?;
        Ok(Self {
            _temp: dir,
            files: prepared,
        })
    }
}
fn prepare(
    p: &Project,
    files: &Arc<Files>,
    project: &str,
    input: &Input,
    dir: &Path,
    index: usize,
) -> Answer<Prepared> {
    let (scene, range) = input.scene(p, project)?;
    let video = input.role.video() && (input.video || input.preview);
    if video && range.len() > scene.fps as usize * 60 {
        return Err("Select up to 60 seconds.".into());
    }
    for asset in &scene.assets {
        original(files, asset)?;
    }
    let raw = if let Source::Media(id) = &input.source
        && let Some(a) = scene.asset(id)
        && matches!(a.media, Media::Image { .. })
        && let Some((_, ext)) = a.file.rsplit_once('.')
        && matches!(ext, "jpg" | "jpeg" | "png")
    {
        Some((a, ext))
    } else {
        None
    };
    let ext = raw.map_or(if video { "mp4" } else { "png" }, |(_, ext)| ext);
    let path = dir.join(format!("reference-{}.{ext}", index + 1));
    let frame = if input.role == Role::Last {
        range.end - 1
    } else {
        range.start
    };
    let scene = Arc::new(scene.clone());
    if let Some((asset, _)) = raw {
        std::fs::copy(files.asset(asset), &path).map_err(|_| FAILED)?;
        if emotion_library::fingerprint(&path).map_err(|_| FAILED)? != asset.id {
            return Err(CHANGED.into());
        }
    } else if video {
        emotion_render::export_range(
            &scene,
            files,
            Export {
                scale: 1.,
                quality: Quality::Good,
            },
            range,
            &path,
            &Arc::new(Progress::default()),
        )
        .map_err(|_| FAILED)?;
    } else {
        emotion_render::still(scene.clone(), files, frame, 1., &path).map_err(|_| FAILED)?;
    }
    let size_bytes = path.metadata().map_err(|_| FAILED)?.len();
    if size_bytes == 0 || size_bytes > (if video { 64 } else { 8 }) * 1024 * 1024 {
        return Err("Maximum size is 8 MB per image or 64 MB per video.".into());
    }
    let ([width, height], duration_ms, has_audio) =
        match emotion_render::probe(&path).map_err(|_| FAILED)? {
            emotion_render::Probe::Image { size } => (size, None, false),
            emotion_render::Probe::Video {
                size,
                seconds,
                sound,
                ..
            } => (size, Some((seconds * 1000.).round() as u32), sound),
            _ => return Err(INVALID.into()),
        };
    if has_audio && !input.sound {
        return Err("Couldn’t remove the audio track.".into());
    }
    let mime_type = match ext {
        "png" => "image/png",
        "mp4" => "video/mp4",
        _ => "image/jpeg",
    };
    let hash = emotion_library::fingerprint(&path).map_err(|_| FAILED)?;
    Ok(Prepared {
        role: input.role,
        path,
        mime_type,
        size_bytes,
        width,
        height,
        duration_ms,
        has_audio,
        hash,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::importer;
    use emotion_project::{Content, Track};
    use std::process::Command;

    fn pixel(file: &Path) -> [u8; 3] {
        let result = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(file)
            .args([
                "-frames:v",
                "1",
                "-vf",
                "crop=2:2:100:100",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-",
            ])
            .output()
            .unwrap();
        assert!(result.status.success());
        result.stdout[..3].try_into().unwrap()
    }
    #[test]
    fn five_seconds_from_original_excludes_other_layers_until_preview_and_sound_are_selected() {
        verify_rendered_inputs(|_, _, _| {});
    }
    pub(crate) fn verify_rendered_inputs(verify: impl FnOnce(&Prepared, &Prepared, &Prepared)) {
        let _encoder = crate::test_encoder();
        let root = tempfile::tempdir().unwrap();
        let lib = emotion_library::Library::open(root.path()).unwrap();
        let mut doc = Project::new("Five seconds");
        let id = lib.create(&doc).unwrap();
        let files = Arc::new(lib.files(&id));
        let video = root.path().join("original.mp4");
        // The first second is red. The in-point should be blue, the last frame green.
        let result=Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i",
            "color=red:s=640x360:r=30:d=7,drawbox=c=blue:t=fill:enable='between(t,1,4)',drawbox=c=green:t=fill:enable='gte(t,4)'",
            "-f","lavfi","-i","sine=frequency=440:duration=7","-c:v","h264_videotoolbox","-c:a","aac"]).arg(&video).status().unwrap();
        assert!(result.success());
        let a = importer::import(&lib, &id, doc.fps, &video, None).unwrap();
        let mut content = a.content(doc.size.pixels()).unwrap();
        content.set_from(15);
        let clip = |id: &str, track: &str, content| Clip {
            id: id.into(),
            track: track.into(),
            label: id.into(),
            start: 15,
            duration: 180,
            content,
            motion: [[0.; 2]; 2],
            fade: [0; 2],
        };
        doc.clips.push(clip("shot", "track-1", content));
        for id in ["logo", "captions", "music"] {
            doc.tracks.push(Track {
                id: id.into(),
                ..Default::default()
            });
        }
        doc.clips.push(clip(
            "logo",
            "logo",
            Content::Rect {
                x: 0.,
                y: 0.,
                width: 300.,
                height: 300.,
                radius: 0.,
                fill: "#ffffff".into(),
            },
        ));
        doc.clips.push(clip(
            "caption",
            "captions",
            Content::Text {
                style: Default::default(),
                x: 100.,
                y: 600.,
                size: 50.,
                fill: "#ffffff".into(),
                text: "Caption".into(),
                font: None,
            },
        ));
        doc.clips.push(clip(
            "tone",
            "music",
            Content::Audio {
                asset: a.id.clone(),
                from: 0,
                volume: 0.5,
            },
        ));
        doc.assets.push(a.clone());
        doc.settle();
        let t = Reference::capture(&id, &doc, &["shot".into()].into(), Some(30..180), 30);
        let mut input = Input {
            source: Source::Timeline(Box::new(t)),
            name: "Shot".into(),
            sound: false,
            role: Role::Source,
            video: true,
            preview: false,
        };
        let make = |v: &Input| Bundle::prepare(&doc, &files, &id, std::slice::from_ref(v)).unwrap();
        let (isolated, range) = input.scene(&doc, &id).unwrap();
        assert_eq!(isolated.clips.len(), 1);
        assert_eq!(
            isolated.clips[0].content.from() + range.start - isolated.clips[0].start,
            30
        );
        assert_eq!(isolated.heard().count(), 0);
        let source = make(&input);
        assert!(!source.files[0].has_audio);
        assert!(source.files[0].duration_ms.unwrap().abs_diff(5000) < 50);
        assert!(pixel(&source.files[0].path)[2] > 180);
        input.sound = true;
        assert_eq!(input.scene(&doc, &id).unwrap().0.heard().count(), 1);
        input.preview = true;
        let mixed = input.scene(&doc, &id).unwrap().0;
        assert_eq!((mixed.heard().count(), mixed.clips.len()), (2, 4));
        let preview = make(&input);
        assert!(preview.files[0].has_audio);
        assert!(pixel(&preview.files[0].path).iter().all(|c| *c > 210));
        input.preview = false;
        input.sound = false;
        input.role = Role::Last;
        let last = make(&input);
        assert!(pixel(&last.files[0].path)[1] > 90);
        verify(&source.files[0], &preview.files[0], &last.files[0]);
        let mut changed = doc.clone();
        changed.clips[0].content.set_from(16);
        assert!(input.scene(&changed, &id).is_err());
        std::fs::write(files.asset(&a), b"changed").unwrap();
        assert!(Bundle::prepare(&doc, &files, &id, &[input]).is_err());
    }
}
