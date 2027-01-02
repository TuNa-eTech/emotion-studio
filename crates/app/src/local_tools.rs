//! Typed local edits. Planning works on a private document so a rejected step
//! cannot leave a partially edited timeline. Commit only through History.
use crate::chat_local::Draft;
use crate::request::Attachment;
use crate::timeline::timecode;
use emotion_project::{Clip, Content, Edit, Gesture, Project, Track};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ops::Range;
mod placement;
pub(crate) use placement::{Call as PlaceCall, Placement, unquoted};

macro_rules! catalog {
    ($($op:ident => ($id:literal,$name:literal,$group:literal,$detail:literal,$value:expr)),+ $(,)?)=>{
        #[derive(Clone, Copy, Debug, PartialEq,Eq,Serialize,Deserialize)]
        pub enum Op { $($op),+ }
        impl Op {
            pub const ALL:&[Self]=&[$(Self::$op),+];
            pub fn id(self)->&'static str {match self { $(Self::$op=>$id),+ }}
            pub fn label(self)->&'static str {match self { $(Self::$op=>$name),+ }}
            pub fn group(self)->&'static str {match self { $(Self::$op=>$group),+ }}
            pub fn detail(self)->&'static str {match self { $(Self::$op=>$detail),+ }}
            pub fn initial(self)->i32 {match self { $(Self::$op=>$value),+ }}
        }
    }
}
catalog! {
    Music=>("music","Lower music","Mix","Set the Music track level · hạ nhạc nền",35),
    Split=>("split","Split clip","Edit","Cut at the playhead · chia cắt",0),
    FadeIn=>("fade","Fade in","Mix","Fade picture and sound in · tăng dần",12),
    Check=>("check","Check project","Review","Check document and sources · kiểm tra",0),
    Still=>("frame","Grab frame","Review","Render a still on this device · ảnh",0),
    Compare=>("compare","Compare frames","Review","Frames before and at the cut",0),
    Inspect=>("inspect","Inspect selection","Review","Show clip IDs and source times",0),
    Missing=>("missing","Find missing media","Review","Check each source file",0),
    Notes=>("notes","Review notes","Review","Unresolved notes and chapters · ghi chú",0),
    Move=>("move","Move","Edit","Shift by frames · di chuyển",15),
    TrimIn=>("trim","Trim start","Edit","Shorten the start by frames · cắt đầu",10),
    TrimOut=>("trim-end","Trim end","Edit","Shorten the end by frames · cắt cuối",10),
    Duplicate=>("duplicate","Duplicate","Edit","Copy after selection · nhân đôi",0),
    Gain=>("gain","Gain","Mix","Set volume · âm lượng",80),
    FadeOut=>("fade-out","Fade out","Mix","Fade picture and sound out · giảm dần",12),
    Mute=>("mute","Mute","Mix","Silence selected clips · tắt tiếng",0),
    Title=>("title","Add title","Create","Use the message as editable text · tiêu đề",90),
    Insert=>("insert","Insert media","Create","Place a pinned project file",0),
    Preset=>("preset","Apply preset","Create","Insert a pinned Catalog design",0),
    Board=>("storyboard","Storyboard","Create","One editable scene per line",90),
    Captions=>("captions","Import captions","Create","Paste SRT or VTT · phụ đề",0),
    Transcribe=>("transcribe","Transcribe","Model","Local Whisper to captions · chép lời",0),
    Speak=>("speak","Voiceover","Create","Emotion or personal API key · đọc lời",0),
    Clean=>("clean","Clean sound","Mix","Denoise the selected take to a new file",0),
    AudioFx=>("audio-fx","Audio FX","Mix","Normalize a new copy of the take",0),
    Cutout=>("cutout","Remove background","Model","Local ONNX mask for an image",0),
    Sync=>("sync","Line up cameras","Mix","Match two recordings by sound",0),
    Cameras=>("cameras","Cut cameras","Edit","Alternate synced angles at the playhead",0),
    Prompt=>("assistant","Plan an edit","Model","Ask a local language model for steps",0),
    Eleven=>("elevenlabs","ElevenLabs voice","Service","Voiceover with your own key",0),
    Export=>("export","Export video","Create","Choose an MP4 destination · xuất video",0),
}
impl Op {
    pub(crate) fn value_range(self) -> std::ops::RangeInclusive<i32> {
        match self {
            Op::Captions => 0..=crate::local_tools::CAPTION_STYLES.len() as i32 - 1,
            Op::Gain | Op::Music => 0..=200,
            Op::Move => -36000..=36000,
            Op::FadeIn | Op::FadeOut | Op::TrimIn | Op::TrimOut | Op::Title | Op::Board => {
                1..=36000
            }
            _ => 0..=0,
        }
    }
}
use Op::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub op: Op,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    pub value: i32,
    #[serde(default)]
    pub ripple: bool,
    #[serde(default)]
    pub whole: bool,
    #[serde(default)]
    pub frame: Option<u32>,
    #[serde(default)]
    pub target: Option<crate::timeline_refs::Reference>,
}
impl Step {
    pub fn new(op: Op) -> Self {
        Self {
            op,
            value: op.initial(),
            voice: None,
            ripple: false,
            whole: false,
            frame: None,
            target: None,
        }
    }
    pub fn name(&self) -> String {
        let unit = match self.op {
            Speak => self
                .voice
                .as_ref()
                .map_or_else(String::new, |v| format!(" · {v}")),
            Captions => format!(" · {}", caption_style(self.value).name),
            Music | Gain => format!(" · {}%", self.value),
            Move | TrimIn | TrimOut | FadeIn | FadeOut | Title | Board => {
                format!(" · {}f", self.value)
            }
            _ => String::new(),
        };
        format!(
            "{}{unit}{}{}{}{}",
            self.op.label(),
            self.frame.map(|f| format!(" · f{f}")).unwrap_or_default(),
            if self.whole { " · whole" } else { "" },
            if self.ripple { " · Ripple" } else { "" },
            if self.target.is_some() {
                " · pinned"
            } else {
                ""
            }
        )
    }
}
#[derive(Default)]
pub struct Plan {
    pub edits: Vec<Edit>,
    pub lines: Vec<String>,
    pub frames: Vec<u32>,
    pub jobs: Vec<Op>,
    pub export: bool,
    pub selection: Vec<String>,
}

