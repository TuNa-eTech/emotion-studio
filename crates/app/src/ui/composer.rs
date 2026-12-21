//! Where messages are typed: the questions of the agent, the messages that wait, the field, and
//! the choice of agent.

use emotion_agent::{About, Agent, Question};
use rune::{
    El, Key, KeyEvent, PopupItem, PopupMenu, ScrollSpec, Tx, col, icon, row, text, text_input,
};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, ProgressCircle,
};

use super::chat::{mono, says};
use super::{icons, picks};
use crate::chat::{Asking, Found};
use crate::importer::Then;
use crate::projects::count;
use crate::studio::Studio;

const FIELD: &str = "composer";
/// Below this the buttons under the field say less, so that the one that sends has room.
const NARROW: f32 = 340.0;
/// The field grows with what is typed up to here, then it scrolls.
const TALLEST: f32 = 160.0;
/// And the list of what is not sent yet up to here.
const UNSENT: f32 = 180.0;
/// The field without the elements over it.
const FIELD_HEIGHT: f32 = 90.0;

pub fn view(s: &Studio, width: f32, k: &Kit) -> El {
    let project = s.history.project();
    let asking = s.chat.asking.as_ref().map(|asking| question(asking, k));
    let suggestions = s.chat.suggestions(project);
    let suggestions = suggestions.map(|(_, found)| {
        let marked = s.chat.marked.min(found.len() - 1);
        let rows = found.into_iter().enumerate().map(|(index, mention)| {
            let line = k
                .interactive(row())
                .key(format!("mention-{index}"))
                .role("option")
                .label(mention.name.clone())
                .w_full()
                .h(28.0)
                .px(10.0)
                .gap(8.0)
                .radius(8.0)
                .center_y()
                .on_press(move |s: &mut Studio| s.take_mention(index))
                .child(
                    text(mention.name)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate_middle()
                        .font(k.ty.ui_compact)
                        .color(k.c.text_base),
                )
                .child(small(mention.kind, k));
            match index == marked {
                true => line.fill(k.c.pressed),
                false => line,
            }
        });
        boxed(k)
            .key("mentions")
            .role("listbox")
            .label("Mention")
            .px(4.0)
            .py(4.0)
            .children(rows)
    });
    let queue = s.chat.queue.iter().enumerate().map(|(index, message)| {
        let about = message.0.iter().find_map(picks::names);
        held(about, &message.line(), k)
            .key(format!("queued-{index}"))
            .child(
                remove()
                    .on_press(move |s: &mut Studio| s.unqueue(index))
                    .build(k)
                    .key(format!("unqueue-{index}")),
            )
    });
    let queued = (!s.chat.queue.is_empty()).then(|| small("Up next", k).px(4.0));
    let waiting = waiting(s, k);
    // In a low window these scroll, because the question and the field have to stay in view.
    let unsent = (queued.is_some() || waiting.is_some()).then(|| {
        col()
            .key("unsent")
            .w_full()
            .min_h(0.0)
            .max_h(UNSENT)
            .shrink_by(20.0)
            .gap(6.0)
            .scroll(ScrollSpec::default())
            .children(queued)
            .children(queue)
            .children(waiting)
    });
    col()
        .key("compose")
        .w_full()
        .min_h(0.0)
        .shrink()
        .px(12.0)
        .pb(12.0)
        .gap(8.0)
        .children(asking)
        .children(unsent)
        .children(suggestions)
        .child(field(s, width, k))
}

/// The requests that are gathered to go together.
fn waiting(s: &Studio, k: &Kit) -> Option<El> {
    let requests = &s.chat.chats.now().waiting;
    if requests.is_empty() {
        return None;
    }
    let rows = requests.iter().enumerate().map(|(index, request)| {
        let words = request.words.lines().next().unwrap_or_default();
        held(picks::names(request), words, k)
            .key(format!("waiting-{index}"))
            .child(
                remove()
                    .on_press(move |s: &mut Studio| s.remove_waiting(index))
                    .build(k)
                    .key(format!("remove-{index}")),
            )
    });
    let send = Button::new(format!("Send {}", count(requests.len() as u64, "request")))
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Small)
        .disabled(!s.chat.takes_messages())
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            s.send_waiting();
            tx.scroll_to_bottom("messages");
        })
        .build(k)
        .key("send-waiting");
    let head = row()
        .w_full()
        .pl(4.0)
        .center_y()
        .child(small("To send together", k).grow(1.0))
        .child(send);
    Some(
        col()
            .key("waiting")
            .role("group")
            .label("To send together")
            .w_full()
            .gap(6.0)
            .child(head)
            .children(rows),
    )
}

