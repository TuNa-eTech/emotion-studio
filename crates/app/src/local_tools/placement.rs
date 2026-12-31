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

// Every raw double quote is consumed by the scanner, so this token can
// only stand for a quoted span. Dropping the span outright would turn
// "insert 'text' here" into an editing instruction.
const QUOTED: &str = "\"";
pub(crate) fn unquoted(words: &str) -> Option<String> {
    let mut text = String::new();
    let mut end = Vec::new();
    let mut chars = words.chars().peekable();
    let mut previous = ' ';
    while let Some(c) = chars.next() {
        let apostrophe = matches!(c, '\'' | '’')
            && previous.is_alphanumeric()
            && chars.peek().is_some_and(|next| {
                next.is_alphanumeric()
                    || (end.is_empty() && matches!(previous, 's' | 'S') && next.is_whitespace())
            });
        previous = c;
        if apostrophe {
            if end.is_empty() {
                text.push('\'');
            }
            continue;
        }
        if end.last() == Some(&c) {
            end.pop();
            continue;
        }
        let closing = match c {
            '"' | '\'' | '`' | '＂' | '＇' => c,
            '“' | '„' => '”',
            '‘' | '‚' => '’',
            '«' => '»',
            '‹' => '›',
            '「' => '」',
            '『' => '』',
            '《' => '》',
            '〝' => '〞',
            '❛' => '❜',
            '❝' => '❞',
            '｢' => '｣',
            '”' | '’' | '»' | '›' | '」' | '』' | '》' | '〞' | '❜' | '❞' | '｣' => {
                return None;
            }
            _ => {
                if end.is_empty() {
                    text.push(c);
                }
                continue;
            }
        };
        if end.is_empty() {
            text.push(' ');
            text.push_str(QUOTED);
            text.push(' ');
        }
        end.push(closing);
    }
    end.is_empty().then_some(text)
}

fn insert_verb(word: &str) -> bool {
    matches!(
        word,
        "insert" | "add" | "put" | "place" | "chen" | "them" | "dat"
    )
}

// Accept one final imperative. A conjunction cannot overwrite a previous
// target or turn a conditional request into unconditional permission.
fn edit_clause(words: &str) -> Option<String> {
    use unicode_normalization::UnicodeNormalization;
    let text = unquoted(&words.nfc().collect::<String>())?.to_lowercase();
    let mut clause: Vec<String> = Vec::new();
    let mut words = text
        .trim_end_matches(['.', '!', ' ', ','])
        .split_whitespace()
        .peekable();
    while let Some(word) = words.next() {
        let token = word.trim_matches([',', '.', '!', ';']);
        let normalized = crate::chat_picker::normalized(token);
        // Without an explicit end to a caption, even an "and" may be
        // printed or spoken material. Only resume parsing after a quote.
        if (token.ends_with(':')
            || matches!(
                token,
                "says" | "saying" | "reads" | "captioned" | "chữ" | "nói"
            ))
            && words.peek() != Some(&QUOTED)
        {
            return None;
        }
        if matches!(
            normalized.as_str(),
            "not"
                | "never"
                | "without"
                | "dont"
                | "khong"
                | "no"
                | "avoid"
                | "if"
                | "unless"
                | "maybe"
                | "or"
                | "neu"
                | "hoac"
        ) || normalized.ends_with("n't")
            || matches!(token, "đừng" | "dung")
            || word.contains('?')
        {
            return None;
        }
        if matches!(normalized.as_str(), "and" | "then" | "roi" | "va")
            || word.ends_with(['.', '!', ';'])
            || (word == "," && clause.last().is_some_and(|v| v == QUOTED))
        {
            let verb = clause.first().map_or(normalized.as_str(), String::as_str);
            if insert_verb(verb)
                || matches!(verb, "append" | "replace" | "substitute" | "thay" | "noi")
            {
                return None;
            }
            clause.clear();
            continue;
        }
        if clause.is_empty() && matches!(normalized.as_str(), "please" | "hay" | "xin" | "also") {
            continue;
        }
        // Vietnamese place names and speech cannot become the join verb “nối”.
        clause.push(if normalized == "noi" && !matches!(token, "nối" | "noi") {
            token.to_owned()
        } else {
            normalized
        });
    }
    Some(clause.join(" "))
}