fn push(p: &mut Project, plan: &mut Plan, e: Edit) -> Result<(), String> {
    p.apply(e.clone()).map_err(|e| e.to_string())?;
    plan.edits.push(e);
    Ok(())
}
fn split(p: &mut Project, plan: &mut Plan, id: &str, at: u32) -> Result<String, String> {
    let second = p.free_ids("clip").next().unwrap();
    push(
        p,
        plan,
        Edit::Split {
            clip: id.into(),
            at,
            second: second.clone(),
        },
    )?;
    Ok(second)
}
fn layer(p: &mut Project, plan: &mut Plan, name: &str) -> Result<String, String> {
    let id = p.free_ids("track").next().unwrap();
    push(
        p,
        plan,
        Edit::AddTrack {
            track: Track {
                id: id.clone(),
                name: name.into(),
                ..Default::default()
            },
            at: p.tracks.len(),
        },
    )?;
    Ok(id)
}
pub struct CaptionStyle {
    pub name: &'static str,
    pub color: &'static str,
    scale: f32,
}
pub const CAPTION_STYLES: [CaptionStyle; 3] = [
    CaptionStyle {
        name: "Clean",
        color: "#ffffff",
        scale: 0.045,
    },
    CaptionStyle {
        name: "Sunlight",
        color: "#ffe05a",
        scale: 0.056,
    },
    CaptionStyle {
        name: "Mint",
        color: "#77efd3",
        scale: 0.05,
    },
];
pub fn caption_style(value: i32) -> &'static CaptionStyle {
    CAPTION_STYLES
        .get(value as usize)
        .unwrap_or(&CAPTION_STYLES[0])
}