/// A message that is not sent yet, on one line.
fn held(about: Option<String>, words: &str, k: &Kit) -> El {
    row()
        .w_full()
        .h(28.0)
        .min_h(28.0)
        .pl(12.0)
        .pr(2.0)
        .gap(6.0)
        .radius(10.0)
        .fill(k.c.pressed)
        .center_y()
        .children(about.map(|about| small(about, k).max_w(96.0).truncate()))
        .child(
            text(words)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(k.ty.small)
                .color(k.c.text_base),
        )
}

fn remove() -> IconButton {
    IconButton::new(&icons::CLOSE)
        .variant(IconButtonVariant::Ghost)
        .side(24.0)
        .help("Remove this request")
}

fn boxed(k: &Kit) -> El {
    col()
        .w_full()
        .radius(14.0)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
}

fn small(words: impl Into<String>, k: &Kit) -> El {
    text(words.into()).font(k.ty.small).color(k.c.text_muted)
}

// The field

fn field(s: &Studio, width: f32, k: &Kit) -> El {
    let narrow = width < NARROW;
    let chat = &s.chat;
    let answers = s.questions_left();
    let placeholder = match (answers, chat.is_working()) {
        (true, _) => "Or type your answer",
        (false, true) => "Queue a message for later",
        (false, false) => "Ask for an edit, @ to mention",
    };
    let input = text_input(&chat.composer, k.ty.ui)
        .key(FIELD)
        .label("Message to the agent")
        .placeholder(placeholder, k.c.text_muted)
        .w_full()
        .min_h(40.0)
        .max_h(TALLEST)
        .px(12.0)
        .pt(10.0)
        .pb(4.0)
        .color(k.c.text_base)
        .caret(k.c.text_base, k.selection())
        .on_edit(|s: &mut Studio| &mut s.chat.composer)
        .on_submit(|s: &mut Studio, tx: &mut Tx| submit(s, tx))
        .on_input_key(|s: &mut Studio, event, _: &mut Tx| key(s, event));
    let attach = IconButton::new(&icons::PLUS)
        .variant(IconButtonVariant::Ghost)
        .side(28.0)
        .help(match chat.is_working() {
            true => "Wait for the agent to finish",
            false => "Add a file to the project and mention it",
        })
        .disabled(chat.is_working())
        .on_press(|s: &mut Studio, tx: &mut Tx| s.choose_media(Then::Mention, tx))
        .build(k)
        .key("attach");
    // An answer is about the question, not about what is selected.
    let about = (!answers && !chat.attachments.iter().any(|a| a.time().is_some()))
        .then(|| picks::selected(s, width - 44.0, k));
    let about = about.flatten().map(|picks| {
        let space = col().key("about").w_full().min_h(0.0).shrink();
        let space = space.px(10.0).pt(10.0).scroll(ScrollSpec::default());
        space.child(picks)
    });
    let attachments = (!answers && !chat.attachments.is_empty()).then(|| {
        let rows = chat.attachments.iter().enumerate().map(|(i, a)| {
            if let crate::request::Attachment::Timeline(t) = a {
                return picks::time_card(s, t, Some(i), k);
            }
            if let crate::request::Attachment::Mark(mark) = a {
                return super::review::chip(s, mark, Some(i), k);
            }
            row()
                .key(format!("attachment-{i}"))
                .w_full()
                .h(26.)
                .center_y()
                .pl(10.)
                .child(small(a.name(), k).grow(1.).min_w(0.).truncate_middle())
                .child(
                    remove()
                        .on_press(move |s: &mut Studio| {
                            s.chat.attachments.remove(i);
                            s.save_chats();
                        })
                        .build(k)
                        .key(format!("detach-{i}")),
                )
        });
        col()
            .key("attachments")
            .w_full()
            .max_h(146.)
            .gap(3.)
            .px(3.)
            .pt(4.)
            .shrink()
            .min_h(0.)
            .scroll(ScrollSpec::default())
            .children(rows)
    });
    let field = boxed(k)
        .key("field")
        .radius(16.0)
        .children(about)
        .children(attachments);
    let field = field.min_h(FIELD_HEIGHT).shrink();
    field.child(input).child(
        row()
            .key("under-field")
            .w_full()
            .h(40.0)
            .px(6.0)
            .gap(2.0)
            .center_y()
            .child(
                // A long model name is cut off rather than the button that sends.
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .gap(2.0)
                    .center_y()
                    .clip_rounded(0.0)
                    .child(attach)
                    .child(agent(s, k))
                    .children(effort(s, narrow, k)),
            )
            .children(memory(s, narrow, k))
            .child(send(s, k)),
    )
}

