//! What an agent does between two answers, in the person's words. The command itself, a pattern or
//! an error is there for those who unfold it.

use emotion_agent::{Step, StepKind};
use rune::{El, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Spinner};

use super::super::icons;
use super::mono;
use crate::chat::{Item, State};
use crate::local_tools::Op;
use crate::projects::count;
use crate::studio::Studio;
use crate::tools::{COVER, parse_name};

/// From this many lines on the list can be folded from its end as well.
const LONG: usize = 7;

/// Steps between two answers, folded into one line.
pub fn work(s: &Studio, first: usize, items: &[Item], end: usize, k: &Kit) -> El {
    let open = s.chat.unfolded.contains(&first);
    let last = s.chat.is_working() && end == s.chat.chats.now().items.len();
    let steps = items.iter().filter(|i| matches!(i, Item::Step(..))).count();
    let failed = |i: &&Item| matches!(i, Item::Step(_, State::Failed(_)));
    let failed = items.iter().filter(failed).count();
    let now = items.iter().rev().find_map(|item| match item {
        Item::Step(step, State::Going) => Some(says(step)),
        _ => None,
    });
    // The prompt describes the pending action. A progress label can include
    // part of its input or describe only the first part of a compound command.
    let title = match (now.filter(|_| last && s.chat.asking.is_none()), steps) {
        (Some(now), _) => now,
        (None, 0) => "Thought process".into(),
        (None, steps) => count(steps as u64, "step"),
    };
    let title = match failed > 0 && !last {
        true => format!("{title}, {failed} failed"),
        false => title,
    };
    let fold = move |s: &mut Studio| {
        if !s.chat.unfolded.remove(&first) {
            s.chat.unfolded.insert(first);
        }
    };
    let head = Button::new(title.clone())
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .icon(match open {
            true => &icons::SMALL_DOWN,
            false => &icons::SMALL_RIGHT,
        })
        .label_with(move |font, color| {
            text(title)
                .font(font)
                .color(color)
                .min_w(0.)
                .shrink()
                .truncate()
        })
        .on_press(fold)
        .build(k)
        .key(format!("steps-{first}"))
        .expanded(open)
        .h(24.);
    let lines = open.then(|| {
        let lines = items.iter().enumerate();
        let hide = (items.len() >= LONG).then(|| {
            Button::new("Hide steps")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .icon(&icons::UP)
                .on_press(fold)
                .build(k)
                .key(format!("hide-steps-{first}"))
        });
        col()
            .w_full()
            .items_start()
            .pl(22.0)
            .pt(4.0)
            .gap(6.0)
            .children(lines.map(|(i, item)| line(s, first + i, item, k)))
            .children(hide)
    });
    col()
        .key(format!("item-{first}"))
        .w_full()
        .items_start()
        .child(head)
        .children(lines)
}

fn line(s: &Studio, index: usize, item: &Item, k: &Kit) -> El {
    let base = col().key(format!("step-{index}")).w_full().gap(2.0);
    match item {
        Item::Thought(words) => base.child(
            text(words.trim())
                .wrap()
                .selectable(true)
                .font(k.ty.small)
                .color(k.c.text_muted),
        ),
        Item::Step(step, state) => {
            let glyph = match step.kind {
                StepKind::Read => &icons::EYE,
                StepKind::Edit => &icons::PENCIL,
                StepKind::Command => &icons::TERMINAL,
                StepKind::Search => &icons::SEARCH,
                StepKind::Other => &icons::SPARKLE,
            };
            let mark = match state {
                State::Going => Spinner::new().size(11.0).color(k.c.icon_accent).build(k),
                State::Done => icon(glyph, 12.0).color(k.c.icon_faint),
                State::Failed(_) => icon(&icons::FAILED, 12.0).color(k.c.danger.fg),
            };
            let words = match state {
                State::Failed(_) => format!("{} · failed", says(step)),
                _ => says(step),
            };
            let why = match state {
                State::Failed(why) => why.trim(),
                _ => "",
            };
            let raw = raw(step);
            let has_more = raw.is_some() || !why.is_empty();
            let open = has_more && s.chat.detailed.contains(&index);
            let head = row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(row().w(14.0).center().child(mark))
                .child(
                    text(words.clone())
                        .shrink()
                        .min_w(0.0)
                        .truncate()
                        .font(k.ty.small)
                        .color(k.c.text_base),
                );
            let head = match has_more {
                true => k
                    .interactive(head)
                    .key(format!("step-details-{index}"))
                    .role("button")
                    .label(words)
                    .help("Technical details")
                    .expanded(open)
                    .radius(4.0)
                    .on_press(move |s: &mut Studio| s.chat.show_details(index))
                    .child(
                        icon(
                            match open {
                                true => &icons::SMALL_DOWN,
                                false => &icons::SMALL_RIGHT,
                            },
                            9.0,
                        )
                        .color(k.c.icon_faint),
                    ),
                false => head,
            };
            let more = open.then(|| {
                let raw = raw.map(|raw| details(raw, k).font(mono(k)));
                let why = (!why.is_empty()).then(|| details(why, k));
                col().w_full().pl(22.0).gap(4.0).children(raw).children(why)
            });
            base.child(head).children(more)
        }
        _ => base,
    }
}

