//! The conversation with an agent. What is typed for it is in `composer.rs`.

use emotion_agent::{Missing, Step, StepKind};
use emotion_project::Author;
use rune::{El, Icon, PopupItem, PopupMenu, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Markdown,
    MarkdownStyle, Spinner,
};

use super::{composer, icons, picks, side_panel};
use crate::chat::{Item, Note, State};
use crate::layout::{Panel, Zone};
use crate::projects::count;
use crate::request::Message;
use crate::studio::Studio;
use crate::tools::{COVER, parse_name};

const MESSAGES: &str = "messages";
/// Space beside the messages.
const SIDE: f32 = 16.0;

pub fn view(s: &Studio, zone: Zone, k: &Kit, window: (f32, f32), over: &mut Vec<El>) -> El {
    let button = |glyph: &'static Icon, help: &'static str| {
        IconButton::new(glyph)
            .variant(IconButtonVariant::Ghost)
            .side(28.0)
            .help(match s.chat.is_working() {
                true => "Wait for the agent to finish",
                false => help,
            })
            .disabled(s.chat.is_working() || s.chat.local.job.is_some())
    };
    let mut buttons = Vec::new();
    if !s.chat.chats.titles().is_empty() {
        let history = button(&icons::HISTORY, "Conversations");
        let history = history.on_press(|s: &mut Studio, tx: &mut Tx| chats(s, tx));
        buttons.push(history.build(k).key("chats"));
        let new = button(&icons::PLUS, "New conversation");
        buttons.push(new.on_press(Studio::new_chat).build(k).key("new-chat"));
    }
    let content = || {
        let picker = match s.picker() {
            Some(m) if m.sign == '@' => {
                super::references::show(s, m, window, zone.size, k, over);
                None
            }
            other => other,
        };
        let picking = picker.is_some();
        let overlay = super::chat_tools::overlay(s, picker, k);
        let modal = !picking
            && ((s.chat.local.review.is_some() && !s.chat.local.background)
                || s.chat.local.outgoing.is_some()
                || s.dna_editor.reviewing
                || s.chat.local.workflows
                || s.chat.local.help);
        col()
            .key("chat")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(overlay.unwrap_or_else(|| conversation(s, zone.size, k)))
            .children((!modal && !picking).then(|| missing(s, k)).flatten())
            .children(
                (!modal && !picking)
                    .then(|| super::chat_tools::bar(s, k))
                    .flatten(),
            )
            .children((!modal).then(|| composer::view(s, zone.size, picking, k)))
    };
    side_panel(Panel::Chat, "Chat", &icons::CHAT, zone, buttons, content, k)
}

fn chats(s: &mut Studio, tx: &mut Tx) {
    let titles = s.chat.chats.titles().into_iter();
    let menu = PopupMenu::new().items(titles.map(|(index, title)| {
        PopupItem::new(index.to_string(), title).checked(s.chat.chats.is_open(index))
    }));
    tx.popup_menu(menu, "chats", |s: &mut Studio, picked, _| {
        if let Some(index) = picked.and_then(|p| p.parse().ok()) {
            s.open_chat(index);
        }
    });
}