fn submit(s: &mut Studio, tx: &mut Tx) {
    s.send();
    tx.scroll_to_bottom("messages");
}

/// Keys that are not for the text. Returns whether the key was one.
fn key(s: &mut Studio, event: &KeyEvent) -> bool {
    // After a message the field is empty and still has the keyboard, and what is to be undone is
    // the agent's work.
    if event.is_command('z') && s.chat.composer.text.is_empty() {
        match event.mods.shift {
            true => s.redo(),
            false => s.undo(),
        }
        return true;
    }
    let Some((at, found)) = s.chat.suggestions(s.history.project()) else {
        // Another `@`, or the same one typed again, opens the list again.
        if matches!(&event.key, Key::Text(text) if text == "@") {
            s.chat.unlisted = None;
        }
        return false;
    };
    let last = found.len() - 1;
    let marked = s.chat.marked.min(last);
    match event.key {
        Key::Down => s.chat.marked = if marked == last { 0 } else { marked + 1 },
        Key::Up => s.chat.marked = if marked == 0 { last } else { marked - 1 },
        Key::Enter | Key::Tab => s.take_mention(marked),
        Key::Escape => s.chat.unlisted = Some(at),
        _ => return false,
    }
    true
}

/// Sends, or stops the agent while there is nothing to send.
fn send(s: &Studio, k: &Kit) -> El {
    let empty = s.chat.composer.text.trim().is_empty() && !s.has_note_text();
    let button = |glyph, help| {
        IconButton::new(glyph)
            .variant(IconButtonVariant::Submit)
            .side(28.0)
            .help(help)
    };
    if s.chat.is_working() && empty {
        return button(&icons::STOP, "Stop the agent")
            .on_press(Studio::stop_agent)
            .build(k)
            .key("stop")
            .radius(14.0);
    }
    let missing = !s.chat.takes_messages();
    let waiting = !s.chat.chats.now().waiting.is_empty() && !s.questions_left();
    let help = match (missing, empty) {
        (true, _) => "This agent isn't ready yet",
        (false, true) => "Type a message first",
        (false, false) if waiting => "Send all requests (⏎)",
        (false, false) => "Send (⏎)",
    };
    button(&icons::SEND, help)
        .disabled(missing || empty)
        .on_press(submit)
        .build(k)
        .key("send")
        .radius(14.0)
}

// The choice

fn agent(s: &Studio, k: &Kit) -> El {
    let choice = &s.chat.choice;
    let (model, _) = s.chat.model();
    let chosen = model.filter(|m| m.id.is_some()).map(|m| m.name.as_str());
    let label = chosen.unwrap_or(choice.agent.name());
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .help("Choose agent and model")
        .trailing_with(|ink| icon(&icons::SMALL_DOWN, 10.0).color(ink))
        .on_press(|s: &mut Studio, tx: &mut Tx| agents(s, tx))
        .build(k)
        .key("agent")
}

