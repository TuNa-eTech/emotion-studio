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
            .split_whitespace()
            .any(|word| matches!(word, "đừng" | "dung" | "đừng"))
    {
        return false;
    }
    match action {
        Action::Insert => {
            terms
                .iter()
                .any(|w| matches!(*w, "insert" | "place" | "chen"))
                || (terms.contains(&"timeline")
                    && terms
                        .iter()
                        .any(|w| matches!(*w, "add" | "put" | "them" | "dat")))
        }
        Action::Replace => terms
            .iter()
            .any(|w| matches!(*w, "replace" | "substitute" | "thay")),
        Action::Append => {
            terms.iter().any(|w| matches!(*w, "append" | "noi"))
                || normalized.contains("add to the end")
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
                let at = self.frame.unwrap_or(request.frame);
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
