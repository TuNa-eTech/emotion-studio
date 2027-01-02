//! The conversation with an agent. What is typed for it is in `composer.rs`.

use std::collections::BTreeMap;
use std::ops::Range;

use emotion_agent::Missing;
use emotion_project::Author;
use rune::{El, Icon, PopupItem, PopupMenu, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, MarkdownStyle, Spinner,
};

use super::reply::{self, Reply};
use super::{composer, icons, picks, side_panel};
use crate::chat::{Item, Note};
use crate::importer::{Then, can_import};
use crate::layout::{Panel, Zone};
use crate::replies::{Place, duration};
use crate::request::Message;
use crate::studio::Studio;

mod steps;

pub use steps::details;

const MESSAGES: &str = "messages";
/// Space beside the messages.
const SIDE: f32 = 16.0;
/// Beside what the person wrote, for its buttons.
const BESIDE: f32 = 54.0;
/// A sent message with more lines than `LONG` shows its first `SHORT`.
const LONG: usize = 8;
const SHORT: usize = 6;
/// The longest problem that is told in full.
const SENTENCE: usize = 200;

pub(super) fn always_allow(s: &Studio) -> rune_kit::Switch {
    rune_kit::Switch::new(s.project_trusted())
        .label("Always allow")
        .disabled(s.projects.trust_key.is_none())
        .on_toggle(Studio::toggle_always_allow)
}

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
    // A decision card has its own actions. This switch only affects sending messages.
    if s.chat.local.outgoing.is_none() && s.chat.asking.is_none() {
        buttons.push(
            always_allow(s)
                .build(k)
                .key("always-allow")
                .h(28.)
                .pr(8.)
                .preserve_focus_on_press(true)
                .help(if s.projects.trust_key.is_none() {
                    "Studio can’t verify this project folder. Copy your draft and restart Studio."
                } else {
                    "Send immediately. Agents may edit files, run project commands, share project data with their provider and use credits."
                }),
        );
    }
    if !s.chat.chats.titles().is_empty() || s.chat.chats.hidden() > 0 {
        let history = button(&icons::HISTORY, "Conversations");
        let history = history.on_press(|s: &mut Studio, tx: &mut Tx| chats(s, tx));
        buttons.push(history.build(k).key("chats"));
        let new = button(&icons::PLUS, "New conversation");
        buttons.push(new.on_press(Studio::new_chat).build(k).key("new-chat"));
    }
    let content = || {
        // An active agent prompt takes precedence over an open picker, a
        // queued send confirmation, or status notices. Preserve those drafts.
        if let Some(asking) = &s.chat.asking {
            return col()
                .key("chat")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .child(conversation(s, zone.size, k))
                .child(composer::prompt(s, asking, zone.size, k));
        }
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
                || s.ai.managed.form.is_some()
                || s.ai.managed.reviewing.is_some()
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
                    .then(|| super::templates::waiting(s, k))
                    .flatten(),
            )
            .children(
                (!modal && !picking)
                    .then(|| super::chat_tools::bar(s, k))
                    .flatten(),
            )
            .children((!modal).then(|| composer::view(s, zone.size, picking, k)))
    };
    let panel = side_panel(Panel::Chat, "Chat", &icons::CHAT, zone, buttons, content, k);
    if s.exporter.open {
        return panel;
    }
    let panel = match s.media.dropping_on_chat {
        true => panel.border(2.0, k.c.icon_accent),
        false => panel,
    };
    panel
        .accepts_files(can_import)
        .on_drop_files(|s: &mut Studio, files, _: &mut Tx| s.drop_files_on_chat(files))
        .on_drop_hover(|s: &mut Studio, over, _: &mut Tx| s.media.dropping_on_chat = over)
        .on_drop_rejected(|s: &mut Studio, files, _: &mut Tx| s.refuse_files(files, &Then::Mention))
}