/// What the app or a tool said word for word, to read and copy.
pub fn details(words: &str, k: &Kit) -> El {
    text(words.to_owned())
        .wrap()
        .wrap_anywhere()
        .selectable(true)
        .font(k.ty.small)
        .color(k.c.text_muted)
}

/// What [`says`] leaves out.
pub fn raw(step: &Step) -> Option<&str> {
    let what = step.what.trim();
    let hides = !matches!(step.kind, StepKind::Read | StepKind::Edit);
    (hides && !what.is_empty() && says(step) != what).then_some(what)
}

/// A step in the person's words.
pub fn says(step: &Step) -> String {
    let what = step.what.trim();
    let file = what.rsplit('/').next().unwrap_or(what);
    let still = file.strip_suffix(".png").and_then(parse_name);
    match step.kind {
        StepKind::Read | StepKind::Edit if file == "project.json" => match step.kind {
            StepKind::Read => "Read project".into(),
            _ => "Edit project".into(),
        },
        StepKind::Read if file.strip_suffix(".png") == Some(COVER) => "View cover".into(),
        StepKind::Read if file == "SKILL.md" => "Read a guide".into(),
        StepKind::Read => match still {
            Some((frame, Some(clip))) => format!("View {clip} in frame {frame}"),
            Some((frame, None)) => format!("View frame {frame}"),
            None => format!("Read {file}"),
        },
        StepKind::Edit => format!("Edit {file}"),
        StepKind::Command => match what.strip_prefix("studio ").map(str::trim) {
            Some(command) => studio(command),
            None => command(what).into(),
        },
        // A pattern for a program to match says nothing to a person.
        StepKind::Search if what.contains(['*', '\\', '|', '[', '^', '$', '{']) => {
            "Search the project".into()
        }
        StepKind::Search => format!("Search for {what}"),
        StepKind::Other => match what {
            "WebFetch" => "Read a web page",
            "Skill" => "Read a guide",
            "TodoWrite" | "TaskCreate" | "TaskUpdate" | "update_plan" => "Plan the work",
            "Task" | "Agent" => "Ask a helper",
            _ => "Use a tool",
        }
        .into(),
    }
}

/// A command of the app.
fn studio(command: &str) -> String {
    let (name, rest) = command.split_once(' ').unwrap_or((command, ""));
    let rest = rest.trim();
    match (name, rest.split(' ').next().unwrap_or_default()) {
        ("check", _) => "Check project",
        ("cover", _) => "Render cover",
        ("help", _) | ("tools", "list") => "Find editing tools",
        ("skill", _) => "Read a guide",
        ("schema", _) => "Read the project format",
        ("annotation", _) => "View your note",
        ("tools", _) => return tools(rest).unwrap_or_else(|| "Use editing tools".into()),
        ("fonts", "search") => "Find fonts",
        ("fonts", "add") => "Add fonts",
        ("fonts", "release") => "Change Brand Kit font",
        ("fonts", _) => "Check fonts",
        ("ai", "generate") => "Generate audio",
        ("ai", "wait") => "Wait for generated audio",
        ("ai", "propose") => "Prepare audio for review",
        ("ai", _) => "Check audio tools and results",
        ("still", _) => {
            let (frames, clip) = match rest.split_once(" --around ") {
                Some((frames, clip))
                    if clip
                        .chars()
                        .all(|c| c.is_alphanumeric() || "-_.".contains(c)) =>
                {
                    (frames, format!(" around {clip}"))
                }
                Some(_) => return "Run a task".into(),
                None => (rest, String::new()),
            };
            if frames.is_empty() || !frames.split_whitespace().all(|f| f.parse::<u64>().is_ok()) {
                return "Run a task".into();
            }
            let many = if frames.contains(' ') { "s" } else { "" };
            return format!("Render frame{many} {frames}{clip}");
        }
        _ => "Use a Studio command",
    }
    .into()
}