fn text_clip(
    p: &mut Project,
    plan: &mut Plan,
    track: &str,
    span: Range<u32>,
    text: &str,
    caption: Option<&CaptionStyle>,
) -> Result<(), String> {
    let [w, h] = p.size.pixels().map(|n| n as f32);
    let id = p.free_ids("clip").next().unwrap();
    let clip = Clip {
        id: id.clone(),
        label: text.chars().take(50).collect(),
        track: track.into(),
        start: span.start,
        duration: span.end - span.start,
        content: Content::Text {
            style: Default::default(),
            font: None,
            x: w * 0.5,
            y: h * if caption.is_some() { 0.86 } else { 0.5 },
            size: (w.min(h) * caption.map_or(0.07, |s| s.scale)).max(12.),
            fill: caption.map_or("#ffffff", |s| s.color).into(),
            text: text.into(),
        },
        motion: [[0.; 2]; 2],
        fade: [0; 2],
    };
    plan.selection.push(id);
    push(p, plan, Edit::Add { clip })
}

fn timestamp(t: &str, fps: u32) -> Option<u32> {
    let mut parts = t.split_whitespace().next()?.split(':').rev();
    let last = parts.next()?.replace(',', ".");
    let secs = last.parse::<f64>().ok()?;
    let min = parts.next()?.parse::<u32>().ok()?;
    let h = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    if !(0.0..60.).contains(&secs) || min >= 60 || parts.next().is_some() {
        return None;
    }
    let at = (f64::from(h) * 3600. + f64::from(min) * 60. + secs) * f64::from(fps);
    (at < f64::from(u32::MAX)).then_some(at.round() as u32)
}
pub fn subtitles(s: &str, fps: u32) -> Result<Vec<(Range<u32>, String)>, String> {
    let src = s.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut cues = vec![];
    for block in src.split("\n\n").map(str::trim).filter(|s| !s.is_empty()) {
        if block.starts_with("WEBVTT") || block.starts_with("NOTE ") {
            continue;
        }
        let mut lines = block.lines();
        let (start, end) = lines
            .find_map(|s| s.split_once("-->"))
            .ok_or("Paste SRT or WebVTT with timecodes")?;
        let a = timestamp(start, fps).ok_or("Invalid start time")?;
        let b = timestamp(end, fps).ok_or("Invalid end time")?;
        let words = lines.collect::<Vec<_>>().join(" ");
        if b <= a || words.trim().is_empty() || words.contains("-->") {
            return Err("Each caption needs text and a positive duration".into());
        }
        cues.push((a..b, words));
        if cues.len() > 5000 {
            return Err("Import up to 5,000 cues at a time".into());
        }
    }
    if cues.is_empty() {
        return Err("No cues found. Paste SRT or WebVTT.".into());
    }
    Ok(cues)
}
pub fn captions(
    p: &mut Project,
    plan: &mut Plan,
    s: &str,
    offset: u32,
    limit: u32,
) -> Result<(), String> {
    styled_captions(p, plan, s, offset, limit, 0)
}
fn styled_captions(
    p: &mut Project,
    plan: &mut Plan,
    s: &str,
    offset: u32,
    limit: u32,
    style: i32,
) -> Result<(), String> {
    let cues = subtitles(s, p.fps)?;
    let track = layer(p, plan, "Captions")?;
    for (r, words) in cues {
        let span = offset.saturating_add(r.start)..offset.saturating_add(r.end).min(limit);
        if span.start < span.end {
            text_clip(p, plan, &track, span, &words, Some(caption_style(style)))?
        }
    }
    if p.on_track(&track).next().is_none() {
        return Err("No captions inside the selected time".into());
    }
    Ok(())
}
fn range_for(d: &Draft, step: &Step) -> Option<Range<u32>> {
    if step.whole {
        return None;
    }
    step.target
        .as_ref()
        .map(|r| r.range.clone())
        .unwrap_or_else(|| d.range.clone())
}
pub fn targets(p: &Project, d: &Draft, step: &Step) -> Result<Vec<Clip>, String> {
    let mut ids = BTreeSet::new();
    if let Some(r) = &step.target {
        if r.status(p).is_some() {
            return Err("Pinned step changed. Choose its target again.".into());
        }
        ids.extend(r.ids());
    } else {
        for a in &d.request.attachments {
            if let Some(t) = a.time() {
                if t.status(p).is_some() {
                    return Err("A pin changed or went missing. Refresh it before applying.".into());
                }
                ids.extend(t.ids());
            }
            if let Attachment::Track { id, name } = a {
                if !p.tracks.iter().any(|t| t.id == *id && t.name == *name) {
                    return Err("Missing track".into());
                }
                ids.extend(p.on_track(id).map(|c| c.id.as_str()));
            }
        }
        if ids.is_empty() {
            ids.extend(d.request.picks.iter().map(|q| q.clip.as_str()))
        }
    }
    let range = range_for(d, step);
    let mut clips = Vec::new();
    for id in ids {
        clips.push(p.clip(id).ok_or("Missing clip")?.clone())
    }
    if (step.op == Music && step.target.is_none())
        || (matches!(step.op, FadeIn | FadeOut)
            && (clips.is_empty()
                || (step.target.is_none()
                    && d.steps.iter().any(|s| s.op == Music && s.target.is_none()))))
    {
        let named = p
            .tracks
            .iter()
            .filter(|t| t.name.to_lowercase().contains("music"))
            .collect::<Vec<_>>();
        if named.len() != 1 {
            return Err(
                "Select one audio track and use Gain, or name a single track Music.".into(),
            );
        }
        clips = p.on_track(&named[0].id).cloned().collect();
    } else if clips.is_empty()
        && let Some(r) = &range
    {
        clips = p
            .clips
            .iter()
            .filter(|c| c.start < r.end && r.start < c.end())
            .cloned()
            .collect()
    }
    if let Some(r) = range {
        clips.retain(|c| c.start < r.end && r.start < c.end())
    }
    Ok(clips)
}