fn agents(s: &mut Studio, tx: &mut Tx) {
    s.chat.look_for(&Agent::ALL);
    let choice = s.chat.choice.clone();
    let mut menu = PopupMenu::new().items(Agent::ALL.map(|agent| {
        let name = agent.name();
        let title = match s.chat.found(agent) {
            Some(Found::Missing(emotion_agent::Missing::NotInstalled)) => {
                format!("{name} (not installed)")
            }
            Some(Found::Missing(emotion_agent::Missing::SignedOut)) => {
                format!("{name} (not signed in)")
            }
            Some(Found::Missing(_)) => format!("{name} (not responding)"),
            _ => name.into(),
        };
        PopupItem::new(agent.program(), title).checked(agent == choice.agent)
    }));
    if let Some(Found::Ready(ready)) = s.chat.found(choice.agent) {
        let now = choice.model(ready).map(|m| &m.id);
        menu = menu.separator();
        for (index, model) in ready.models.iter().enumerate() {
            let title = match (&model.id, model.name.as_str()) {
                (Some(_), name) => name.into(),
                (None, "") => "Default model".into(),
                (None, name) => format!("Default ({name})"),
            };
            let item = PopupItem::new(format!("model-{index}"), title);
            menu = menu.item(item.checked(now == Some(&model.id)));
        }
    }
    tx.popup_menu(menu, "agent", |s: &mut Studio, picked, _| {
        let Some(picked) = picked else { return };
        if let Some(agent) = Agent::ALL.into_iter().find(|a| a.program() == picked) {
            return s.choose_agent(agent);
        }
        let index = picked.strip_prefix("model-").and_then(|i| i.parse().ok());
        let ready = match s.chat.found(s.chat.choice.agent) {
            Some(Found::Ready(ready)) => ready,
            _ => return,
        };
        let model = index.and_then(|index: usize| ready.models.get(index));
        if let Some(model) = model {
            s.choose_model(model.id.clone());
        }
    });
}

/// Stands for the model's own effort in the menu.
const OWN: &str = "own";
const EFFORTS: [(&str, &str); 6] = [
    ("none", "None"),
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
    ("xhigh", "Extra high"),
    ("max", "Max"),
];

/// How much the model thinks, if that can be chosen.
fn effort(s: &Studio, narrow: bool, k: &Kit) -> Option<El> {
    let (model, effort) = s.chat.model();
    if model?.efforts.is_empty() {
        return None;
    }
    let name = effort.map_or("Default", effort_name);
    let label = match narrow {
        true => name.to_owned(),
        false => format!("Effort: {name}"),
    };
    Some(
        Button::new(label)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .help("Reasoning effort")
            .trailing_with(|ink| icon(&icons::SMALL_DOWN, 10.0).color(ink))
            .on_press(|s: &mut Studio, tx: &mut Tx| efforts(s, tx))
            .build(k)
            .key("effort"),
    )
}

fn effort_name(effort: &str) -> &str {
    let known = EFFORTS.iter().find(|(id, _)| *id == effort);
    known.map_or(effort, |(_, name)| name)
}

fn efforts(s: &mut Studio, tx: &mut Tx) {
    let (Some(model), now) = s.chat.model() else {
        return;
    };
    let mut menu = PopupMenu::new().item(PopupItem::new(OWN, "Default").checked(now.is_none()));
    for effort in &model.efforts {
        let item = PopupItem::new(effort, effort_name(effort));
        menu = menu.item(item.checked(now == Some(effort)));
    }
    tx.popup_menu(menu, "effort", |s: &mut Studio, picked, _| {
        if let Some(picked) = picked {
            s.choose_effort((picked != OWN).then(|| picked.to_owned()));
        }
    });
}

