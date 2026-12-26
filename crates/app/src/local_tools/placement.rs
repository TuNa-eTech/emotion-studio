//! Resolve a generated asset against a frozen user target. The ordinary CLI
//! revision guard and Edit path run this plan again before committing it.
use super::{Plan, push, split};
use crate::{
    ai::jobs::{Phase, Record},
    request::Request,
};
use emotion_ai_core::Answer;
use emotion_project::{Edit, Project};
use serde::{Deserialize, Serialize};
use std::ops::Range;

const STALE: &str = "The target changed. The result stays in Media.";
const NOT_REQUESTED: &str =
    "The request doesn’t authorize this timeline change. Leave the result in Media.";
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Action {
    Insert,
    Replace,
    Append,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Call {
    pub operation: String,
    pub media: String,
    action: Action,
    clip: Option<String>,
    frame: Option<u32>,
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Placement {
    action: Action,
    media: String,
    clip: Option<String>,
    range: Range<u32>,
    from: u32,
    preview: bool,
}

// A timestamp elsewhere in the prompt is scene direction. Recognize only
// a complete edit clause ending in one unambiguous destination.
fn insertion(words: &str, fps: u32, playhead: u32) -> Option<u32> {
    let text = crate::chat_picker::normalized(words);
    let terms: Vec<_> = text
        .trim_end_matches(['.', '!', ' ', ','])
        .split(|c: char| !c.is_alphanumeric() && !matches!(c, '.' | ':' | '-' | '−'))
        .filter(|s| !s.is_empty())
        .collect();
    let verb = terms.iter().position(|s| {
        matches!(
            *s,
            "insert" | "add" | "put" | "place" | "chen" | "them" | "dat"
        )
    })?;
    if verb != 0
        && !matches!(
            terms[verb - 1],
            "and" | "then" | "please" | "roi" | "va" | "hay" | "do" | "also" | "xin"
        )
    {
        return None;
    }
    let mut rest = &terms[verb + 1..];
    let object = match rest {
        [
            "the" | "this" | "that",
            "generated",
            "result" | "video" | "image" | "clip" | "audio",
            tail @ ..,
        ] => Some(tail),
        [
            "the" | "this" | "that",
            "result" | "video" | "image" | "clip" | "audio",
            tail @ ..,
        ] => Some(tail),
        [
            "it" | "this" | "that" | "result" | "clip" | "video" | "image" | "audio" | "anh"
            | "doan",
            tail @ ..,
        ] => Some(tail),
        ["ket", "qua", tail @ ..] => Some(tail),
        _ => None,
    };
    if let Some(tail) = object {
        rest = tail
    }
    let timeline = match rest {
        [
            "to" | "on" | "in" | "onto" | "into",
            "the" | "my",
            "timeline",
            tail @ ..,
        ]
        | [
            "to" | "on" | "in" | "onto" | "into" | "vao" | "len",
            "timeline",
            tail @ ..,
        ] => Some(tail),
        _ => None,
    };
    if let Some(tail) = timeline {
        rest = tail
    }
    if !matches!(terms[verb], "insert" | "chen") && object.is_none() && timeline.is_none() {
        return None;
    }
    match rest {
        []
        | ["here"]
        | ["vao", "day"]
        | ["at", "the", "playhead"]
        | ["at", "playhead"]
        | ["tai" | "vao", "playhead"] => Some(playhead),
        ["at", "frame", n] | ["frame", n] | ["tai" | "vao", "khung", n] => n.parse().ok(),
        _ => {
            let n = match rest {
                ["at", n, "seconds" | "second" | "sec" | "s"]
                | ["tai" | "vao", n, "giay"]
                | ["tai" | "vao", "giay", n]
                | ["giay", n] => *n,
                ["at" | "vao" | "tai", n] => n
                    .strip_suffix('s')
                    .or_else(|| n.contains(':').then_some(*n))?,
                _ => return None,
            };
            let parts: Vec<_> = n.split(':').collect();
            if parts.len() > 3 {
                return None;
            }
            let mut seconds = 0.;
            for (i, x) in parts.iter().enumerate() {
                if !x.chars().all(|c| c.is_ascii_digit() || c == '.')
                    || (i + 1 < parts.len() && x.contains('.'))
                {
                    return None;
                }
                let v = x.parse::<f64>().ok()?;
                if i > 0 && v >= 60. {
                    return None;
                }
                seconds = seconds * 60. + v;
            }
            let frame = (seconds * f64::from(fps)).round();
            (frame <= f64::from(u32::MAX)).then_some(frame as u32)
        }
    }
}

fn requested(words: &str, action: Action) -> bool {
    let normalized = crate::chat_picker::normalized(words);
    let terms: Vec<_> = normalized
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    if terms.iter().any(|w| {
        matches!(
            *w,
            "not" | "never" | "without" | "dont" | "khong" | "no" | "avoid"
        )
    }) || normalized.contains("don't")
        || normalized.contains("don’t")
        || words
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| matches!(word, "đừng" | "dung" | "đừng"))
    {
        return false;
    }
    // A prompt can describe a place, a background replacement or speech.
    // Require editing context. In particular Vietnamese "nơi" and "nói"
    // must never collapse to the placement verb "nối".
    let on_timeline = terms.iter().any(|t| matches!(*t, "timeline" | "playhead"));
    let directed = |verbs: &[&str], targets: &[&str]| {
        terms.iter().enumerate().any(|(i, word)| {
            if !verbs.contains(word) {
                return false;
            }
            let rest = &terms[i + 1..];
            let first = rest
                .iter()
                .find(|t| !matches!(**t, "the" | "this" | "that" | "my" | "theo"));
            first.is_some_and(|t| targets.contains(t))
        })
    };
    match action {
        Action::Insert => insertion(words, 1, 0).is_some(),
        Action::Replace => {
            directed(
                &["replace", "substitute"],
                &[
                    "it",
                    "clip",
                    "selected",
                    "range",
                    "selection",
                    "shot",
                    "section",
                    "original",
                ],
            ) || directed(&["thay"], &["clip", "doan", "vao", "cho"])
                || terms.windows(3).any(|w| {
                    w[0] == "thay"
                        && w[1] == "the"
                        && matches!(w[2], "clip" | "doan" | "vung" | "cho")
                })
        }
        Action::Append => {
            let join = words
                .to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w == "nối" || w == "noi");
            terms.ends_with(&["append"])
                || directed(&["append"], &["it", "result", "clip", "video", "to"])
                || normalized.contains("add to the end")
                || (join
                    && (on_timeline
                        || directed(&["noi"], &["vao", "clip", "cuoi", "sau", "tiep", "them"])))
        }
    }
}

