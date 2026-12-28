//! What a person needs of an agent's answer: words without their markup, the times it names, and
//! what a turn changed. Nothing here draws.

use std::collections::BTreeSet;
use std::ops::Range;

use emotion_agent::{Step, StepKind};
use emotion_project::{Clip, Project};
use rune::{LiveRegion, Tx};
use rune_kit::markdown::{Block, Inline, parse};
use rune_kit::{CopyButtonState, TextLink};
use serde::{Deserialize, Serialize};

/// How long a button says "Copied".
const COPIED: f64 = 2.0;
/// Begins the destination of a time in an answer. The frame follows.
const TIME: &str = "studio-time:";
/// How many of the clips a turn changed are remembered.
const REMEMBERED: usize = 200;

/// Which parts of the answers are unfolded, and which button just copied. Not saved.
#[derive(Default)]
pub struct Replies {
    pub open: BTreeSet<String>,
    copied: String,
    state: CopyButtonState,
}

impl Replies {
    pub fn is_copied(&self, id: &str) -> bool {
        self.copied() == Some(id)
    }

    /// Of which button "Copied" is shown.
    pub fn copied(&self) -> Option<&str> {
        self.state.is_copied().then_some(self.copied.as_str())
    }

    pub fn copy(&mut self, id: &str, words: String, tx: &mut Tx) {
        tx.copy(words);
        tx.announce("Copied", LiveRegion::Polite);
        self.copied = id.into();
        self.state.trigger_tx(COPIED, tx);
    }

    pub fn toggle(&mut self, id: &str) {
        if !self.open.remove(id) {
            self.open.insert(id.into());
        }
    }

    /// Takes back "Copied" in time. Returns whether it changed.
    pub fn poll(&mut self, now: f64) -> bool {
        self.state.poll(now)
    }
}

/// How a turn ended. Beside the messages, so that older versions can still read those.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge: Option<crate::emotion::Charge>,
    /// Its place among the items, from the message that asked for it.
    pub items: Range<usize>,
    pub seconds: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
}

/// Where a change is to be seen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Place {
    Clips { ids: Vec<String>, frame: u32 },
    Cover,
    Post,
}

impl Place {
    /// The first thing in `after` that is not as it was.
    pub fn of(before: &Project, after: &Project) -> Option<Self> {
        let differs = |c: &&Clip| before.clip(&c.id) != Some(c);
        let new: Vec<_> = after.clips.iter().filter(differs).collect();
        if let Some(frame) = new.iter().map(|c| c.start).min() {
            let ids = new.iter().take(REMEMBERED).map(|c| c.id.clone());
            return Some(Self::Clips {
                ids: ids.collect(),
                frame,
            });
        }
        let gone = before.clips.iter().filter(|c| after.clip(&c.id).is_none());
        if let Some(frame) = gone.map(|c| c.start).min() {
            return Some(Self::Clips {
                ids: Vec::new(),
                frame: frame.min(after.duration.saturating_sub(1)),
            });
        }
        if before.cover != after.cover {
            return Some(Self::Cover);
        }
        (before.post != after.post).then_some(Self::Post)
    }
}

/// "42s" or "1m 5s".
pub fn duration(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        _ => format!("{}m {}s", seconds / 60, seconds % 60),
    }
}

/// Whether running this again can cost money again.
pub fn may_bill(step: &Step) -> bool {
    step.kind == StepKind::Command && step.what.contains("ai generate")
}

/// Whether a fenced block is for the person: a script, captions or a title they asked for. What
/// has a programming language, or looks like data or commands, is not.
pub fn is_wording(language: Option<&str>, source: &str) -> bool {
    match language.map(str::to_lowercase).as_deref() {
        None | Some("") => {
            let start = source.trim_start();
            let is_command = |line: &str| {
                let line = line.trim_start();
                line.starts_with("$ ") || line.starts_with("studio ")
            };
            let is_data = serde_json::from_str::<serde_json::Value>(start)
                .is_ok_and(|v| v.is_object() || v.is_array());
            !is_data && !start.lines().any(is_command)
        }
        Some(language) => matches!(
            language,
            "text"
                | "txt"
                | "plain"
                | "plaintext"
                | "markdown"
                | "md"
                | "srt"
                | "vtt"
                | "webvtt"
                | "script"
                | "caption"
                | "captions"
                | "subtitles"
        ),
    }
}