/// The names of the tools in `run '{"steps":[{"id":"split"}]}'`.
fn tools(run: &str) -> Option<String> {
    let json = run.get(run.find('{')?..=run.rfind('}')?)?;
    let call: serde_json::Value = serde_json::from_str(json).ok()?;
    let steps = call["steps"].as_array()?.iter();
    let names = steps.filter_map(|step| {
        let id = step["id"].as_str()?;
        Some(Op::ALL.iter().find(|op| op.id() == id)?.label())
    });
    let names: Vec<_> = names.collect();
    (!names.is_empty()).then(|| names.join(", "))
}

/// Any other command, by its program.
fn command(what: &str) -> &'static str {
    let program = what.split_whitespace().next().unwrap_or_default();
    match program.rsplit('/').next().unwrap_or(program) {
        "cat" | "head" | "tail" | "sed" | "less" | "jq" | "wc" => "Read files",
        "ls" | "find" | "grep" | "rg" | "tree" => "Look through files",
        "curl" | "wget" => "Read a web page",
        _ => "Run a command",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(kind: StepKind, what: &str) -> Step {
        Step {
            id: String::new(),
            kind,
            what: what.into(),
        }
    }

    #[test]
    fn steps_are_told_in_plain_words() {
        for (kind, what, words) in [
            (StepKind::Edit, "/a b/project.json", "Edit project"),
            (StepKind::Read, "project.json", "Read project"),
            (StepKind::Read, "/a/.cache/still-75.png", "View frame 75"),
            (StepKind::Read, "/a/x/SKILL.md", "Read a guide"),
            (StepKind::Command, "studio check", "Check project"),
            (StepKind::Command, "studio still 0 75", "Render frames 0 75"),
            (
                StepKind::Command,
                "studio still 0 && echo example",
                "Run a task",
            ),
            (
                StepKind::Command,
                "studio still 2 --around a && echo example",
                "Run a task",
            ),
            (
                StepKind::Command,
                "studio still 75 --around clip-3",
                "Render frame 75 around clip-3",
            ),
            (
                StepKind::Read,
                "/a/.cache/still-75-clip-3.png",
                "View clip-3 in frame 75",
            ),
            (StepKind::Command, "studio cover", "Render cover"),
            (StepKind::Read, "/a/.cache/still-cover.png", "View cover"),
            (
                StepKind::Command,
                r#"studio tools run '{"steps":[{"id":"split"},{"id":"fade"}]}'"#,
                "Split clip, Fade in",
            ),
            (
                StepKind::Command,
                "studio tools run broken",
                "Use editing tools",
            ),
            (
                StepKind::Command,
                "studio ai generate '[]'",
                "Generate audio",
            ),
            (StepKind::Command, "ls -la", "Look through files"),
            (StepKind::Command, "python3 -c 'print(1)'", "Run a command"),
            (StepKind::Search, r"clip-\d+", "Search the project"),
            (StepKind::Search, "trà đá", "Search for trà đá"),
            (StepKind::Other, "mcp__a__b", "Use a tool"),
        ] {
            assert_eq!(says(&step(kind, what)), words, "{what}");
        }
    }

    #[test]
    fn what_plain_words_leave_out_can_be_looked_up() {
        assert_eq!(raw(&step(StepKind::Command, " ls -la ")), Some("ls -la"));
        assert_eq!(raw(&step(StepKind::Search, "a|b")), Some("a|b"));
        assert_eq!(raw(&step(StepKind::Other, "Skill")), Some("Skill"));
        assert_eq!(raw(&step(StepKind::Edit, "/a/project.json")), None);
        assert_eq!(raw(&step(StepKind::Command, "")), None);
    }
}