/// How full the agent's memory of this conversation is.
fn memory(s: &Studio, narrow: bool, k: &Kit) -> Option<El> {
    let session = s.chat.chats.now().session(s.chat.choice.agent)?;
    if session.tokens == 0 {
        return None;
    }
    let used = format!("{:.0}k tokens", session.tokens as f64 / 1000.0);
    let Some(of) = session.of.filter(|of| *of > 0) else {
        return Some(small(used, k).px(6.0).help("Context used"));
    };
    let share = (session.tokens as f64 / of as f64).min(1.0) as f32;
    let percent = format!("{:.0}%", share * 100.0);
    let words = format!("{percent} of context used ({used})");
    Some(
        row()
            .key("memory")
            .px(6.0)
            .gap(5.0)
            .center_y()
            .help(words.clone())
            .child(
                ProgressCircle::new(share)
                    .size(14.0)
                    .thickness(2.0)
                    .label(words)
                    .build(k),
            )
            .children((!narrow).then(|| small(percent, k))),
    )
}

// What the agent asks

fn question(asking: &Asking, k: &Kit) -> El {
    let card = boxed(k)
        .key("asking")
        .role("group")
        .label("Your turn")
        .px(14.0)
        .py(12.0)
        .gap(8.0)
        .border(1.0, k.c.icon_accent)
        .child(text("Your turn").font(k.ty.small).color(k.c.text_accent));
    match &asking.ask.about {
        About::Permission(step) => {
            let button = |key: &'static str, name: &'static str, variant, yes| {
                Button::new(name)
                    .variant(variant)
                    .control_size(ControlSize::Regular)
                    .on_press(move |s: &mut Studio| s.allow(yes))
                    .build(k)
                    .key(key)
            };
            card.child(
                text("The agent asks to do this:")
                    .wrap()
                    .font(k.ty.ui)
                    .color(k.c.text_base),
            )
            .child(
                text(says(step))
                    .wrap()
                    .wrap_anywhere()
                    .selectable(true)
                    .font(mono(k))
                    .color(k.c.text_base),
            )
            .child(
                row()
                    .gap(8.0)
                    .child(button(
                        "refuse",
                        "Don't allow",
                        ButtonVariant::Outline,
                        false,
                    ))
                    .child(button("allow", "Allow once", ButtonVariant::Contrast, true)),
            )
        }
        About::Questions(questions) => match questions.get(asking.answers.len()) {
            Some(question) => options(card, asking, question, questions.len(), k),
            None => card,
        },
    }
}

fn options(card: El, asking: &Asking, question: &Question, count: usize, k: &Kit) -> El {
    let number = asking.answers.len() + 1;
    let several = question.several;
    let options = question.options.iter().map(|(name, meaning)| {
        let ticked = asking.ticked.contains(name);
        let answer = name.clone();
        let line = k
            .interactive(row())
            .key(format!("option-{name}"))
            .role(if several { "checkbox" } else { "button" })
            .label(name.clone())
            .w_full()
            .px(10.0)
            .py(7.0)
            .gap(8.0)
            .radius(10.0)
            .border(1.0, k.c.border_base)
            .center_y()
            .on_press(move |s: &mut Studio| {
                if !several {
                    return s.answer(answer.clone());
                }
                if let Some(asking) = &mut s.chat.asking
                    && !asking.ticked.remove(&answer)
                {
                    asking.ticked.insert(answer.clone());
                }
            })
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text(name).wrap().font(k.ty.ui_compact).color(k.c.text_base))
                    .children((!meaning.is_empty()).then(|| small(meaning.as_str(), k).wrap())),
            )
            .children(ticked.then(|| icon(&icons::CHECK, 14.0).color(k.c.icon_accent)));
        match several {
            true => line.checked(ticked),
            false => line,
        }
    });
    let done = several.then(|| {
        Button::new("Done")
            .variant(ButtonVariant::Contrast)
            .control_size(ControlSize::Regular)
            .disabled(asking.ticked.is_empty())
            .on_press(|s: &mut Studio| {
                let ticked = s.chat.asking.iter().flat_map(|a| a.ticked.iter().cloned());
                let ticked: Vec<_> = ticked.collect();
                s.answer(ticked.join(", "));
            })
            .build(k)
            .key("done")
    });
    card.child(
        text(question.question.clone())
            .wrap()
            .font(k.ty.ui)
            .color(k.c.text_base),
    )
    .children((count > 1).then(|| small(format!("Question {number} of {count}"), k)))
    .children(options)
    .children(done)
}