fn insertion(
    terms: &[&str],
    media: &emotion_project::Media,
    fps: u32,
    playhead: u32,
) -> Option<u32> {
    use emotion_project::Media;
    let (&verb, mut rest) = terms.split_first()?;
    if !insert_verb(verb) {
        return None;
    }
    let named = |name: &str| match name {
        "result" => true,
        "image" | "photo" | "picture" | "anh" => matches!(media, Media::Image { .. }),
        "video" => matches!(media, Media::Video { .. }),
        "clip" | "doan" => matches!(media, Media::Video { .. } | Media::Audio { .. }),
        "audio" | "sound" => matches!(media, Media::Audio { .. }),
        _ => false,
    };
    let object = match rest {
        ["the" | "this" | "that", "generated", name, tail @ ..]
        | ["the" | "this" | "that", name, tail @ ..]
        | [name, tail @ ..]
            if named(name) =>
        {
            Some(tail)
        }
        ["it" | "this" | "that", tail @ ..] | ["ket", "qua", tail @ ..] => Some(tail),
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
    if !matches!(verb, "insert" | "chen") && object.is_none() && timeline.is_none() {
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

fn destination(
    words: &str,
    action: Action,
    media: &emotion_project::Media,
    fps: u32,
    playhead: u32,
) -> Option<u32> {
    let clause = edit_clause(words)?;
    let terms = clause.split_whitespace().collect::<Vec<_>>();
    let allowed = match action {
        Action::Insert => return insertion(&terms, media, fps, playhead),
        Action::Replace => matches!(
            terms.as_slice(),
            ["replace" | "substitute", "it" | "original" | "selection"]
                | [
                    "replace" | "substitute",
                    "the" | "this" | "that" | "my",
                    "clip" | "range" | "selection" | "section" | "shot" | "original"
                ]
                | [
                    "replace" | "substitute",
                    "the" | "my",
                    "selected",
                    "clip" | "range" | "section" | "shot"
                ]
                | [
                    "replace" | "substitute",
                    "selected",
                    "clip" | "range" | "section" | "shot"
                ]
                | ["thay", "the", "doan" | "clip" | "vung", "da", "chon"]
                | ["thay", "doan" | "clip" | "vung", "da", "chon"]
                | ["thay", "the", "clip" | "doan"]
                | ["thay", "clip" | "doan"]
        ),
        Action::Append => matches!(
            terms.as_slice(),
            ["append"]
                | ["append", "it" | "result"]
                | ["append", "to", "the", "clip" | "end"]
                | ["append", "it", "to", "the", "clip" | "end"]
                | ["add", "to", "the", "end"]
                | ["noi", "vao", "cuoi", "clip" | "doan"]
                | ["noi", "vao", "cuoi"]
                | ["noi", "them" | "tiep"]
        ),
    };
    allowed.then_some(playhead)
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
            // A singular "insert it" cannot identify one of several images.
            || row.batch.is_some()
            || row.outputs.len() != 1
            || row.project != project
            || row.placed.contains(&self.media)
        {
            return Err(NOT_REQUESTED.into());
        }
        let output = row
            .outputs
            .iter()
            .find(|o| o.media == self.media)
            .ok_or(STALE)?;
        let asset = doc.asset(&self.media).ok_or(STALE)?;
        let at = destination(
            &request.words,
            self.action,
            &asset.media,
            doc.fps,
            request.frame,
        )
        .ok_or(NOT_REQUESTED)?;
        let mut from = 0;
        let range = match self.action {
            Action::Insert => {
                if self.clip.is_some() {
                    return Err(STALE.into());
                }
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
                    content: asset
                        .content(doc.size.pixels())
                        .ok_or("This file can't go on the timeline.")?,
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
        let requested = |words: &str, action| {
            destination(
                words,
                action,
                &emotion_project::Media::Image {
                    width: 1,
                    height: 1,
                },
                30,
                0,
            )
            .is_some()
        };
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