fn conversation(s: &Studio, width: f32, k: &Kit) -> El {
    let chat = s.chat.chats.now();
    let area = col().key("conversation").w_full().grow(1.0).min_h(0.0);
    if chat.items.is_empty() {
        // Keep the start screen out of the composer on short windows.
        let area = area.clip_soft(0.);
        if (s.chat.missing().is_some() && chat.steps.is_empty())
            || (chat.steps.len() > 1 && s.chat.local.expanded_tools)
        {
            return area;
        }
        if s.has_agent_tool() {
            return area
                .center()
                .child(small("Your agent will use the selected abilities", k).wrap());
        }
        if s.dna_editor.selected.is_some() && !s.dna_editor.skip && chat.steps.is_empty() {
            return area
                .center()
                .child(small("Open the DNA chip to review style rules", k).wrap());
        }
        if !s.chat.attachments.is_empty() || !chat.waiting.is_empty() {
            return area
                .center()
                .child(small("Review your references before sending", k));
        }
        return area
            .scroll(ScrollSpec::default())
            .child(super::chat_tools::start(k));
    }
    // Reading the style from the kit is not free, and most rebuilds change one message.
    let style = MarkdownStyle::from_kit(k);
    let mut by = None;
    let compact = chat
        .compact
        .as_ref()
        .map_or(0, |(n, _)| (*n).min(chat.items.len()));
    let originals = s.chat.local.show_originals;
    let summary = (compact > 0).then(|| {
        let label = if originals {
            "Show summary"
        } else {
            "Show originals"
        };
        col()
            .w_full()
            .gap(5.)
            .children((!originals).then(|| {
                text(chat.digest(compact))
                    .font(k.ty.ui_compact)
                    .wrap()
                    .wrap_anywhere()
                    .color(k.c.text_muted)
            }))
            .child(super::chat_tools::key(
                label,
                "show-originals",
                k,
                |s, _| s.chat.local.show_originals ^= true,
            ))
    });
    let groups = chat
        .groups()
        .into_iter()
        .filter(|group| originals || group.end > compact)
        .map(|group| {
            let first = group.start;
            match &chat.items[first] {
                Item::You(message) => you(s, first, message, width, k),
                Item::Local(message, result) => col()
                    .key(format!("turn-{first}"))
                    .w_full()
                    .gap(7.)
                    .child(you(s, first, message, width, k))
                    .child(
                        text(result)
                            .w_full()
                            .wrap()
                            .wrap_anywhere()
                            .selectable(true)
                            .font(k.ty.ui_compact)
                            .color(k.c.text_muted),
                    ),
                Item::Agent(agent, words) => {
                    // Names matter once there are two of them.
                    let other = by.replace(*agent).is_some_and(|by| by != *agent);
                    let going = s.chat.is_working() && group.end == chat.items.len();
                    let words = Markdown::new(words.as_str())
                        .streaming(going)
                        .render(&style)
                        .key("words");
                    let name = other.then(|| small(agent.name(), k));
                    col()
                        .key(format!("item-{first}"))
                        .w_full()
                        .gap(4.0)
                        .selectable(true)
                        .children(name)
                        .child(words)
                }
                Item::Thought(_) | Item::Step(..) => {
                    work(s, first, &chat.items[group.clone()], group.end, k)
                }
                Item::Note(what) => note(s, first, what, k),
            }
        });
    let groups: Vec<_> = groups.collect();
    let messages = col()
        .key(MESSAGES)
        .role("log")
        .label("Conversation")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SIDE)
        .pt(4.0)
        .pb(12.0)
        .gap(14.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .on_at_bottom(|s: &mut Studio, at| s.chat.away = !at)
        .children(summary)
        .children(groups)
        .children(going(s, k));
    let down = s.chat.away.then(|| {
        // It floats over the end of the messages.
        el().key("to-end").w_full().h(0.0).child(
            IconButton::new(&icons::DOWN)
                .variant(IconButtonVariant::Outline)
                .side(30.0)
                .help("Scroll to the end")
                .on_press(|_: &mut Studio, tx: &mut Tx| tx.scroll_to_bottom(MESSAGES))
                .build(k)
                .key("scroll-down")
                .absolute((width - 30.0) / 2.0, -38.0)
                .radius(15.0)
                .fill(k.c.bg_base),
        )
    });
    area.child(messages).children(down)
}

fn you(s: &Studio, index: usize, message: &Message, width: f32, k: &Kit) -> El {
    let widest = width - 2.0 * SIDE - 32.0;
    let several = message.0.len() > 1;
    let requests = message.0.iter().enumerate().map(|(number, request)| {
        let words = match several {
            true => format!("{}. {}", number + 1, request.words),
            false => request.words.clone(),
        };
        col()
            .key(format!("request-{number}"))
            .items_start()
            .gap(6.0)
            .children(picks::sent(s, request, widest - 24.0, k))
            .child(
                text(words)
                    .wrap()
                    .wrap_anywhere()
                    .selectable(true)
                    .font(k.ty.ui)
                    .color(k.c.text_base),
            )
    });
    row()
        .key(format!("item-{index}"))
        .w_full()
        .justify_end()
        .child(
            col()
                .max_w(widest)
                .px(12.0)
                .py(8.0)
                .gap(12.0)
                .radius(14.0)
                .fill(k.c.pressed)
                .children(requests),
        )
}

fn small(words: impl Into<String>, k: &Kit) -> El {
    text(words.into()).font(k.ty.small).color(k.c.text_muted)
}

/// Commands, as small as the text around them.
pub fn mono(k: &Kit) -> TextStyle {
    TextStyle {
        size: k.ty.small.size,
        ..k.ty.mono
    }
}

// What the agent did

