//! The conversation with an agent. What is typed for it is in `composer.rs`.

use emotion_agent::{Agent, Missing, Step, StepKind};
use emotion_project::Author;
use rune::{El, Icon, PopupItem, PopupMenu, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, CopyButton, IconButton, IconButtonVariant, Kit, Markdown,
    MarkdownStyle, Spinner, glyphs,
};

use super::{composer, icons, side_panel};
use crate::chat::{Found, Item, Note, State};
use crate::layout::{Panel, Zone};
use crate::studio::Studio;

const MESSAGES: &str = "messages";
/// Space beside the messages.
const SIDE: f32 = 16.0;

/// What to start with, for somebody who does not know what an agent can do.
const IDEAS: [&str; 3] = [
    "Đổi tiêu đề và cho nó hiện sớm hơn 1 giây",
    "Thêm một dòng chữ giới thiệu ở 3 giây đầu",
    "Đổi màu nền và chữ cho dễ đọc hơn",
];

pub fn view(s: &Studio, zone: Zone, k: &Kit) -> El {
    let button = |glyph: &'static Icon, help: &'static str| {
        IconButton::new(glyph)
            .variant(IconButtonVariant::Ghost)
            .side(28.0)
            .help(match s.chat.is_working() {
                true => "Đợi agent làm xong đã",
                false => help,
            })
            .disabled(s.chat.is_working())
    };
    let mut buttons = Vec::new();
    if !s.chat.chats.titles().is_empty() {
        let history = button(&icons::HISTORY, "Các cuộc trò chuyện");
        let history = history.on_press(|s: &mut Studio, tx: &mut Tx| chats(s, tx));
        buttons.push(history.build(k).key("chats"));
        let new = button(&glyphs::PLUS, "Trò chuyện mới");
        buttons.push(new.on_press(Studio::new_chat).build(k).key("new-chat"));
    }
    let content = || {
        col()
            .key("chat")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(conversation(s, zone.size, k))
            .children(missing(s, k))
            .child(composer::view(s, k))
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
        return area.child(start(s, k));
    }
    // Reading the style from the kit is not free, and most rebuilds change one message.
    let style = MarkdownStyle::from_kit(k);
    let mut by = None;
    let groups = chat.groups().into_iter().map(|group| {
        let first = group.start;
        match &chat.items[first] {
            Item::You(words) => you(first, words, width, k),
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
        .label("Cuộc trò chuyện")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SIDE)
        .pt(4.0)
        .pb(12.0)
        .gap(14.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .on_at_bottom(|s: &mut Studio, at| s.chat.away = !at)
        .children(groups)
        .children(going(s, k));
    let down = s.chat.away.then(|| {
        // It floats over the end of the messages.
        el().key("to-end").w_full().h(0.0).child(
            IconButton::new(&glyphs::CHEVRON_DOWN)
                .variant(IconButtonVariant::Outline)
                .side(30.0)
                .help("Xuống cuối")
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

/// An empty conversation: what this is for, and something to begin with.
fn start(s: &Studio, k: &Kit) -> El {
    let ideas = IDEAS.map(|idea| {
        Button::new(idea)
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::Large)
            .disabled(s.chat.missing().is_some())
            .on_press(move |s: &mut Studio| {
                let mut edit = rune::TextEdit::new(idea);
                (edit.anchor, edit.focus) = (idea.len(), idea.len());
                edit.focused = true;
                s.chat.composer = edit;
            })
            .build(k)
            .key(idea)
            .w_full()
    });
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(16.0)
        .gap(6.0)
        .center()
        .child(icon(&icons::CHAT, 24.0).color(k.c.icon_faint).a11y_hidden())
        .child(
            text("Nhờ agent sửa video")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            text("Nói điều bạn muốn. Agent sửa ngay trên timeline, ⌘Z trả lại cả lượt.")
                .wrap()
                .align(rune::Align::Center)
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
        .child(col().w_full().pt(10.0).gap(8.0).children(ideas))
}

fn you(index: usize, words: &str, width: f32, k: &Kit) -> El {
    row()
        .key(format!("item-{index}"))
        .w_full()
        .justify_end()
        .child(
            col()
                .max_w(width - 2.0 * SIDE - 32.0)
                .px(12.0)
                .py(8.0)
                .radius(14.0)
                .fill(k.c.pressed)
                .child(
                    text(words)
                        .wrap()
                        .wrap_anywhere()
                        .selectable(true)
                        .font(k.ty.ui)
                        .color(k.c.text_base),
                ),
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
    let failed = items
        .iter()
        .any(|i| matches!(i, Item::Step(_, State::Failed(_))));
    let now = items.iter().rev().find_map(|item| match item {
        Item::Step(step, State::Going) => Some(says(step)),
        _ => None,
    });
    let title = match (now.filter(|_| last), steps) {
        (Some(now), _) => now,
        (None, 0) => "Suy nghĩ".into(),
        (None, steps) => format!("{steps} bước"),
    };
    let title = match failed && !last {
        true => format!("{title}, có bước không được"),
        false => title,
    };
    let chevron = match open {
        true => &glyphs::CHEVRON_DOWN,
        false => &glyphs::CHEVRON_RIGHT,
    };
    let head = k
        .interactive(row())
        .key(format!("steps-{first}"))
        .role("button")
        .label(title.clone())
        .expanded(open)
        .h(24.0)
        .px(4.0)
        .gap(6.0)
        .radius(6.0)
        .center_y()
        .on_press(move |s: &mut Studio| {
            if !s.chat.unfolded.remove(&first) {
                s.chat.unfolded.insert(first);
            }
        })
        .child(icon(chevron, 12.0).color(k.c.icon_faint))
        .child(
            text(title)
                .min_w(0.0)
                .truncate()
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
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
                StepKind::Read => &glyphs::EYE,
                StepKind::Edit => &icons::PENCIL,
                StepKind::Command => &icons::TERMINAL,
                StepKind::Search => &glyphs::SEARCH,
                StepKind::Other => &glyphs::SPARKLE,
            };
            let mark = match state {
                State::Going => Spinner::new().size(11.0).color(k.c.icon_accent).build(k),
                State::Done => icon(glyph, 12.0).color(k.c.icon_faint),
                State::Failed(_) => icon(&glyphs::CIRCLE_X, 12.0).color(k.c.danger.fg),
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
    let still = file
        .strip_prefix("still-")
        .and_then(|f| f.strip_suffix(".png"));
    match step.kind {
        StepKind::Read | StepKind::Edit if file == "project.json" => match step.kind {
            StepKind::Read => "Đọc dự án".into(),
            _ => "Sửa dự án".into(),
        },
        StepKind::Read => match still {
            Some(frame) => format!("Nhìn khung hình {frame}"),
            None => format!("Đọc {file}"),
        },
        StepKind::Edit => format!("Sửa {file}"),
        StepKind::Command => match what.strip_prefix("studio ").map(str::trim) {
            Some("check") => "Kiểm tra dự án".into(),
            Some(command) if command.starts_with("still ") => {
                format!("Vẽ khung hình {}", command["still ".len()..].trim())
            }
            _ => format!("Chạy {what}"),
        },
        StepKind::Search => format!("Tìm {what}"),
        StepKind::Other => what.into(),
    }
}

/// Shows that the agent is at it, and for how long.
fn going(s: &Studio, k: &Kit) -> Option<El> {
    let working = s.chat.working.as_ref()?;
    let name = working.agent.name();
    let words = match (&s.chat.asking, working.seconds) {
        (Some(_), _) => format!("{name} đang đợi bạn"),
        (None, 0..3) => format!("{name} đang làm"),
        (None, seconds @ 3..60) => format!("{name} đang làm · {seconds} giây"),
        (None, seconds) => format!(
            "{name} đang làm · {} phút {} giây",
            seconds / 60,
            seconds % 60
        ),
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
        Note::Changed => "Đã sửa dự án.".to_owned(),
        Note::Stopped => "Bạn đã dừng lượt này.".into(),
        Note::Fixing => "Bản vừa sửa còn lỗi, agent đang sửa lại.".into(),
        Note::Broken(problems) => {
            wrong = Some(problems);
            "Bản agent viết không dùng được, nên app giữ bản gần nhất còn tốt.".into()
        }
        Note::SignedOut(agent) => format!("{} chưa đăng nhập.", agent.name()),
        Note::Refused(what) => {
            format!("Agent dừng lại vì không được phép dùng {what}. Hãy thử nói cách khác.")
        }
        Note::Failed(words) if words.is_empty() => {
            "Agent dừng giữa chừng mà không nói lý do.".into()
        }
        Note::Failed(words) => format!("Agent gặp lỗi: {words}"),
    };
    let bad = !matches!(note, Note::Changed | Note::Stopped | Note::Fixing);
    let color = if bad { k.c.danger.fg } else { k.c.text_muted };
    let last = index + 1 == s.chat.chats.now().items.len();
    let mine = s
        .history
        .next_undo()
        .is_some_and(|(_, by)| by == Author::Agent);
    let undo = (*note == Note::Changed && last && mine && !s.chat.is_working()).then(|| {
        Button::new("Hoàn tác")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .icon(&icons::UNDO)
            .help("Trả lại dự án như trước lượt này (⌘Z)")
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
    let agent = s.chat.choice.agent;
    let name = agent.name();
    let (title, hint, command) = match missing {
        Missing::NotInstalled => (
            format!("Chưa cài {name}"),
            "Chạy lệnh này trong Terminal, rồi bấm Kiểm tra lại.".into(),
            Some(agent.install()),
        ),
        Missing::SignedOut => (
            format!("{name} chưa đăng nhập"),
            "Chạy lệnh này trong Terminal để đăng nhập, rồi bấm Kiểm tra lại.".into(),
            Some(agent.sign_in()),
        ),
        Missing::Broken(why) => (
            format!("{name} không trả lời"),
            format!(
                "Thử chạy `{}` trong Terminal xem nó báo gì ({why}).",
                agent.program()
            ),
            None,
        ),
    };
    let command = command.map(|command| {
        row()
            .w_full()
            .pl(10.0)
            .pr(4.0)
            .py(4.0)
            .gap(4.0)
            .radius(8.0)
            .fill(k.c.pressed)
            .center_y()
            .child(
                text(command)
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap()
                    .wrap_anywhere()
                    .selectable(true)
                    .font(mono(k))
                    .color(k.c.text_base),
            )
            .child(
                CopyButton::new(command)
                    .help("Sao chép lệnh")
                    .copied_help("Đã sao chép")
                    .build(k)
                    .key("copy-command"),
            )
    });
    let others = Agent::ALL
        .into_iter()
        .filter(|other| *other != agent && matches!(s.chat.found(*other), Some(Found::Ready(_))));
    let others = others.map(|other| {
        Button::new(format!("Dùng {}", other.name()))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut Studio| s.choose_agent(other))
            .build(k)
            .key(other.program())
    });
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
                    .child(small(hint, k).wrap())
                    .children(command)
                    .child(
                        row()
                            .gap(6.0)
                            .child(
                                Button::new("Kiểm tra lại")
                                    .variant(ButtonVariant::Outline)
                                    .control_size(ControlSize::Small)
                                    .on_press(move |s: &mut Studio| s.chat.look_again(agent))
                                    .build(k)
                                    .key("look-again"),
                            )
                            .children(others)
                            .child(el().grow(1.0)),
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
        assert_eq!(says(StepKind::Edit, "/a b/project.json"), "Sửa dự án");
        assert_eq!(says(StepKind::Read, "project.json"), "Đọc dự án");
        assert_eq!(
            says(StepKind::Read, "/a/.cache/still-75.png"),
            "Nhìn khung hình 75"
        );
        assert_eq!(says(StepKind::Command, "studio check"), "Kiểm tra dự án");
        assert_eq!(
            says(StepKind::Command, "studio still 0 75"),
            "Vẽ khung hình 0 75"
        );
        assert_eq!(says(StepKind::Command, "ls -la"), "Chạy ls -la");
    }
}