impl Call {
    pub fn authorize(
        &self,
        request: &Request,
        row: &Record,
        project: &str,
        doc: &Project,
    ) -> Answer<Placement> {
        if !row.chat
            || row.phase != Phase::Imported
            || row.key != self.operation
            || request.generation.as_ref() != Some(&row.key)
            || row.project != project
            || row.placed.contains(&self.media)
            || !requested(&request.words, self.action)
        {
            return Err(NOT_REQUESTED.into());
        }
        let output = row
            .outputs
            .iter()
            .find(|o| o.media == self.media)
            .ok_or(STALE)?;
        let mut from = 0;
        let range = match self.action {
            Action::Insert => {
                if self.clip.is_some() {
                    return Err(STALE.into());
                }
                let at = insertion(&request.words, doc.fps, request.frame).ok_or(NOT_REQUESTED)?;
                if self.frame.unwrap_or(request.frame) != at {
                    return Err(NOT_REQUESTED.into());
                }
                at..at
            }
            Action::Replace | Action::Append => {
                if self.frame.is_some() {
                    return Err(STALE.into());
                }
                let target = doc.clip(self.clip.as_deref().ok_or(STALE)?).ok_or(STALE)?;
                if doc.is_locked(&target.track) {
                    return Err("The target track is locked.".into());
                }
                let mut range = target.start..target.end();
                if let Some(t) = request
                    .attachments
                    .iter()
                    .filter_map(|a| a.time())
                    .find(|t| t.ids().any(|id| id == target.id))
                {
                    let targets_source = row.source.as_ref().is_some_and(|hash| {
                        *hash == emotion_ai_core::digest(&serde_json::to_vec(t).unwrap_or_default())
                    });
                    if (self.action == Action::Append || row.source.is_some()) && !targets_source {
                        return Err(STALE.into());
                    }
                    if t.project != project || !t.check_input(doc) {
                        return Err(STALE.into());
                    }
                    if let Some(r) = &t.range {
                        range = r.clone();
                    }
                } else if self.action == Action::Append
                    || row.source.is_some()
                    || !request.picks.iter().any(|p| {
                        p.clip == target.id
                            && p.revision.as_deref()
                                == Some(&emotion_ai_core::digest(
                                    &serde_json::to_vec(target).unwrap_or_default(),
                                ))
                    })
                {
                    return Err(STALE.into());
                }
                if range.is_empty() || range.start < target.start || range.end > target.end() {
                    return Err(STALE.into());
                }
                if self.action == Action::Append {
                    if row.op != emotion_ai_core::visual::Operation::Extend
                        || !matches!(output.extension_mode.as_deref(), Some("full" | "tail"))
                    {
                        return Err(STALE.into());
                    }
                    if range.end != target.end() {
                        return Err("Select the end of the source clip.".into());
                    }
                    if output.extension_mode.as_deref() == Some("full") {
                        let len = range.end - range.start;
                        let ms = output.source_duration_ms.ok_or(STALE)?;
                        if (f64::from(ms) * f64::from(doc.fps) / 1000.).round() as u32 != len {
                            return Err(STALE.into());
                        }
                        from = len;
                    }
                }
                range
            }
        };
        Ok(Placement {
            action: self.action,
            media: self.media.clone(),
            clip: self.clip.clone(),
            range,
            from,
            preview: row.preview,
        })
    }
}