/// The times that `words` name as `m:ss`, `m:ss.s` or `h:mm:ss`, as links to their frame. Those
/// past the end of the video mean something else.
pub fn times(words: &str, fps: u32, duration: u32) -> Vec<TextLink> {
    let is_part = |c: char| c.is_ascii_digit() || matches!(c, ':' | '.' | ',');
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = words[at..].find(|c: char| c.is_ascii_digit()) {
        let start = at + start;
        let rest = &words[start..];
        let whole = &rest[..rest.find(|c| !is_part(c)).unwrap_or(rest.len())];
        at = start + whole.len();
        let time = whole.trim_end_matches([':', '.', ',']);
        let before = words[..start].chars().next_back();
        let after = words[start + time.len()..].chars().next();
        let joined = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || "/_-".contains(c));
        // A dash between two times makes a range of them.
        let ranged = |c: Option<char>| c == Some('-');
        if (joined(before) && !ranged(before)) || (joined(after) && !ranged(after)) {
            continue;
        }
        if let Some(seconds) = seconds(time) {
            let frame = (seconds * f64::from(fps)).round();
            if frame < f64::from(duration) {
                found.push(TextLink::new(
                    start..start + time.len(),
                    format!("{TIME}{frame}"),
                ));
            }
        }
    }
    found
}

/// The frame a link of [`times`] goes to.
pub fn frame(link: &str) -> Option<u32> {
    link.strip_prefix(TIME)?.parse().ok()
}

fn seconds(time: &str) -> Option<f64> {
    // A size of the picture, far more often than nine minutes in.
    if time == "9:16" {
        return None;
    }
    let (front, last) = time.rsplit_once(':')?;
    let (whole, part) = last.split_once(['.', ',']).unwrap_or((last, ""));
    let number = |s: &str, most: usize| {
        let fits = !s.is_empty() && s.len() <= most && s.bytes().all(|b| b.is_ascii_digit());
        fits.then(|| s.parse::<u32>().ok()).flatten()
    };
    let sixty = |s: &str| number(s, 2).filter(|n| s.len() == 2 && *n < 60);
    let minutes = match front.split_once(':') {
        Some((hours, minutes)) => number(hours, 2)? * 60 + sixty(minutes)?,
        None => number(front, 3)?,
    };
    let part = match part {
        "" => 0.0,
        part => f64::from(number(part, 3)?) / 10f64.powi(i32::try_from(part.len()).ok()?),
    };
    Some(f64::from(minutes * 60 + sixty(whole)?) + part)
}

/// An answer as people paste it: without the signs of its markup, with everything it says.
pub fn plain(answer: &str) -> String {
    blocks(&parse(answer))
}

fn blocks(blocks: &[Block]) -> String {
    let texts = blocks.iter().map(block).filter(|text| !text.is_empty());
    texts.collect::<Vec<_>>().join("\n\n")
}

fn block(block: &Block) -> String {
    match block {
        Block::Para(words) | Block::Heading(_, words) => inline(words),
        Block::Code(source) | Block::Diff(source) | Block::Mermaid(source) => {
            source.trim_end().into()
        }
        Block::List { start, items } => {
            let lines = items.iter().enumerate().map(|(index, item)| {
                let mark = match start {
                    Some(first) => format!("{}. ", first + index as u64),
                    None => "- ".into(),
                };
                let inside: Vec<_> = item.iter().map(self::block).collect();
                let inside = inside.join("\n").replace('\n', "\n  ");
                format!("{mark}{inside}")
            });
            lines.collect::<Vec<_>>().join("\n")
        }
        Block::Quote(inside) => blocks(inside),
        Block::Image { alt, .. } => alt.clone(),
        Block::Table(cells) => table(cells),
        Block::Rule => String::new(),
    }
}

/// Cells with a tab between them, which a spreadsheet takes apart again.
fn table(table: &rune_kit::markdown::Table) -> String {
    let rows = std::iter::once(&table.head).chain(&table.rows);
    let rows = rows.map(|row| row.iter().map(inline).collect::<Vec<_>>().join("\t"));
    rows.collect::<Vec<_>>().join("\n")
}

/// With the address of a link that shows other words, and without the marks and thin spaces that
/// are drawn around inline code.
fn inline(words: &Inline) -> String {
    let mut text = words.text.clone();
    for (range, address) in words.links.iter().rev().map(|(a, b, to)| (*a..*b, to)) {
        let shown = text.get(range.clone()).unwrap_or_default();
        if address.starts_with("http") && !shown.contains(address.as_str()) {
            text.insert_str(range.end, &format!(" ({address})"));
        }
    }
    for mark in [
        "\u{200b}\u{202f}\u{202f}\u{2066}",
        "\u{2069}\u{202f}\u{202f}\u{200b}",
        "\u{202f}\u{202f}\u{2066}",
        "\u{2069}\u{202f}\u{202f}",
        "\u{2066}",
        "\u{2069}",
    ] {
        text = text.replace(mark, "");
    }
    text.trim_end().into()
}