/// Steps between two answers, folded into one line.
fn work(s: &Studio, first: usize, items: &[Item], end: usize, k: &Kit) -> El {
    let open = s.chat.unfolded.contains(&first);
    let last = s.chat.is_working() && end == s.chat.chats.now().items.len();
    let steps = items.iter().filter(|i| matches!(i, Item::Step(..))).count();
    let failed = |i: &&Item| matches!(i, Item::Step(_, State::Failed(_)));
    let failed = items.iter().filter(failed).count();
    let now = items.iter().rev().find_map(|item| match item {
        Item::Step(step, State::Going) => Some(says(step)),
        _ => None,
    });
    let title = match (now.filter(|_| last), steps) {
        (Some(now), _) => now,
        (None, 0) => "Thought process".into(),
        (None, steps) => count(steps as u64, "step"),
    };
    let title = match failed > 0 && !last {
        true => format!("{title}, {failed} failed"),
        false => title,
    };
    let chevron = match open {
        true => &icons::SMALL_DOWN,
        false => &icons::SMALL_RIGHT,
    };
    let head = rune_kit::Button::new(title.clone())
        .variant(rune_kit::ButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Small)
        .icon(chevron)
        .label_with(move |font, color| {
            text(title)
                .font(font)
                .color(color)
                .min_w(0.)
                .shrink()
                .truncate()
        })
        .on_press(move |s: &mut Studio| {
            if !s.chat.unfolded.remove(&first) {
                s.chat.unfolded.insert(first);
            }
        })
        .build(k)
        .key(format!("steps-{first}"))
        .expanded(open)
        .h(24.);
    let lines = open.then(|| {
        col()
            .w_full()
            .pl(22.0)
            .pt(4.0)
            .gap(6.0)
            .children(items.iter().enumerate().map(|(i, item)| line(i, item, k)))
    });
    col()
        .key(format!("item-{first}"))
        .w_full()
        .items_start()
        .child(head)
        .children(lines)
}

fn line(index: usize, item: &Item, k: &Kit) -> El {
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
            let head = row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(row().w(14.0).center().child(mark))
                .child(
                    text(says(step))
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .help(step.what.clone())
                        .font(k.ty.small)
                        .color(k.c.text_base),
                );
            let why = match state {
                State::Failed(why) if !why.trim().is_empty() => {
                    let why: Vec<_> = why.trim().lines().take(6).collect();
                    Some(
                        text(why.join("\n"))
                            .pl(22.0)
                            .wrap()
                            .wrap_anywhere()
                            .selectable(true)
                            .font(k.ty.small)
                            .color(k.c.text_muted),
                    )
                }
                _ => None,
            };
            base.child(head).children(why)
        }
        _ => base,
    }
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
        StepKind::Read => match still {
            Some((frame, Some(clip))) => format!("View {clip} in frame {frame}"),
            Some((frame, None)) => format!("View frame {frame}"),
            None => format!("Read {file}"),
        },
        StepKind::Edit => format!("Edit {file}"),
        StepKind::Command => match what.strip_prefix("studio ").map(str::trim) {
            Some("check") => "Check project".into(),
            Some("cover") => "Render cover".into(),
            Some("tools list") => "Find editing tools".into(),
            Some(cmd) if cmd.starts_with("tools run ") => "Use editing tools".into(),
            Some(cmd) if cmd.starts_with("ai generate") => "Generate audio".into(),
            Some(cmd) if cmd.starts_with("ai wait") => "Wait for generated audio".into(),
            Some(cmd) if cmd.starts_with("ai propose") => "Prepare audio for review".into(),
            Some(cmd) if cmd.starts_with("ai ") => "Check audio tools and results".into(),
            Some(command) if command.starts_with("still ") => {
                let frames = command["still ".len()..].trim();
                let (frames, clip) = match frames.split_once(" --around ") {
                    Some((frames, clip)) => (frames, format!(" around {clip}")),
                    None => (frames, String::new()),
                };
                let many = if frames.contains(' ') { "s" } else { "" };
                format!("Render frame{many} {frames}{clip}")
            }
            _ => format!("Run {what}"),
        },
        StepKind::Search => format!("Search for {what}"),
        StepKind::Other => what.into(),
    }
}

/// Shows that the agent is at it, and for how long.
fn going(s: &Studio, k: &Kit) -> Option<El> {
    let working = s.chat.working.as_ref()?;
    let name = working.agent.name();
    let words = match (&s.chat.asking, working.seconds) {
        (Some(_), _) => format!("{name} is waiting for you"),
        (None, 0..3) => format!("{name} is working"),
        (None, seconds @ 3..60) => format!("{name} is working · {seconds}s"),
        (None, seconds) => format!("{name} is working · {}m {}s", seconds / 60, seconds % 60),
    };
    Some(
        row()
            .key("going")
            .role("status")
            .h(20.0)
            .px(4.0)
            .gap(8.0)
            .center_y()
            .children(
                s.chat
                    .asking
                    .is_none()
                    .then(|| Spinner::new().size(12.0).color(k.c.icon_accent).build(k)),
            )
            .child(small(words, k)),
    )
}