impl Placement {
    pub fn prepare(&self, doc: &Project) -> Answer<Plan> {
        let mut plan = Plan::default();
        let mut p = doc.clone();
        let asset = doc.asset(&self.media).ok_or(STALE)?;
        let start = if self.action == Action::Append {
            self.range.end
        } else {
            self.range.start
        };
        let duration = if self.action == Action::Replace {
            if asset
                .media
                .frames()
                .is_some_and(|n| n < self.range.len() as u32)
            {
                return Err("The result is shorter than the selected range.".into());
            }
            self.range.end - self.range.start
        } else {
            crate::media_actions::length(asset, doc)
                .checked_sub(self.from)
                .filter(|n| *n > 0)
                .ok_or(STALE)?
        };
        let end = start.checked_add(duration).ok_or(STALE)?;
        let target = self.clip.as_deref().and_then(|id| doc.clip(id));
        if self.preview
            && doc.clips.iter().any(|c| {
                Some(c) != target
                    && c.start < end
                    && c.end() > start
                    && doc.tracks.iter().any(|t| {
                        t.id == c.track
                            && ((!t.hidden && c.content.is_drawn())
                                || (!t.muted && c.content.volume().is_some()))
                    })
            })
        {
            return Err("Preview already includes other layers. Choose an empty interval to avoid doubling them.".into());
        }
        let id = if self.action == Action::Replace {
            let target = target.ok_or(STALE)?;
            if end < target.end() {
                split(&mut p, &mut plan, &target.id, end)?;
            }
            let id = if start > target.start {
                split(&mut p, &mut plan, &target.id, start)?
            } else {
                target.id.clone()
            };
            push(
                &mut p,
                &mut plan,
                Edit::SetContent {
                    clip: id.clone(),
                    content: asset.content(doc.size.pixels()),
                },
            )?;
            id
        } else {
            if let Some(t) = target
                && doc
                    .on_track(&t.track)
                    .any(|c| c.start < end && c.end() > start)
            {
                return Err("The next clip occupies that space.".into());
            }
            let (id, edits) = crate::media_actions::adding(
                doc,
                &self.media,
                target.map(|t| t.track.as_str()),
                start,
            )
            .ok_or(STALE)?;
            for mut edit in edits {
                if let Edit::Add { clip } = &mut edit {
                    clip.duration = duration;
                    clip.content.set_from(self.from);
                }
                push(&mut p, &mut plan, edit)?;
            }
            id
        };
        plan.selection.push(id);
        plan.lines.push(format!("{} at frame {start}", asset.name));
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subject_or_visual_edit_is_not_an_instruction_to_change_the_timeline() {
        for (action, words) in [
            (
                Action::Insert,
                "Generate a video of a sunrise at 6 am and add birds.",
            ),
            (
                Action::Insert,
                "Generate a video and add lightning at 2 seconds",
            ),
            (Action::Insert, "Add a tree to the timeline background"),
            (Action::Insert, "Generate and insert at 6 am"),
            (Action::Insert, "Generate and insert at -12s"),
            (Action::Insert, "Generate and insert at −12 seconds"),
            (Action::Insert, "Tạo video thêm chim vào giây 12"),
            (Action::Insert, "Tạo video chèn chữ vào giây 12"),
            (
                Action::Insert,
                "Generate a video with a sign saying insert here",
            ),
            (Action::Append, "Append a word to the sign"),
            (Action::Insert, "Make a video of a quiet place"),
            (
                Action::Insert,
                "Using the Timeline clip, make a video of a quiet place",
            ),
            (
                Action::Insert,
                "Generate an image, place a vase on the table",
            ),
            (Action::Replace, "Replace the background in the portrait"),
            (Action::Replace, "Tạo video thay màu áo nhân vật"),
            (Action::Append, "Kéo dài video, cô ấy nói về nơi ở"),
            (Action::Insert, "Generate only, don’t insert at 12s"),
            (Action::Append, "Đừng nối vào cuối clip"),
        ] {
            assert!(!requested(words, action), "{words}");
        }
        for (action, words) in [
            (Action::Insert, "Generate and insert at 12s"),
            (Action::Insert, "Add it to the Timeline"),
            (Action::Insert, "Tạo ảnh rồi chèn vào giây 12"),
            (Action::Replace, "Replace the selected section"),
            (Action::Replace, "Thay thế đoạn đã chọn"),
            (Action::Append, "Append to the clip"),
            (Action::Append, "Dùng kết quả và nối vào cuối clip"),
        ] {
            assert!(requested(words, action), "{words}");
        }
    }
}