fn mix(
    p: &mut Project,
    plan: &mut Plan,
    c: &Clip,
    step: &Step,
    range: Option<Range<u32>>,
) -> Result<(), String> {
    let mut id = c.id.clone();
    if let Some(r) = range {
        if r.end < c.end() {
            split(p, plan, &id, r.end)?;
        }
        if r.start > c.start {
            id = split(p, plan, &id, r.start)?;
        }
    }
    let part = p.clip(&id).ok_or("Clip disappeared")?;
    let edit = if matches!(step.op, FadeIn | FadeOut) {
        let mut fade = part.fade;
        fade[usize::from(step.op == FadeOut)] = step.value.clamp(0, 36000) as u32;
        Edit::SetFade { clip: id, fade }
    } else {
        let mut content = part.content.clone();
        if !content
            .asset()
            .and_then(|a| p.asset(a))
            .is_some_and(|a| a.media.has_sound())
        {
            return Err(format!("{} has no sound", c.label));
        }
        let gain = if step.op == Mute { 0 } else { step.value };
        if !(0..=200).contains(&gain) {
            return Err("Choose a gain from 0 to 200%".into());
        }
        content.set_volume(gain as f32 / 100.);
        Edit::SetContent { clip: id, content }
    };
    push(p, plan, edit)
}

