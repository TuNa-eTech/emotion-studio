use super::*;
use crate::{
    importer::Then,
    local_tools::{self, Plan},
    media_actions::adding,
};
use emotion_project::{Edit, Files, Media, Project};
use std::io::{Read, Write};
const UPLOAD: u64 = 12_000_000;
pub(super) fn source(
    p: &Project,
    files: &Files,
    id: &str,
) -> Answer<(PathBuf, String, &'static str)> {
    let a = p.asset(id).ok_or("Missing audio asset")?;
    if id.len() != 16
        || !id.bytes().all(|b| b.is_ascii_hexdigit())
        || !matches!(a.media, Media::Audio { .. })
        || files.assets.is_symlink()
    {
        return Err("Select an imported audio asset".into());
    }
    let ext = a.file.split('.').next_back().unwrap_or_default();
    let mime = match ext {
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "aac" => "audio/aac",
        _ => return Err("Unsupported recording format".into()),
    };
    if a.file != format!("{id}.{ext}") {
        return Err("Invalid audio reference".into());
    }
    let path = files.asset(a);
    let meta = path.symlink_metadata().map_err(|_| "Missing recording")?;
    if !meta.is_file() || meta.len() > UPLOAD {
        return Err("Select a regular audio file up to 12 MB".into());
    }
    Ok((path, a.name.clone(), mime))
}
fn audio_input(p: &Project, files: &Files, job: &Job) -> Answer<Audio> {
    let id = &job.request.input.asset;
    let (path, name, mime) = source(p, files, id)?;
    let mut bytes = vec![];
    crate::file_access::open_file(&path)
        .and_then(|f| f.take(UPLOAD + 1).read_to_end(&mut bytes))
        .map_err(|_| "Cannot read recording")?;
    if bytes.len() as u64 > UPLOAD
        || digest(&bytes)[..16] != *id
        || job.source != format!("{name} · {id}")
    {
        return Err("The approved recording changed. No audio sent.".into());
    }
    Ok(Audio { mime, bytes })
}
pub(super) fn execute(job: &Job, project: &Project, files: &Files, root: &Path) -> Answer<Event> {
    let req = &job.request;
    let adapter = providers::find(&req.target.provider)?;
    let audio = if req.capability.input_audio() {
        Some(audio_input(project, files, job)?)
    } else {
        None
    };
    let id = job.connection();
    if vault::revision(id)? != job.revision {
        return Err("Credential changed".into());
    }
    let key = vault::read_account(id)?;
    if vault::revision(id)? != job.revision {
        return Err("Credential changed".into());
    }
    // Only local preparation can return NotSent. From here a charge is possible.
    Ok(send(adapter, &key, job, audio, root))
}