fn note(s: &Studio, index: usize, note: &Note, k: &Kit) -> El {
    let mut wrong = None;
    let words = match note {
        Note::Changed => "Project edited.".to_owned(),
        Note::Stopped => "You stopped this turn.".into(),
        Note::Fixing => "That edit has errors. The agent is fixing them.".into(),
        Note::Broken(problems) => {
            wrong = Some(problems);
            "The agent's version can't be used, so the last good one was kept.".into()
        }
        Note::SignedOut(agent) => format!("{} is not signed in.", agent.name()),
        Note::Refused(what) => {
            format!(
                "The agent stopped because it isn't allowed to use {what}. Try asking in another way."
            )
        }
        Note::Failed(words) if words.is_empty() => "The agent stopped without saying why.".into(),
        Note::Failed(words) => format!("The agent ran into a problem: {words}"),
    };
    let bad = !matches!(note, Note::Changed | Note::Stopped | Note::Fixing);
    let color = if bad { k.c.danger.fg } else { k.c.text_muted };
    let last = index + 1 == s.chat.chats.now().items.len();
    let mine = s
        .history
        .next_undo()
        .is_some_and(|(_, by)| by == Author::Agent);
    let undo = (*note == Note::Changed && last && mine && !s.chat.is_working()).then(|| {
        Button::new("Undo")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .icon(&icons::UNDO)
            .help("Put the project back as it was before this turn (⌘Z)")
            .on_press(Studio::undo)
            .build(k)
            .key("undo-turn")
    });
    let line = row()
        .w_full()
        .min_h(24.0)
        .gap(8.0)
        .center_y()
        .child(
            text(words)
                .min_w(0.0)
                .wrap()
                .wrap_anywhere()
                .selectable(true)
                .font(k.ty.small)
                .color(color),
        )
        .children(undo);
    col()
        .key(format!("item-{index}"))
        .w_full()
        .px(4.0)
        .gap(4.0)
        .child(line)
        .children(wrong.map(|wrong| small(wrong.as_str(), k).wrap().selectable(true)))
}

// An agent that cannot work

fn missing(s: &Studio, k: &Kit) -> Option<El> {
    let missing = s.chat.missing()?;
    if !s.chat.chats.now().steps.is_empty() {
        return None;
    }
    let agent = s.chat.choice.agent;
    let name = agent.name();
    let title = match missing {
        Missing::NotInstalled => format!("{name} is not installed"),
        Missing::SignedOut => format!("{name} is not signed in"),
        Missing::Broken(_) => format!("{name} is not responding"),
    };
    Some(
        col()
            .key("missing")
            .role("alert")
            .w_full()
            .px(12.0)
            .pb(8.0)
            .child(
                col()
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .gap(8.0)
                    .radius(12.0)
                    .border(1.0, k.c.border_base)
                    .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
                    .child(
                        row()
                            .gap(6.0)
                            .child(
                                Button::new("Check again")
                                    .variant(ButtonVariant::Outline)
                                    .control_size(ControlSize::Small)
                                    .on_press(move |s: &mut Studio| s.chat.look_again(agent))
                                    .build(k)
                                    .key("look-again"),
                            )
                            .child(
                                Button::new("Agent settings…")
                                    .variant(ButtonVariant::Ghost)
                                    .control_size(ControlSize::Small)
                                    .on_press(|s: &mut Studio, tx: &mut Tx| {
                                        s.chat_settings(None, tx)
                                    })
                                    .build(k)
                                    .key("agent-settings"),
                            ),
                    ),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_told_in_plain_words() {
        let says = |kind, what: &str| {
            says(&Step {
                id: String::new(),
                kind,
                what: what.into(),
            })
        };
        assert_eq!(says(StepKind::Edit, "/a b/project.json"), "Edit project");
        assert_eq!(says(StepKind::Read, "project.json"), "Read project");
        assert_eq!(
            says(StepKind::Read, "/a/.cache/still-75.png"),
            "View frame 75"
        );
        assert_eq!(says(StepKind::Command, "studio check"), "Check project");
        assert_eq!(
            says(StepKind::Command, "studio still 0 75"),
            "Render frames 0 75"
        );
        assert_eq!(
            says(StepKind::Command, "studio still 75 --around clip-3"),
            "Render frame 75 around clip-3"
        );
        assert_eq!(
            says(StepKind::Read, "/a/.cache/still-75-clip-3.png"),
            "View clip-3 in frame 75"
        );
        assert_eq!(says(StepKind::Command, "studio cover"), "Render cover");
        assert_eq!(
            says(StepKind::Read, "/a/.cache/still-cover.png"),
            "View cover"
        );
        assert_eq!(says(StepKind::Command, "ls -la"), "Run ls -la");
    }
}