#[cfg(test)]
mod tests {
    use emotion_project::{Content, Post};

    use super::*;

    #[test]
    fn an_answer_is_copied_without_its_markup() {
        let answer = "## Done\n\nThe **title** is `Hello`, see [the guide](https://a.b/c).\n\n\
                      1. One\n2. Two\n   - Inside\n\n```\nMát lạnh\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |";
        assert_eq!(
            plain(answer),
            "Done\n\nThe title is Hello, see the guide (https://a.b/c).\n\n\
             1. One\n2. Two\n  - Inside\n\nMát lạnh\n\nA\tB\n1\t2"
        );
        assert_eq!(plain("Xong rồi."), "Xong rồi.");
    }

    #[test]
    fn code_is_put_away_but_wording_stays() {
        for (language, source) in [
            (Some("json"), "{}"),
            (Some("Bash"), "ls"),
            (None, "{\n  \"id\": \"clip-1\"\n}"),
            (None, "$ studio check"),
            (Some(""), "studio still 75"),
        ] {
            assert!(!is_wording(language, source), "{language:?} {source}");
        }
        for (language, source) in [
            (None, "Trà đá\nMát lạnh"),
            (Some("text"), "[Intro] Xin chào"),
            (None, "[Intro] Xin chào"),
            (Some("SRT"), "1\n00:00:01,000 --> 00:00:02,000\nXin chào"),
        ] {
            assert!(is_wording(language, source), "{language:?} {source}");
        }
    }

    #[test]
    fn times_in_an_answer_lead_to_their_frame() {
        let found = |words: &str| -> Vec<(String, u32)> {
            // Ten minutes at 30 frames a second.
            let links = times(words, 30, 18_000);
            let shown = |l: &TextLink| {
                let l = format!("{l:?}");
                let digits = |s: &str| -> Vec<usize> {
                    let parts = s.split(|c: char| !c.is_ascii_digit());
                    parts.filter_map(|n| n.parse().ok()).collect()
                };
                let n = digits(&l);
                (words[n[0]..n[1]].to_owned(), n[2] as u32)
            };
            links.iter().map(shown).collect()
        };
        assert_eq!(
            found("Ở 0:05, tới 1:02.5 rồi 0:01:00."),
            [
                ("0:05".into(), 150),
                ("1:02.5".into(), 1875),
                ("0:01:00".into(), 1800)
            ]
        );
        assert_eq!(
            found("(0:03-0:04)"),
            [("0:03".into(), 90), ("0:04".into(), 120)]
        );
        // Sizes, times past the end, and numbers inside of names are something else.
        for words in [
            "9:16", "16:9", "4:5", "10:00", "0:75", "a0:05", "v1:20:5", "5 s", "0:0",
        ] {
            assert_eq!(found(words), [], "{words}");
        }
        assert_eq!(frame("studio-time:150"), Some(150));
        assert_eq!(frame("https://a.b"), None);
    }

    #[test]
    fn a_change_is_shown_where_it_starts() {
        let before = Project::demo();
        assert_eq!(Place::of(&before, &before), None);

        let mut after = before.clone();
        after.post = Post {
            title: "Trà đá".into(),
            ..Post::default()
        };
        assert_eq!(Place::of(&before, &after), Some(Place::Post));

        let clip = after.clips.iter_mut().rfind(|c| c.start > 0).unwrap();
        if let Content::Text { text, .. } = &mut clip.content {
            text.push('!');
        } else {
            clip.label.push('!');
        }
        let (ids, frame) = (vec![clip.id.clone()], clip.start);
        assert_eq!(
            Place::of(&before, &after),
            Some(Place::Clips { ids, frame })
        );

        let mut after = before.clone();
        let gone = after.clips.pop().unwrap();
        let frame = gone.start.min(after.duration - 1);
        let ids = Vec::new();
        assert_eq!(
            Place::of(&before, &after),
            Some(Place::Clips { ids, frame })
        );
    }

    #[test]
    fn only_making_sound_can_bill_twice() {
        let step = |kind, what: &str| Step {
            id: String::new(),
            kind,
            what: what.into(),
        };
        assert!(may_bill(&step(
            StepKind::Command,
            "studio ai generate '[]'"
        )));
        assert!(!may_bill(&step(StepKind::Command, "studio ai list")));
        assert!(!may_bill(&step(StepKind::Read, "ai generate.txt")));
    }
}