/// Interpret only registered operations, never command lines or project-supplied paths.
pub fn prepare(doc: &Project, d: &Draft, missing: impl Fn(&str) -> bool) -> Result<Plan, String> {
    if d.steps.is_empty() {
        return Err("Add a tool first.".into());
    }
    if d.steps.len() > 32 {
        return Err("Choose at most 32 steps".into());
    }
    // An explicit insertion can extend the project beyond its current end.
    // A stale playhead or a range still has to point inside it.
    let extending = d.steps.iter().all(|s| s.op == Insert && s.frame.is_some());
    if (d.at >= doc.duration && !extending)
        || d.range
            .as_ref()
            .is_some_and(|r| r.start >= r.end || r.end > doc.duration)
    {
        return Err("Time changed. Pin a new range.".into());
    }
    let mut p = doc.clone();
    let mut plan = Plan::default();
    // Only follow newly created pieces when the next operation uses the same range.
    let mut mixed = std::collections::BTreeMap::<_, String>::new();
    for step in &d.steps {
        if step
            .target
            .iter()
            .chain(d.request.attachments.iter().filter_map(Attachment::time))
            .any(|t| t.project != d.project)
        {
            return Err("A pin belongs to another project.".into());
        }
        let at = step.frame.unwrap_or(d.at);
        let r = range_for(d, step);
        if (at >= p.duration && !(step.op == Insert && step.frame.is_some()))
            || r.as_ref()
                .is_some_and(|r| r.start >= r.end || r.end > p.duration)
        {
            return Err("Step time is outside the project. Pin a new time.".into());
        }
        let mut targets = targets(doc, d, step)?;
        if matches!(step.op, Music | Gain | Mute | FadeIn | FadeOut)
            && let Some(span) = &r
        {
            for c in &mut targets {
                if let Some(id) = mixed.get(&(c.id.clone(), span.start, span.end)) {
                    *c = p.clip(id).ok_or("Missing mix target")?.clone();
                }
            }
        }
        if step.op == Split {
            targets.retain(|c| c.start < at && at < c.end());
        }
        let names = targets
            .iter()
            .take(5)
            .map(|c| format!("{} ({})", c.label, c.id))
            .collect::<Vec<_>>()
            .join(", ");
        let names = if targets.len() > 5 {
            format!("{names} + {} more", targets.len() - 5)
        } else {
            names
        };
        let moment = timecode(at, p.fps);
        let scope = r
            .as_ref()
            .map(|r| format!("{} – {}", timecode(r.start, p.fps), timecode(r.end, p.fps)))
            .unwrap_or_else(|| {
                if matches!(step.op, Music | Gain | FadeIn | FadeOut | Mute) {
                    "whole clips".into()
                } else {
                    String::new()
                }
            });
        let detail = match step.op {
            Check | Missing => {
                p.check().map_err(|e| e.to_string())?;
                let absent = p
                    .assets
                    .iter()
                    .filter(|a| missing(&a.id))
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>();
                if absent.is_empty() {
                    format!(
                        "{} clips · {} tracks · all sources present",
                        p.clips.len(),
                        p.tracks.len()
                    )
                } else {
                    format!("Missing · {}", absent.join(", "))
                }
            }
            Inspect => {
                if targets.is_empty() {
                    format!("Frame {at} · {moment}")
                } else {
                    targets
                        .iter()
                        .map(|c| {
                            format!(
                                "{} · {} · {} · {}–{} · source {}",
                                c.label,
                                c.id,
                                c.track,
                                c.start,
                                c.end(),
                                c.content.from()
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                }
            }
            Notes => {
                if d.notes.is_empty() {
                    "No open notes".into()
                } else {
                    d.notes.join("\n")
                }
            }
            Still | Compare => {
                let mut frames = if step.op == Compare {
                    if let Some(r) = r {
                        vec![r.start, r.end - 1]
                    } else {
                        vec![at.saturating_sub(1), at]
                    }
                } else {
                    vec![at]
                };
                frames.dedup();
                let ts = frames
                    .iter()
                    .map(|f| timecode(*f, p.fps))
                    .collect::<Vec<_>>()
                    .join(" · ");
                plan.frames.extend(frames);
                ts
            }
            Export => {
                plan.export = true;
                "Choose a path after confirmation".into()
            }
            Title | Board => {
                let text = d.request.words.trim();
                if text.is_empty() {
                    return Err("Type the title or one scene per line.".into());
                }
                let track = layer(&mut p, &mut plan, step.op.label())?;
                let mut a = r.as_ref().map_or(at, |r| r.start);
                let parts = if step.op == Title {
                    vec![text]
                } else {
                    text.lines()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .collect()
                };
                if parts.len() > 200 {
                    return Err("Up to 200 scenes at once".into());
                }
                let n = parts.len();
                for line in parts {
                    let b = match &r {
                        Some(r) if step.op == Title => r.end,
                        _ => a
                            .checked_add(step.value.clamp(1, 36000) as u32)
                            .ok_or("Title too long")?,
                    };
                    text_clip(&mut p, &mut plan, &track, a..b, line, None)?;
                    a = b;
                }
                format!("{n} text clips · {moment}")
            }
            Captions => {
                styled_captions(
                    &mut p,
                    &mut plan,
                    &d.request.words,
                    r.as_ref().map_or(0, |r| r.start),
                    r.map_or(u32::MAX, |r| r.end),
                    step.value,
                )?;
                format!("{} text clips", p.clips.len() - doc.clips.len())
            }
            Insert => {
                let mut cursor = at;
                let mut placed = vec![];
                for a in &d.request.attachments {
                    if let Attachment::Asset { id, name } = a {
                        if missing(id) {
                            return Err(format!("Locate {name} first"));
                        }
                        let (clip, edits) = crate::media_actions::adding(&p, id, None, cursor)
                            .ok_or("Pin a project file with @")?;
                        for e in edits {
                            push(&mut p, &mut plan, e)?
                        }
                        cursor = p.clip(&clip).ok_or("Missing clip")?.end();
                        placed.push(name.as_str());
                        plan.selection.push(clip);
                    }
                }
                if placed.is_empty() {
                    return Err("Pin media with @ first".into());
                }
                format!("{} · {moment}", placed.join(", "))
            }
            Preset => {
                let Some(Attachment::Preset {
                    layers,
                    name,
                    background,
                    ..
                }) = d
                    .request
                    .attachments
                    .iter()
                    .find(|a| matches!(a, Attachment::Preset { .. }))
                else {
                    return Err("Choose a Catalog preset with @".into());
                };
                let base = if *background { 0 } else { p.tracks.len() };
                let mut layers = layers.clone();
                for edit in crate::catalog::bring_code(&p, &mut layers) {
                    push(&mut p, &mut plan, edit)?;
                }
                for (base, mut clip) in (base..).zip(layers) {
                    let track = p.free_ids("track").next().unwrap();
                    push(
                        &mut p,
                        &mut plan,
                        Edit::AddTrack {
                            track: Track {
                                id: track.clone(),
                                name: clip.label.clone(),
                                ..Default::default()
                            },
                            at: base,
                        },
                    )?;
                    clip.track = track;
                    clip.id = p.free_ids("clip").next().unwrap();
                    clip.start = at.checked_add(clip.start).ok_or("Preset too long")?;
                    plan.selection.push(clip.id.clone());
                    push(&mut p, &mut plan, Edit::Add { clip })?;
                }
                format!("{name} · {moment}")
            }
            Speak | Eleven => return Err("Send Voiceover as a separate step in Chat.".into()),
            Prompt | Transcribe | Cutout | AudioFx | Clean | Sync => {
                if step.op == Prompt && d.request.words.trim().is_empty() {
                    return Err("Type the text to process".into());
                }
                if matches!(step.op, Transcribe | AudioFx | Clean | Cutout | Sync) {
                    let required = if step.op == Sync { 2 } else { 1 };
                    if targets.len() != required {
                        return Err(format!("Select {required} source clip(s)"));
                    }
                    for c in &targets {
                        let a = c
                            .content
                            .asset()
                            .and_then(|id| p.asset(id))
                            .ok_or("Select imported media")?;
                        if missing(&a.id) {
                            return Err(format!("Locate {} first", a.name));
                        }
                        if step.op == Cutout {
                            if !matches!(a.media, emotion_project::Media::Image { .. }) {
                                return Err("Select a still image clip".into());
                            }
                        } else if !a.media.has_sound() {
                            return Err("Choose a recording with sound".into());
                        }
                    }
                }
                plan.jobs.push(step.op);
                if names.is_empty() {
                    format!("{} characters", d.request.words.chars().count())
                } else {
                    names
                }
            }
            op => {
                if targets.is_empty() {
                    return Err(format!(
                        "{} · select a compatible clip at {moment}",
                        op.label()
                    ));
                }
                for c in &mut targets {
                    let live = p.clip(&c.id).ok_or("Missing clip")?;
                    if p.is_locked(&live.track) {
                        return Err(format!("{} is locked", live.track));
                    }
                    if live.duration != c.duration
                        && plan
                            .edits
                            .iter()
                            .any(|e| matches!(e,Edit::Split{clip,..} if clip==&c.id))
                    {
                        return Err(format!(
                            "{} changed in an earlier step. Review that step first.",
                            c.label
                        ));
                    }
                    *c = live.clone();
                }
                match op {
                    Duplicate => {
                        let end = targets.iter().map(Clip::end).max().unwrap();
                        let (ids, edits) = crate::actions::copies(&p, &targets, &p.groups, end)
                            .ok_or("Cannot duplicate selection")?;
                        for e in edits {
                            push(&mut p, &mut plan, e)?
                        }
                        plan.selection.extend(ids);
                    }
                    Move | TrimIn | TrimOut => {
                        let by = i64::from(step.value);
                        let gesture = if op == Move {
                            Gesture::Move {
                                clips: targets.iter().map(|c| c.id.clone()).collect(),
                                by,
                                up: 0,
                            }
                        } else {
                            if targets.len() != 1 {
                                return Err("Trim one clip at a time".into());
                            }
                            let clip = targets[0].id.clone();
                            if op == TrimIn {
                                Gesture::TrimStart {
                                    clip,
                                    by,
                                    ripple: step.ripple,
                                }
                            } else {
                                Gesture::TrimEnd {
                                    clip,
                                    by: -by,
                                    ripple: step.ripple,
                                }
                            }
                        };
                        let places = p.place(&gesture);
                        if places.is_empty() {
                            return Err("No room to move or trim".into());
                        }
                        for (clip, to) in places {
                            plan.lines.push(format!(
                                "{} → {} · {}f",
                                clip,
                                timecode(to.start, p.fps),
                                to.duration
                            ));
                            push(&mut p, &mut plan, Edit::Place { clip, to })?
                        }
                    }
                    Cameras => {
                        if targets.len() != 2
                            || targets[0].track == targets[1].track
                            || targets.iter().any(|c| {
                                !matches!(c.content, Content::Video { .. })
                                    || at <= c.start
                                    || at >= c.end()
                            })
                        {
                            return Err("Select two video angles on different tracks crossing the playhead.".into());
                        }
                        targets.sort_by_key(|c| p.track_index(&c.track));
                        let right = split(&mut p, &mut plan, &targets[1].id, at)?;
                        push(&mut p, &mut plan, Edit::Remove { clip: right })?;
                    }
                    Split => {
                        for c in targets {
                            let new = split(&mut p, &mut plan, &c.id, at)?;
                            plan.selection.push(new)
                        }
                    }
                    _ => {
                        for c in targets {
                            mix(&mut p, &mut plan, &c, step, r.clone())?;
                            if let Some(range) = &r
                                && let Some(
                                    Edit::SetFade { clip, .. } | Edit::SetContent { clip, .. },
                                ) = plan.edits.last()
                            {
                                mixed.insert((c.id, range.start, range.end), clip.clone());
                            }
                        }
                    }
                }
                format!("{names} · {moment} {scope}")
            }
        };
        plan.lines.push(format!("{}\n{detail}", step.name()));
    }
    if (!plan.jobs.is_empty() || plan.export) && d.steps.len() > 1 {
        return Err(
            "Run media generation or export separately. Keep your other steps in the draft.".into(),
        );
    }
    p.check().map_err(|e| e.to_string())?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{request::Message, timeline_refs::Reference};
    use emotion_project::{Asset, Author, History, Media};

    fn fixture() -> (Project, Draft) {
        let mut p = Project::demo();
        p.tracks.push(Track {
            id: "music".into(),
            name: "Music".into(),
            ..Default::default()
        });
        p.assets.push(Asset {
            id: "song".into(),
            file: "song.wav".into(),
            name: "song.wav".into(),
            media: Media::Audio { frames: 900 },
        });
        p.clips.push(Clip {
            id: "bed".into(),
            track: "music".into(),
            label: "Đồi thông".into(),
            content: Content::Audio {
                asset: "song".into(),
                volume: 1.,
                from: 10,
            },
            start: 0,
            duration: 300,
            fade: [0; 2],
            motion: [[0.; 2]; 2],
        });
        p.check().unwrap();
        let mut request = Message::from("Đồi thông").0.remove(0);
        let pin = Reference::capture("p", &p, &["title".into()].into(), None, 75);
        request
            .attachments
            .push(Attachment::Timeline(Box::new(pin)));
        (
            p,
            Draft {
                project: "p".into(),
                at: 75,
                range: None,
                request,
                steps: vec![Step::new(Split), Step::new(Music)],
                notes: vec![],
            },
        )
    }

    #[test]
    fn split_and_mix_one_undo_and_round_trip() {
        let (p, d) = fixture();
        let saved = serde_json::to_vec(&d).unwrap();
        let mut history = History::new(p.clone().into());
        let plan = prepare(&p, &serde_json::from_slice(&saved).unwrap(), |_| false).unwrap();
        history.edit("chat", Author::You, plan.edits).unwrap();
        let changed = history.project();
        assert_eq!(changed.clip("title").unwrap().end(), 75);
        assert!(matches!(
            changed.clip("bed").unwrap().content,
            Content::Audio { volume: 0.35, .. }
        ));
        assert!(prepare(changed, &d, |_| false).is_err());
        assert!(history.undo());
        assert_eq!(**history.project(), p);
        assert!(history.redo());
    }

    #[test]
    fn locked_second_step_or_missing_pin_rejects_everything() {
        let (mut p, d) = fixture();
        p.tracks.last_mut().unwrap().locked = true;
        assert!(prepare(&p, &d, |_| false).err().unwrap().contains("locked"));
        assert_eq!(p.clip("title").unwrap().duration, 130);
        p.clips.retain(|c| c.id != "title");
        p.tracks.last_mut().unwrap().locked = false;
        assert!(prepare(&p, &d, |_| false).is_err());
    }

    #[test]
    fn mix_one_frame_preserves_source_and_both_neighbors() {
        let (p, mut d) = fixture();
        d.range = Some(30..31);
        d.steps.remove(0);
        let plan = prepare(&p, &d, |_| false).unwrap();
        let mut h = History::new(p.into());
        h.edit("gain", Author::You, plan.edits).unwrap();
        let clips = h.project().on_track("music").collect::<Vec<_>>();
        assert_eq!(clips.len(), 3);
        for c in clips {
            let Content::Audio { from, volume, .. } = c.content else {
                panic!()
            };
            assert_eq!(from, c.start + 10);
            assert_eq!(volume, if c.start == 30 { 0.35 } else { 1.0 });
        }
    }

    #[test]
    fn voice_mix_applies_to_music_in_one_range_only() {
        let (p, mut d) = fixture();
        d.steps = vec![Step::new(Music), Step::new(FadeIn)];
        d.range = Some(60..120);
        let plan = prepare(&p, &d, |_| false).unwrap();
        let mut h = History::new(p.clone().into());
        h.edit("voice mix", Author::You, plan.edits).unwrap();
        let middle = h
            .project()
            .on_track("music")
            .find(|c| c.start == 60)
            .unwrap();
        assert_eq!(middle.fade[0], 12);
        assert_eq!(middle.end(), 120);
        assert!(matches!(
            middle.content,
            Content::Audio { volume: 0.35, .. }
        ));
        assert_eq!(h.project().clip("title"), p.clip("title"));
        assert!(h.undo());
        assert_eq!(**h.project(), p);
    }
    #[test]
    fn one_shot_time_and_ambiguous_followup_are_checked() {
        let (p, mut d) = fixture();
        d.steps[0].frame = Some(42);
        d.steps[1] = Step::new(FadeIn);
        assert!(prepare(&p, &d, |_| false).is_err());
        d.steps.pop();
        let plan = prepare(&p, &d, |_| false).unwrap();
        assert!(matches!(plan.edits[0], Edit::Split { at: 42, .. }));
        d.project = "other".into();
        assert!(prepare(&p, &d, |_| false).is_err());
    }
    #[test]
    fn caption_style_changes_only_the_caption_appearance() {
        let (mut p, _) = fixture();
        let mut plan = Plan::default();
        styled_captions(
            &mut p,
            &mut plan,
            "00:00.500 --> 00:01.000\nĐồi thông",
            0,
            100,
            1,
        )
        .unwrap();
        let clip = p.clip(&plan.selection[0]).unwrap();
        assert!(
            matches!(&clip.content, Content::Text{text,fill,..} if text=="Đồi thông" && fill=="#ffe05a")
        );
        assert_eq!((clip.start, clip.end()), (15, 30));
    }
    #[test]
    fn handles_srt_and_vtt_with_trim_and_utf8() {
        let (mut p, _) = fixture();
        let vtt = "\u{feff}WEBVTT\r\n\r\n1\r\n00:00.500 --> 00:01.000 align:start\r\nĐồi\r\nthông";
        assert_eq!(
            subtitles(vtt, 30).unwrap(),
            vec![(15..30, "Đồi thông".into())]
        );
        let mut plan = Plan::default();
        captions(
            &mut p,
            &mut plan,
            "1\n00:00:00,500 --> 00:00:02,000\nXin chào",
            45,
            80,
        )
        .unwrap();
        let c = p.clip(&plan.selection[0]).unwrap();
        assert_eq!((c.start, c.end()), (60, 80));
        assert!(subtitles("0:02 --> 0:01\nX", 30).is_err());
        assert!(subtitles("00:00.20 --> 00:01\n", 30).is_err());
    }
}