fn chats(s: &mut Studio, tx: &mut Tx) {
    let titles = s.chat.chats.titles().into_iter();
    let menu = PopupMenu::new().items(titles.map(|(index, title)| {
        PopupItem::new(index.to_string(), title).checked(s.chat.chats.is_open(index))
    }));
    let menu = match s.chat.chats.hidden() {
        0 => menu,
        n => {
            let subject = if n == 1 {
                "conversation needs"
            } else {
                "conversations need"
            };
            menu.item(
                PopupItem::new(
                    "unavailable",
                    format!("{n} {subject} a newer version of Emotion Studio"),
                )
                .enabled(false),
            )
        }
    };
    let menu = menu
        .separator()
        .item(PopupItem::new("copy", "Copy this conversation"));
    tx.popup_menu(menu, "chats", |s: &mut Studio, picked, tx| {
        if picked == Some("copy") {
            s.copy_chat(tx);
        } else if let Some(index) = picked.and_then(|p| p.parse().ok()) {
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
            .child(super::chat_tools::start(s.chat.choice.agent, k));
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
    let asked = s.chat.working.as_ref().map(|working| working.asked);
    let turns = chat.turns(asked).into_iter().map(|turn| (turn.end, turn));
    let turns: BTreeMap<usize, Range<usize>> = turns.collect();
    let project = s.history.project();
    let video = Some((project.fps, project.duration));
    let groups = chat
        .groups()
        .into_iter()
        .filter(|group| originals || group.end > compact)
        .flat_map(|group| {
            let first = group.start;
            let end = turns.get(&group.end).map(|turn| ended(s, turn, width, k));
            let item = match &chat.items[first] {
                // The line at the end of the turn says so.
                Item::Note(Note::Changed) => None,
                Item::You(_) if chat.continued.contains(&first) => None,
                Item::You(message) => Some(you(s, first, message, width, k)),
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
                    )
                    .into(),
                Item::Agent(agent, words) => {
                    // Names matter once there are two of them.
                    let other = by.replace(*agent).is_some_and(|by| by != *agent);
                    let going = s.chat.is_working() && group.end == chat.items.len();
                    let reply = Reply {
                        id: format!("reply-{first}"),
                        words,
                        going,
                        video,
                    };
                    let name = other.then(|| small(agent.name(), k));
                    col()
                        .key(format!("item-{first}"))
                        .w_full()
                        .gap(4.0)
                        .children(name)
                        .child(reply.view(s, &style, k))
                        .into()
                }
                Item::Thought(_) | Item::Step(..) => {
                    let items = &chat.items[group.clone()];
                    Some(steps::work(s, first, items, group.end, k))
                }
                Item::Note(what) => Some(note(s, first, what, k)),
            };
            item.into_iter().chain(end)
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
    let widest = width - 2.0 * SIDE - BESIDE;
    let inner = widest - 24.0;
    let open = s.chat.unfolded.contains(&index);
    let is_long = |words: &str| lines(words, inner, k.ty.ui.size) > LONG;
    let long = message.0.iter().any(|request| is_long(&request.words));
    let several = message.0.len() > 1;
    let requests = message.0.iter().enumerate().map(|(number, request)| {
        let words = match several {
            true => format!("{}. {}", number + 1, request.words),
            false => request.words.clone(),
        };
        let shown = match is_long(&request.words) && !open {
            true => SHORT,
            false => 0,
        };
        col()
            .key(format!("request-{number}"))
            .items_start()
            .gap(6.0)
            .children(picks::sent(s, request, inner, k))
            .child(
                text(words)
                    .wrap()
                    .wrap_anywhere()
                    .max_lines(shown)
                    .selectable(true)
                    .font(k.ty.ui)
                    .color(k.c.text_base),
            )
            .children(
                request
                    .generation
                    .as_ref()
                    .and_then(|key| s.ai.managed.latest(key))
                    .map(|r| {
                        super::chat_tools::generation::status(
                            s,
                            r,
                            &format!("gen-{index}-{number}"),
                            k,
                        )
                    }),
            )
    });
    let more = long.then(|| {
        let name = if open { "Show less" } else { "Show more" };
        Button::new(name)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut Studio| {
                if !s.chat.unfolded.remove(&index) {
                    s.chat.unfolded.insert(index);
                }
            })
            .build(k)
            .key(format!("more-{index}"))
            .expanded(open)
    });
    let copy = reply::copy(
        s,
        &format!("you-{index}"),
        "Copy message",
        k,
        move |s| match s.chat.chats.now().items.get(index) {
            Some(Item::You(message) | Item::Local(message, _)) => message.words(),
            _ => String::new(),
        },
    );
    let is_sent = matches!(s.chat.chats.now().items.get(index), Some(Item::You(_)));
    let edit = is_sent.then(|| {
        let free = s.can_edit_messages();
        IconButton::new(&icons::PENCIL)
            .variant(IconButtonVariant::Ghost)
            .side(24.0)
            .help(match free {
                true => "Edit and send again",
                false if s.chat.is_working() => "Wait for the turn to end to edit this message",
                false => "Send or clear your draft to edit this message",
            })
            .disabled(!free)
            .on_press(move |s: &mut Studio, _: &mut Tx| s.edit_message(index))
            .build(k)
            .key(format!("edit-{index}"))
    });
    row()
        .key(format!("item-{index}"))
        .w_full()
        .justify_end()
        .items_end()
        .gap(4.0)
        .hover_group()
        .child(
            row()
                .pb(6.0)
                .group_opacity(0.0, 1.0)
                .children(edit)
                .child(copy),
        )
        .child(
            col()
                .max_w(widest)
                .px(12.0)
                .py(8.0)
                .gap(12.0)
                .items_start()
                .radius(14.0)
                .fill(k.c.pressed)
                .children(requests)
                .children(more),
        )
}

/// About how many lines words take. Only long messages are cut, so it need not be exact.
fn lines(words: &str, width: f32, size: f32) -> usize {
    let fit = (width / (size * 0.5)).max(1.0) as usize;
    let lines = words.lines().map(|line| line.chars().count().div_ceil(fit));
    lines.map(|lines| lines.max(1)).sum()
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

/// Shows that the agent is at it, and for how long.
fn going(s: &Studio, k: &Kit) -> Option<El> {
    let working = s.chat.working.as_ref()?;
    let name = working.agent.name();
    let words = match (&s.chat.asking, working.seconds) {
        _ if s.chat.emotion.stopping => "Stopping…".to_owned(),
        (Some(_), _) => format!("{name} is waiting for you"),
        (None, 0..3) => format!("{name} is working"),
        (None, seconds) => format!("{name} is working · {}", duration(seconds)),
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

/// The end of a turn: how long it took, and what can be done about it.
fn ended(s: &Studio, turn: &Range<usize>, width: f32, k: &Kit) -> El {
    let chat = s.chat.chats.now();
    let asked = turn.start;
    let base = row()
        .key(format!("turn-end-{asked}"))
        .role("group")
        .label("End of the turn")
        .w_full()
        .gap(2.0)
        .center_y();
    if s.chat.billing == Some(asked) {
        return bill_again(
            asked,
            s.can_continue(asked),
            chat.outcome(turn).is_some_and(|o| o.charge.is_some()),
            k,
        );
    }
    let is_last = turn.end == chat.items.len() && !s.chat.is_working();
    let items = &chat.items[turn.clone()];
    let changed = items.contains(&Item::Note(Note::Changed));
    let outcome = chat.outcome(turn);
    let words = match (changed, outcome) {
        (true, Some(outcome)) => format!("Edited in {}", duration(outcome.seconds.max(1))),
        (true, None) => "Project edited".into(),
        (false, Some(outcome)) => format!("Worked for {}", duration(outcome.seconds.max(1))),
        (false, None) => String::new(),
    };
    let button = |name: &'static str, glyph: &'static Icon, help: &'static str| {
        let button = Button::new(name)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .help(help);
        // The words matter more than the pictures where there is little room.
        match width < 330.0 {
            true => button,
            false => button.icon(glyph),
        }
    };
    let says = items.iter().any(|item| matches!(item, Item::Agent(..)));
    let copy = says.then(|| {
        let turn = turn.clone();
        let id = format!("turn-{asked}");
        reply::copy(s, &id, "Copy answer", k, move |s| {
            s.chat.chats.now().answer(turn.clone())
        })
    });
    let resume = s.can_continue(asked);
    let retry = (is_last && (resume || chat.went_wrong(turn.clone()))).then(|| {
        button(
            if resume { "Continue" } else { "Retry" },
            &icons::REDO,
            if resume {
                "Continue in a new paid message"
            } else {
                "Send the same request again"
            },
        )
        .disabled(!s.chat.takes_messages() || s.chat.local.outgoing.is_some())
        .on_press(move |s: &mut Studio| s.retry_turn(asked, false))
        .build(k)
        .key(if resume {
            format!("continue-{asked}")
        } else {
            format!("retry-{asked}")
        })
    });
    let place = outcome.and_then(|o| o.place.as_ref());
    let project = s.history.project();
    let place = place.filter(|place| match place {
        Place::Clips { ids, .. } => {
            ids.is_empty() || ids.iter().any(|id| project.clip(id).is_some())
        }
        _ => true,
    });
    let show = place.cloned().map(|place| {
        button("Show", &icons::EYE, "Go to what changed")
            .on_press(move |s: &mut Studio| s.show_change(&place))
            .build(k)
            .key(format!("show-{asked}"))
    });
    let mine = s.history.next_undo();
    let mine = mine.is_some_and(|(_, by)| by == Author::Agent);
    let undo = (changed && is_last && mine).then(|| {
        button(
            "Undo",
            &icons::UNDO,
            "Put the project back as it was before this turn (⌘Z)",
        )
        .on_press(Studio::undo)
        .build(k)
        .key("undo-turn")
    });
    let unconfirmed = outcome
        .and_then(|o| o.charge.as_ref())
        .is_some_and(|c| c.amount.is_none() && !c.confirming);
    let mut summary = small(words, k);
    if let Some(c) = outcome.and_then(|o| o.charge.as_ref()) {
        summary = if unconfirmed {
            small(c.label(), k)
        } else {
            summary.help(c.label())
        };
    }
    base.children(copy)
        .child(
            (if unconfirmed {
                summary.wrap()
            } else {
                summary.truncate()
            })
            .grow(1.0)
            .min_w(0.0)
            .px(4.0)
            .key(format!("took-{asked}")),
        )
        .children(
            (resume
                && !unconfirmed
                && !items
                    .iter()
                    .any(|i| matches!(i, Item::Note(Note::Stopped | Note::Interrupted))))
            .then(|| small("Interrupted.", k)),
        )
        .children(retry)
        .children(show)
        .children(undo)
}

/// Asks before a request that may have cost money is sent again.
fn bill_again(asked: usize, resume: bool, native: bool, k: &Kit) -> El {
    let button = |name: &'static str, variant| {
        Button::new(name)
            .variant(variant)
            .control_size(ControlSize::Small)
    };
    col()
        .key(format!("turn-end-{asked}"))
        .role("alert")
        .w_full()
        .px(12.0)
        .py(10.0)
        .gap(8.0)
        .radius(12.0)
        .border(1.0, k.c.border_base)
        .child(
            small(
                if resume{"Continue in a new message? It uses credits up to the selected model’s limit."}else if native{"This message may already have cost credits. Sending again starts a new turn and may cost more."}else{"This turn may already have started a paid job. Emotion checks the original job. Personal services may charge again."},
                k,
            )
            .wrap()
            .color(k.c.text_base),
        )
        .child(
            row()
                .gap(6.0)
                .child(
                    button("Cancel", ButtonVariant::Outline)
                        .on_press(|s: &mut Studio| s.chat.billing = None)
                        .build(k)
                        .key("retry-cancel"),
                )
                .child(
                    button(if resume{"Continue"}else{"Retry anyway"}, ButtonVariant::Ghost)
                        .on_press(move |s: &mut Studio| s.retry_turn(asked, true))
                        .build(k)
                        .key("retry-anyway"),
                ),
        )
}

fn note(s: &Studio, index: usize, note: &Note, k: &Kit) -> El {
    let mut more = None;
    let words = match note {
        Note::Changed => "Project edited.".to_owned(),
        Note::Fonts(fonts) => format!("Added {fonts}"),
        Note::Released(texts) => format!("No longer in the Brand Kit font: {texts}"),
        Note::Interrupted => "Interrupted.".into(),
        Note::Stopped => "You stopped this turn.".into(),
        Note::Fixing => "That edit has errors. The agent is fixing them.".into(),
        Note::Broken(problems) => {
            more = Some(problems);
            "The agent's version can't be used, so the last good one was kept.".into()
        }
        Note::SignedOut(agent) => format!("{} is not signed in.", agent.name()),
        Note::Refused(what) => {
            format!(
                "The agent stopped because it isn't allowed to use {what}. Try asking in another way."
            )
        }
        Note::Failed(words) if words.is_empty() => "The agent stopped without saying why.".into(),
        // A sentence helps. What a program prints when it breaks does not.
        Note::Failed(words) if words.len() > SENTENCE || words.trim().contains('\n') => {
            more = Some(words);
            "The agent ran into a problem.".into()
        }
        Note::Failed(words) => format!("The agent ran into a problem: {words}"),
    };
    let bad = !matches!(
        note,
        Note::Changed
            | Note::Fonts(_)
            | Note::Released(_)
            | Note::Interrupted
            | Note::Stopped
            | Note::Fixing
    );
    let color = if bad { k.c.danger.fg } else { k.c.text_muted };
    let open = s.chat.detailed.contains(&index);
    let toggle = more.map(|_| {
        Button::new("Technical details")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .icon(match open {
                true => &icons::SMALL_DOWN,
                false => &icons::SMALL_RIGHT,
            })
            .on_press(move |s: &mut Studio| s.chat.show_details(index))
            .build(k)
            .key(format!("note-details-{index}"))
            .expanded(open)
    });
    col()
        .key(format!("item-{index}"))
        .w_full()
        .items_start()
        .px(4.0)
        .gap(4.0)
        .child(
            text(words)
                .wrap()
                .wrap_anywhere()
                .selectable(true)
                .font(k.ty.small)
                .color(color),
        )
        .children(toggle)
        .children(more.filter(|_| open).map(|more| details(more, k).pl(22.0)))
}

// An agent that cannot work

fn missing(s: &Studio, k: &Kit) -> Option<El> {
    let missing = s.chat.missing()?;
    if !s.chat.chats.now().steps.is_empty() {
        return None;
    }
    let agent = s.chat.choice.agent;
    let name = agent.name();
    if agent == emotion_agent::Agent::Emotion {
        let words = match missing {
            Missing::Broken(w) => w.as_str(),
            _ => "Sign in to use Emotion.",
        };
        return Some(
            col()
                .key("missing")
                .pb(8.)
                .w_full()
                .px(12.)
                .gap(6.)
                .child(
                    text(words.to_owned())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .wrap(),
                )
                .child(
                    Button::new(s.chat.emotion.button)
                        .on_press(Studio::emotion_action)
                        .build(k)
                        .key("emotion-action"),
                ),
        );
    }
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
                            .children(matches!(missing, Missing::NotInstalled).then(|| {
                                Button::new("Use Emotion")
                                    .control_size(ControlSize::Small)
                                    .on_press(|s: &mut Studio| {
                                        s.choose_agent(emotion_agent::Agent::Emotion)
                                    })
                                    .build(k)
                                    .key("use-emotion")
                            }))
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
