//! Only the latest turn needs a replayable transcript. Earlier turns are
//! rebuilt locally from the person's words, the final answer and saved edits.
use std::collections::VecDeque;

use emotion_project::{Project, Scenes};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{changes, pictures};

#[derive(Serialize, Deserialize)]
pub struct Session {
    pub version: u8,
    earlier: VecDeque<Brief>,
    omitted: usize,
    current: Brief,
    #[serde(skip)]
    pub prior_changes: String,
    pub last: Vec<Value>,
    pub project: Project,
    // Project's document serializer deliberately excludes source files.
    pub scenes: Scenes,
}

#[derive(Serialize, Deserialize)]
struct Brief {
    words: String,
    answer: String,
    changes: String,
}

impl Brief {
    fn messages(&self) -> [Value; 2] {
        let mut reply = self.answer.clone();
        if !self.changes.is_empty() {
            if !reply.is_empty() {
                reply.push('\n');
            }
            reply.push_str("Saved changes:\n");
            reply.push_str(&self.changes);
        }
        if reply.is_empty() {
            reply.push_str("[No final answer]");
        }
        [
            json!({"role":"user","content":self.words}),
            json!({"role":"assistant","content":reply}),
        ]
    }
}

// Studio puts captured selections and playhead before the words. They describe
// a single point in time and must not become instructions on a later turn.
fn words(prompt: &str) -> String {
    let prompt = prompt
        .strip_prefix("<earlier_conversation>\n")
        .and_then(|rest| rest.split_once("\n</earlier_conversation>\n\n"))
        .map_or(prompt, |(_, current)| current);
    if let Some((_, body)) = prompt
        .strip_prefix("<context>\n")
        .and_then(|rest| rest.split_once("\n</context>\n\n"))
    {
        return body.to_owned();
    }
    if prompt.starts_with("The person sends ")
        && prompt.contains("\n\n<request number=\"1\">\n<context>\n")
    {
        return prompt
            .split("\n\n<request number=\"")
            .skip(1)
            .filter_map(|item| item.split_once("\n</context>\n\n"))
            .map(|(_, body)| body.strip_suffix("\n</request>").unwrap_or(body))
            .collect::<Vec<_>>()
            .join("\n\n");
    }
    prompt.to_owned()
}

impl Session {
    pub fn begin(previous: Option<Self>, prompt: &str, project: &Project) -> Self {
        let (earlier, omitted) = if let Some(mut session) = previous {
            session.earlier.push_back(session.current);
            (session.earlier, session.omitted)
        } else {
            (VecDeque::new(), 0)
        };
        Self {
            version: 1,
            earlier,
            omitted,
            prior_changes: String::new(),
            current: Brief {
                words: words(prompt),
                answer: String::new(),
                changes: String::new(),
            },
            last: vec![],
            project: project.clone(),
            scenes: project.scenes.clone(),
        }
    }

    /// Count the actual wire bytes, including JSON escaping. Reserve room for
    /// the omission notice only when at least one complete turn must go.
    pub fn prefix(&mut self, context: u64, messages: &mut Vec<Value>) {
        let cap = bytes_for(context, 15).min(60 * 1024);
        let mut kept = VecDeque::new();
        let mut bytes = 1;
        for brief in self.earlier.iter().rev() {
            let pair = brief.messages();
            let size = serde_json::to_vec(&pair).expect("messages are JSON").len() - 1;
            // Leave room for the active turn under the wire's 600-message limit.
            if bytes + size > cap || kept.len() >= 240 {
                break;
            }
            bytes += size;
            kept.push_front((size, pair));
        }
        self.omitted = self.omitted.saturating_add(self.earlier.len() - kept.len());
        self.earlier.drain(..self.earlier.len() - kept.len());
        while self.omitted > 0 {
            let notice = json!({"role":"user", "content":format!("[{} earlier messages omitted]",self.omitted)});
            if bytes + notice.to_string().len() < cap {
                messages.push(notice);
                break;
            }
            let Some((size, _)) = kept.pop_front() else {
                break;
            };
            self.earlier.pop_front();
            self.omitted = self.omitted.saturating_add(1);
            bytes -= size;
        }
        messages.extend(kept.into_iter().flat_map(|(_, pair)| pair));
    }

    /// Record before the live request can discard a result for space.
    pub fn record(&mut self, message: &Value) {
        if let Some(text) = pictures::text_only(message) {
            self.last.push(text.into_owned());
        }
    }

    pub fn answered(&mut self, text: &str) {
        self.current.answer = text.to_owned();
    }

    pub fn resume(&mut self) {
        self.prior_changes.clone_from(&self.current.changes);
    }
    pub fn saved(&mut self, base: &Project, project: &Project) {
        if self.project == *project {
            return;
        }
        let next = changes::summary(base, project);
        self.current.changes = if self.prior_changes.is_empty() {
            next
        } else {
            let half = crate::changes::RECORD_BYTES / 2 - 1;
            format!(
                "{}\n{}",
                crate::tools::bound(self.prior_changes.clone(), half),
                crate::tools::bound(next, half)
            )
        };
        self.project.clone_from(project);
        self.scenes.clone_from(&project.scenes);
    }
}

// No provider tokenizer is available locally. Approximate three UTF-8 bytes
// per token, then enforce the hard byte cap separately.
fn bytes_for(tokens: u64, percent: u64) -> usize {
    usize::try_from(tokens.saturating_mul(percent).saturating_mul(3) / 100).unwrap_or(usize::MAX)
}

pub const OMITTED: &str = "[earlier result omitted]";

/// Shorten in batches. Do not churn the cached prefix while reported usage
/// stays high and only one or two new results have become eligible.
#[derive(Default)]
pub struct Pressure {
    high: bool,
}

impl Pressure {
    pub fn relieve(&mut self, messages: &mut [Value], tokens: u64, context: u64) {
        if context == 0 || tokens <= context.saturating_mul(70) / 100 {
            self.high = false;
            return;
        }
        let target = bytes_for(tokens.saturating_sub(context.saturating_mul(45) / 100), 100);
        if self.high {
            return;
        }
        let count = messages.iter().filter(|m| m["role"] == "tool").count();
        let mut saved = 0;
        for message in messages
            .iter_mut()
            .filter(|m| m["role"] == "tool")
            .take(count.saturating_sub(6))
        {
            let old = message["content"]
                .as_str()
                .expect("tool results are strings");
            if old.len() <= OMITTED.len() {
                continue;
            }
            saved += old.len() - OMITTED.len();
            message["content"] = json!(OMITTED);
            self.high = true;
            if saved >= target {
                break;
            }
        }
    }
}