fn send(adapter: &dyn Adapter, key: &str, job: &Job, audio: Option<Audio>, root: &Path) -> Event {
    let result = adapter
        .generate(key, &job.request, audio)
        .and_then(|o| store(root, job, o));
    Event::Completed(job.id, result)
}
// The worker can finish the file before the desktop receives its completion.
// A recovered operation may adopt that exact file, never replace a different one.
fn same_audio(path: &Path, bytes: &[u8]) -> std::io::Result<bool> {
    let mut file = crate::file_access::open_file(path)?;
    if file.metadata()?.len() != bytes.len() as u64 {
        return Ok(false);
    }
    let mut buffer = [0; 16384];
    for chunk in bytes.chunks(buffer.len()) {
        let part = &mut buffer[..chunk.len()];
        file.read_exact(part)?;
        if part != chunk {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn store(root: &Path, job: &Job, o: Output) -> Answer<ResultInfo> {
    let mut result = ResultInfo {
        text: o.text,
        request_id: o.request_id,
        usage: o.usage,
        captions: o.captions,
        ..Default::default()
    };
    if let Some((ext, bytes)) = o.file {
        let io = "Output storage failed. Check provider history.";
        let checksum = digest(&bytes);
        let filename = format!(
            "{}-{}.{}",
            job.request.capability.title().replace(' ', "-"),
            job.id,
            ext
        );
        let mut tmp = tempfile::Builder::new()
            .suffix(&format!(".{ext}"))
            .tempfile_in(root)
            .map_err(|_| io)?;
        tmp.write_all(&bytes).map_err(|_| io)?;
        tmp.as_file().sync_all().map_err(|_| io)?;
        result.duration_ms = match emotion_render::probe(tmp.path()).ok() {
            Some(emotion_render::Probe::Audio { seconds }) if seconds > 0. && seconds <= 86400. => {
                (seconds * 1000.).round() as u32
            }
            _ => return Err("Invalid generated output. Check provider history.".into()),
        };
        let path = root.join(&filename);
        if let Err(e) = tmp.persist_noclobber(&path)
            && (e.error.kind() != std::io::ErrorKind::AlreadyExists
                || job.connection() != EMOTION
                || job.operation.as_deref() != Some(result.request_id.as_str())
                || !same_audio(&path, &bytes).unwrap_or(false))
        {
            return Err(io.into());
        }
        result.file = filename;
        result.checksum = checksum;
    }
    Ok(result)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub at_ms: u32,
    pub checksum: String,
    pub captions: String,
}
fn frames(ms: u32, fps: u32) -> u32 {
    ((u64::from(ms) * u64::from(fps) + 500) / 1000) as u32
}
pub fn place(
    p: &Project,
    ids: &[String],
    items: &[Placement],
    edits: &mut Vec<Edit>,
) -> Answer<Vec<String>> {
    let mut draft = p.clone();
    for e in edits.iter().cloned() {
        draft.apply(e).map_err(|e| e.to_string())?;
    }
    let mut clips = vec![];
    let mut ids = ids.iter();
    let mut plan = Plan::default();
    for item in items {
        let at = frames(item.at_ms, draft.fps);
        let mut end = u32::MAX;
        if !item.checksum.is_empty() {
            let id = ids.next().ok_or("Missing generated asset")?;
            if !item.checksum.starts_with(id) {
                return Err("Generated media changed before import".into());
            }
            let (clip, more) = adding(&draft, id, None, at).ok_or("Cannot place media")?;
            for e in &more {
                draft.apply(e.clone()).map_err(|e| e.to_string())?;
            }
            end = draft.clip(&clip).ok_or("Missing clip")?.end();
            clips.push(clip);
            plan.edits.extend(more);
        }
        if !item.captions.is_empty() {
            local_tools::captions(&mut draft, &mut plan, &item.captions, at, end)?;
        }
    }
    if ids.next().is_some() {
        return Err("Unexpected import result".into());
    }
    draft.check().map_err(|e| e.to_string())?;
    edits.extend(plan.edits);
    Ok(clips)
}
fn placements(
    data: &Data,
    project: &str,
    plan: u64,
    resolve: impl Fn(&ResultInfo) -> Answer<PathBuf>,
) -> Answer<(Vec<PathBuf>, Vec<Placement>)> {
    let mut paths = vec![];
    let mut items = vec![];
    let mut ends = std::collections::BTreeMap::new();
    for j in data
        .jobs
        .iter()
        .filter(|j| j.project == project && j.plan == plan)
    {
        if j.active() || j.state == State::Review {
            return Err("Finish or dismiss pending steps first.".into());
        }
        let Some(o) = &j.output else { continue };
        let offset = match j.request.after {
            Some(i) => *ends.get(&(plan + i as u64)).ok_or("Missing prerequisite")?,
            None => 0u32,
        };
        let at_ms = offset.checked_add(j.request.at_ms).ok_or("Invalid time")?;
        ends.insert(j.id, at_ms.saturating_add(o.duration_ms));
        if !o.file.is_empty() {
            paths.push(resolve(o)?);
        }
        if !o.file.is_empty() || !o.captions.is_empty() {
            items.push(Placement {
                at_ms,
                checksum: o.checksum.clone(),
                captions: o.captions.clone(),
            });
        }
    }
    Ok((paths, items))
}

#[cfg(test)]
#[path = "simulator.rs"]
mod simulator;

impl Ai {
    pub fn output_path(&self, out: &ResultInfo) -> Answer<PathBuf> {
        let root = self
            .queue
            .as_ref()
            .map_err(|_| "AI storage unavailable")?
            .root();
        let path = root.join(&out.file);
        if path.parent() != Some(root) || path.is_symlink() || !path.is_file() {
            return Err("Missing output file".into());
        }
        Ok(path)
    }
    pub fn reuse(&mut self, project: &str, id: u64, original: u64) -> Answer<()> {
        let out = self
            .data()
            .and_then(|d| d.job(original))
            .and_then(|j| j.output.as_ref())
            .ok_or("Missing output")?;
        if !out.file.is_empty() {
            self.output_path(out)?;
        }
        self.change(|d| d.reuse(project, id, original))
    }
}
impl Studio {
    pub fn use_ai(&mut self, plan: u64, timeline: bool) -> Answer<()> {
        if self.chat.is_working() || self.is_importing() {
            return Err("Wait for the current edit or import.".into());
        }
        let project = self.ai_project()?;
        let data = self.ai.data().ok_or("AI storage unavailable")?;
        if data.jobs.iter().any(|j| {
            j.plan == plan
                && j.connection() == EMOTION
                && self
                    .account
                    .wallet
                    .session
                    .as_ref()
                    .is_none_or(|api| api.scope != j.revision)
        }) {
            return Err("Sign in with the original Emotion account to use this voiceover.".into());
        }
        let (paths, items) = placements(data, &project, plan, |o| self.ai.output_path(o))?;
        if timeline && !items.is_empty() {
            if paths.is_empty() {
                let mut edits = vec![];
                place(self.history.project(), &[], &items, &mut edits)?;
                self.edit("AI captions", edits);
            } else {
                self.import(paths, Then::Generated(items))
            }
        } else if !paths.is_empty() {
            self.import(paths, Then::GeneratedMedia(items))
        } else {
            return Err("No generated media or captions to import.".into());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timeline_includes_approved_offset_and_synced_captions() {
        let mut p = Project::demo();
        let asset = emotion_project::Asset {
            id: "1122334455667788".into(),
            name: "Speech.mp3".into(),
            file: "1122334455667788.mp3".into(),
            media: Media::Audio { frames: 60 },
        };
        let item = Placement {
            at_ms: 1000,
            checksum: asset.id.clone(),
            captions: "00:00:00,100 --> 00:00:00,800\nhello".into(),
        };
        let mut edits = vec![Edit::AddAsset {
            asset: asset.clone(),
        }];
        let ids = place(&p, &[asset.id], &[item], &mut edits).unwrap();
        for e in edits {
            p.apply(e).unwrap();
        }
        let added = p.clip(&ids[0]).unwrap();
        assert_eq!(added.start, p.fps);
        assert_eq!(added.duration, 60);
        assert!(p.clips.iter().any(|c| c.start == p.fps + frames(100, p.fps)
            && matches!(&c.content,emotion_project::Content::Text{text,..} if text=="hello")));
        p.check().unwrap()
    }
}
