//! Where messages are typed: the questions of the agent, the messages that wait, the field, and
//! the choice of agent.

use emotion_agent::{About, Agent, Model, Question, Step, StepKind};
use rune::{El, KeyEvent, PopupItem, PopupMenu, ScrollSpec, Tx, col, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, ProgressCircle,
};

use super::chat::{details, mono};
use super::{icons, picks};
use crate::chat::{Asking, Found};
use crate::projects::count;
use crate::studio::Studio;

const FIELD: &str = "composer";
/// Below this the buttons under the field say less, so that the one that sends has room.
const NARROW: f32 = 340.0;
/// The field grows with what is typed up to here, then it scrolls.
/// And the list of what is not sent yet up to here.
const UNSENT: f32 = 180.0;
/// The field without the elements over it.
const FIELD_HEIGHT: f32 = 90.0;

pub fn view(s: &Studio, width: f32, picking: bool, k: &Kit) -> El {
    let queue = s.chat.queue.iter().enumerate().map(|(index, turn)| {
        let message = &turn.message;
        let about = message
            .dna()
            .map(|d| d.name.clone())
            .or_else(|| message.0.iter().find_map(picks::names));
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
    let show_tools = !s.questions_left() && !s.chat.chats.now().steps.is_empty();
    // Keep the field in view even with several queued messages.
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
        .pt(if show_tools { 8. } else { 0. })
        .pb(12.0)
        .gap(8.0)
        .children(unsent.filter(|_| !picking))
        .children(show_tools.then(|| super::chat_tools::belt(s, width, picking, k)))
        .children((!picking && s.speech_choice()).then(|| {
            Button::new("Use Emotion credits…")
                .icon(&icons::SPEAKER)
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Small)
                .on_press(Studio::open_speech)
                .build(k)
                .key("speech-source")
                .w_full()
                .help("Review the voice, text and price before using Emotion credits")
        }))
        .child(field(s, width, picking, k))
}

/// The requests that are gathered to go together.
fn waiting(s: &Studio, k: &Kit) -> Option<El> {
    let requests = &s.chat.chats.now().waiting;
    if requests.is_empty() {
        return None;
    }
    let rows = requests.iter().enumerate().map(|(index, request)| {
        let words = request.words.lines().next().unwrap_or_default();
        held(
            request
                .dna()
                .map(|d| d.name.clone())
                .or_else(|| picks::names(request)),
            words,
            k,
        )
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

fn field(s: &Studio, width: f32, picking: bool, k: &Kit) -> El {
    let narrow = width < NARROW;
    let chat = &s.chat;
    let answers = s.questions_left();
    let steps = &chat.chats.now().steps;
    let tools = !answers && !steps.is_empty();
    let compact_input =
        answers || picking || (narrow && steps.len() > 1 && chat.local.expanded_tools);
    let placeholder = match (answers, chat.is_working()) {
        (true, _) => "Or type your answer",
        (false, true) => "Queue a message for later",
        _ if tools => "Add instructions or context…",
        _ if s.has_agent_tool() => "Tell your agent what to do…",
        _ if !chat.attachments.is_empty() => "Add a comment or instructions…",
        _ if width < 336. => "Message Studio. @ files, # abilities",
        _ => "Message Studio. @ for files, # for abilities",
    };
    let input = rune_kit::TextArea::new(&chat.composer)
        .width(None)
        .plain()
        .auto_grow(2, if compact_input { 2 } else { 5 })
        .label("Chat message")
        .placeholder(placeholder)
        .on_edit(|s: &mut Studio| &mut s.chat.composer)
        .on_submit(|s: &mut Studio, tx: &mut Tx| submit(s, tx))
        .on_key(|s: &mut Studio, event, tx: &mut Tx| key(s, event, tx))
        .build(k)
        .key(FIELD);
    let attach = IconButton::from_el(icon(&icons::PLUS, 16.).color(k.c.text_base))
        .variant(IconButtonVariant::Ghost)
        .side(30.0)
        .help("Add a reference (@)")
        .disabled(chat.is_working() || chat.asking.is_some())
        .on_press(Studio::toggle_references)
        .build(k)
        .key("attach")
        .preserve_focus_on_press(true)
        .label("Add")
        .radius(15.)
        .fill(k.c.text_base.alpha(if k.dark { 0.075 } else { 0.055 }));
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
                .preserve_focus_on_press(true)
                .w_full()
                .h(26.)
                .center_y()
                .pl(10.)
                .child(super::chat_tools::pinned(s, a, i, k))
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
    let dna = (!answers && !picking && !tools)
        .then(|| dna_chip(s, k))
        .flatten();
    // Keep the input and toolbar on a single surface in both themes.
    let fill = if k.dark {
        k.c.bg_base.mix(k.c.text_base, 0.01)
    } else {
        rune::Color::WHITE
    };
    let bar = row()
        .key("under-field")
        .w_full()
        .h(32.)
        .px(if narrow { 6. } else { 8. })
        .gap(if narrow { 2. } else { 5. })
        .center_y()
        .child(attach)
        .child(agent(s, narrow, k))
        .child(model_button(s, narrow, k))
        .child(row().min_w(0.).grow(1.))
        .children(memory(s, narrow, k))
        .child(send(s, k));
    col()
        .key("field")
        .w_full()
        .min_h(FIELD_HEIGHT)
        .shrink()
        .radius(18.)
        .fill(fill)
        .border(1., k.c.text_base.alpha(if k.dark { 0.075 } else { 0.08 }))
        .pb(8.)
        .children(dna)
        .children(about.filter(|_| !picking && !tools))
        .children(attachments.filter(|_| !picking))
        .child(col().w_full().px(6.).shrink().child(input))
        .child(bar)
}

fn dna_chip(s: &Studio, k: &Kit) -> Option<El> {
    let e = &s.dna_editor;
    let label = if e.skip {
        "Skip DNA this time".to_owned()
    } else if let Some(p) = &e.selected {
        let scope = if s.chat.chats.now().dna_draft.is_some() {
            "Once"
        } else {
            "Project"
        };
        format!("{scope} · {} · v{}", p.name, p.revision)
    } else {
        e.unavailable.as_ref()?;
        "DNA unavailable".to_owned()
    };
    Some(
        Button::new(label.clone())
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .icon(&icons::DNA)
            .label_with(move |font, color| {
                text(label)
                    .font(font)
                    .color(color)
                    .min_w(0.)
                    .grow(1.)
                    .truncate_middle()
            })
            .on_press(|s: &mut Studio, t: &mut Tx| {
                s.dna_editor.reviewing = true;
                t.focus("dna-context", false);
            })
            .build(k)
            .key("dna-chip")
            .w_full()
            .help("Review Creative DNA, context and pin"),
    )
}

fn submit(s: &mut Studio, tx: &mut Tx) {
    s.send();
    tx.scroll_to_bottom("messages");
}

/// Keys that are not for the text. Returns whether the key was one.
fn key(s: &mut Studio, event: &KeyEvent, tx: &mut Tx) -> bool {
    // After a message the field is empty and still has the keyboard, and what is to be undone is
    // the agent's work.
    if event.is_command('z') && s.chat.composer.text.is_empty() {
        match event.mods.shift {
            true => s.redo(),
            false => s.undo(),
        }
        return true;
    }
    s.picker_key(event, tx)
}

fn send(s: &Studio, k: &Kit) -> El {
    let chat = &s.chat;
    let answers = s.questions_left();
    let planned = !answers && !chat.chats.now().steps.is_empty();
    let empty = !planned
        && chat.composer.text.trim().is_empty()
        && !s.has_note_text()
        && !s.tool_only_request();
    let missing = !planned && !chat.takes_messages();
    if empty && (chat.is_working() || chat.local.job.is_some()) {
        return IconButton::new(&icons::STOP)
            .variant(IconButtonVariant::Submit)
            .side(32.)
            .help("Stop")
            .on_press(|s: &mut Studio| {
                if s.chat.local.job.is_some() {
                    s.stop_local()
                } else {
                    s.stop_agent()
                }
            })
            .build(k)
            .key("stop")
            .radius(16.);
    }
    let help = if planned {
        if chat.is_working() || chat.local.job.is_some() {
            "Queue for review (Enter)"
        } else {
            "Review changes (Enter)"
        }
    } else if missing {
        "This agent isn't ready yet"
    } else if !answers && !chat.chats.now().waiting.is_empty() {
        "Send all requests (Enter)"
    } else {
        "Send (Enter)"
    };
    let disabled = empty || missing;
    IconButton::new(&icons::SEND)
        .variant(IconButtonVariant::Submit)
        .side(32.)
        .help(help)
        .disabled(disabled)
        .on_press(submit)
        .build(k)
        .label(help)
        .key("send")
        .radius(16.)
}

// The choice

const MODEL: &str = "model";

fn selector(
    key: &'static str,
    label: &str,
    help: &str,
    busy: bool,
    narrow: bool,
    k: &Kit,
    open: fn(&mut Studio, &mut Tx),
) -> El {
    let agent = key == "agent";
    let label = label.to_owned();
    let title = format!("Choose {key} · {label}");

    Button::new(title)
        .variant(ButtonVariant::Ghost)
        .control_size(if narrow {
            ControlSize::Small
        } else {
            ControlSize::Regular
        })
        .label_with(move |font, color| {
            text(label)
                .font(font)
                .color(color)
                .min_w(0.)
                .shrink()
                .truncate_middle()
        })
        .trailing(icon(&icons::SMALL_DOWN, 10.).color(k.c.text_muted))
        .disabled(busy)
        .on_press(open)
        .build(k)
        .key(key)
        .help(
            if busy {
                "Wait for the agent to finish"
            } else {
                help
            }
            .to_owned(),
        )
        .h(28.)
        .px(if narrow { 3. } else { 6. })
        .gap(3.)
        .min_w(if agent { 60. } else { 56. })
        .shrink_by(if agent { 1. } else { 4. })
}

fn agent(s: &Studio, narrow: bool, k: &Kit) -> El {
    selector(
        "agent",
        s.chat.choice.agent.name(),
        "Choose agent",
        s.chat.is_working(),
        narrow,
        k,
        agents,
    )
}

fn model_name(model: &Model) -> &str {
    if model.name.is_empty() {
        model.id.as_deref().unwrap_or("Default model")
    } else {
        &model.name
    }
}

fn model_button(s: &Studio, narrow: bool, k: &Kit) -> El {
    let chat = &s.chat;
    let (model, effort) = chat.model();
    let name = match chat.found(chat.choice.agent) {
        Some(Found::Looking) => "Checking…",
        Some(Found::Missing(_)) => "Model",
        Some(Found::Ready(_)) => model.map_or("Default model", model_name),
        None => chat.choice.saved_model().unwrap_or("Default model"),
    };
    let detail = match effort {
        Some(effort) => format!("{name} · {}", effort_name(effort)),
        None => name.to_owned(),
    };
    let help = if chat.choice.agent == Agent::Emotion {
        format!("Choose an Emotion model · {detail}")
    } else if model.is_some() {
        format!("Choose model · {detail}")
    } else {
        "Check models for this agent. Its CLI may contact the provider.".into()
    };
    let label = if narrow && name == "Default model" {
        "Default"
    } else if narrow {
        name
    } else {
        &detail
    };
    selector(
        MODEL,
        label,
        &help,
        chat.is_working(),
        narrow,
        k,
        open_models,
    )
}

fn agents(s: &mut Studio, tx: &mut Tx) {
    s.chat.emotion.requested = true;
    let choice = &s.chat.choice;
    let menu = PopupMenu::new().items(Agent::ALL.map(|agent| {
        let name = agent.name();
        let title = match s.chat.found(agent) {
            Some(Found::Looking) => format!("{name} (checking…)"),
            Some(Found::Missing(emotion_agent::Missing::NotInstalled)) => {
                format!("{name} (not installed)")
            }
            Some(Found::Missing(emotion_agent::Missing::SignedOut)) => {
                format!("{name} (not signed in)")
            }
            Some(Found::Missing(_)) if agent == Agent::Emotion => {
                format!("Emotion ({})", s.chat.emotion.button)
            }
            Some(Found::Missing(_)) => format!("{name} (not responding)"),
            _ => name.into(),
        };
        PopupItem::new(agent.id(), title).checked(agent == choice.agent)
    }));
    tx.popup_menu(
        menu.separator()
            .item(PopupItem::new("settings", "Agent settings…")),
        "agent",
        |s: &mut Studio, picked, tx| {
            if picked == Some("settings") {
                return s.chat_settings(None, tx);
            }
            tx.focus(FIELD, false);
            if let Some(agent) = Agent::ALL.into_iter().find(|a| Some(a.id()) == picked) {
                s.choose_agent(agent);
            }
        },
    );
}

fn open_models(s: &mut Studio, tx: &mut Tx) {
    let agent = s.chat.choice.agent;
    s.chat.check_selected_agent();
    if matches!(s.chat.found(agent), Some(Found::Looking)) {
        s.chat.pending_models = Some(agent);
        tx.focus(MODEL, false);
    } else {
        models(s, tx);
    }
}

// Show the result of an explicit click once the CLI responds, unless focus moved on.
pub(crate) fn poll_models(s: &mut Studio, tx: &mut Tx) {
    let Some(agent) = s.chat.pending_models else {
        return;
    };
    if !matches!(s.chat.found(agent), Some(Found::Looking)) {
        s.chat.pending_models = None;
        if tx.focused() == Some(MODEL) && agent == s.chat.choice.agent && !s.chat.is_working() {
            models(s, tx);
        }
    }
}

fn models(s: &mut Studio, tx: &mut Tx) {
    let choice = &s.chat.choice;
    let mut menu = PopupMenu::new();
    if let Some(Found::Ready(ready)) = s.chat.found(choice.agent) {
        let now = choice.model(ready);
        for (index, model) in ready.models.iter().enumerate() {
            let title = match (&model.id, model.name.as_str()) {
                (Some(_), _) => model_name(model).to_owned(),
                (None, "") => "Default model".into(),
                (None, name) => format!("Default ({name})"),
            };
            let item = PopupItem::new(format!("model-{index}"), title);
            menu = menu.item(item.checked(now == Some(model)));
        }
    } else {
        let status = match s.chat.missing() {
            Some(emotion_agent::Missing::NotInstalled) => "not installed",
            Some(emotion_agent::Missing::SignedOut) => "not signed in",
            _ => "unavailable",
        };
        menu = menu.item(
            PopupItem::new("status", format!("{} is {status}", choice.agent.name())).enabled(false),
        );
    }
    if let (Some(model), now) = s.chat.model()
        && !model.efforts.is_empty()
    {
        let mut efforts = PopupMenu::new()
            .item(PopupItem::new("effort-default", "Default").checked(now.is_none()));
        for effort in &model.efforts {
            let item = PopupItem::new(format!("effort-{effort}"), effort_name(effort));
            efforts = efforts.item(item.checked(now == Some(effort)));
        }
        menu = menu.submenu("Reasoning effort", efforts);
    }
    tx.popup_menu(
        menu.separator()
            .item(PopupItem::new(
                "refresh",
                if choice.agent == Agent::Emotion && s.chat.missing().is_some() {
                    s.chat.emotion.button
                } else {
                    "Refresh models"
                },
            ))
            .item(PopupItem::new("settings", "Agent settings…")),
        MODEL,
        |s: &mut Studio, picked, tx| {
            if picked == Some("settings") {
                return s.chat_settings(None, tx);
            }
            if picked == Some("refresh") {
                if s.chat.choice.agent == Agent::Emotion {
                    return s.emotion_action(tx);
                }
                s.chat.look_again(s.chat.choice.agent);
                return open_models(s, tx);
            }
            tx.focus(FIELD, false);
            let Some(picked) = picked else { return };
            if let Some(effort) = picked.strip_prefix("effort-") {
                return s.choose_effort((effort != "default").then(|| effort.to_owned()));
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
        },
    );
}

const EFFORTS: [(&str, &str); 6] = [
    ("none", "None"),
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
    ("xhigh", "Extra high"),
    ("max", "Max"),
];

fn effort_name(effort: &str) -> &str {
    let known = EFFORTS.iter().find(|(id, _)| *id == effort);
    known.map_or(effort, |(_, name)| name)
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

pub(super) fn prompt(s: &Studio, asking: &Asking, width: f32, k: &Kit) -> El {
    col()
        .key("compose")
        .w_full()
        .min_h(0.)
        .shrink()
        .gap(8.)
        .px(12.)
        .pb(12.)
        .child(question(s, asking, k))
        .children(s.questions_left().then(|| field(s, width, false, k)))
}

/// A permission must not imply that a whole command is safe just because
/// its first word looks familiar. Keep the original available on request.
fn permission(
    step: &Step,
    agent: Agent,
    project: &std::path::Path,
) -> (String, Option<&'static str>) {
    let mut notice = None;
    let action = match step.kind {
        StepKind::Read | StepKind::Edit => {
            let verb = if step.kind == StepKind::Read {
                "read"
            } else {
                "edit"
            };
            let path = std::path::Path::new(&step.what);
            if (path.is_absolute() && !path.starts_with(project))
                || path
                    .components()
                    .any(|c| c == std::path::Component::ParentDir)
                || path.starts_with("~")
            {
                notice = Some("This file may be outside your project.");
            }
            let file = step.what.rsplit(['/', '\\']).next().unwrap_or_default();
            if file.is_empty() || file.chars().any(char::is_control) {
                format!("{verb} a file")
            } else {
                format!("{verb} “{file}”")
            }
        }
        StepKind::Search => "search files".into(),
        StepKind::Command | StepKind::Other => match (step.kind, step.what.trim()) {
            (StepKind::Command, "studio check") => "check this project",
            (StepKind::Command, "studio cover") => "create a cover image",
            (StepKind::Command, "ls" | "ls -la") => "list files in this folder",
            (StepKind::Other, "WebFetch") => "open a web page",
            (StepKind::Other, "Task" | "Agent") => "ask another AI for help",
            _ => {
                notice = Some("This could change files, share data or use paid services.");
                "run a task on your Mac"
            }
        }
        .into(),
    };
    (format!("Allow {} to {action}?", agent.name()), notice)
}

fn question(s: &Studio, asking: &Asking, k: &Kit) -> El {
    let body = col()
        .key(format!("question-body-{}", asking.answers.len()))
        .w_full()
        .min_h(0.)
        .shrink()
        .gap(6.)
        .scroll(ScrollSpec::default());
    let card = boxed(k)
        .key("asking")
        .role("group")
        .label("Your turn")
        .min_h(0.)
        .max_h(320.)
        .shrink()
        .px(10.)
        .py(8.)
        .gap(8.0)
        .border(1.0, k.c.icon_accent);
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
            let agent = s
                .chat
                .working
                .as_ref()
                .map_or(s.chat.choice.agent, |w| w.agent);
            let folder = s.projects.library().folder(&s.projects.open);
            let (question, notice) = permission(step, agent, &folder);
            let open = asking.show_details;
            let body = body
                .child(
                    text(question)
                        .wrap()
                        .wrap_anywhere()
                        .selectable(true)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .children(notice.map(|words| details(words, k)))
                .children((!step.what.is_empty()).then(|| {
                    row().child(
                        Button::new(if open { "Hide details" } else { "Show details" })
                            .variant(ButtonVariant::Ghost)
                            .control_size(ControlSize::Small)
                            .icon(if open {
                                &icons::SMALL_DOWN
                            } else {
                                &icons::SMALL_RIGHT
                            })
                            .on_press(|s: &mut Studio| {
                                if let Some(asking) = &mut s.chat.asking {
                                    asking.show_details = !asking.show_details;
                                }
                            })
                            .build(k)
                            .key("permission-details")
                            .expanded(open),
                    )
                }))
                .children(open.then(|| details(&step.what, k).font(mono(k))));
            card.child(body).child(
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
            Some(question) => {
                let card = card.child(text("Your turn").font(k.ty.small).color(k.c.text_accent));
                options(card, body, asking, question, questions.len(), k)
            }
            None => card,
        },
    }
}

fn options(card: El, body: El, asking: &Asking, question: &Question, count: usize, k: &Kit) -> El {
    let number = asking.answers.len() + 1;
    let several = question.several;
    let options = question.options.iter().map(|(name, meaning)| {
        let ticked = asking.ticked.contains(name);
        let answer = name.clone();
        let key = format!("option-{name}");
        if several {
            let check = rune_kit::Checkbox::new(ticked)
                .label(name.clone())
                .wrap_anywhere()
                .on_toggle(move |s: &mut Studio| {
                    if let Some(asking) = &mut s.chat.asking
                        && !asking.ticked.remove(&answer)
                    {
                        asking.ticked.insert(answer.clone());
                    }
                });
            let check = if meaning.is_empty() {
                check
            } else {
                check.description(meaning.clone())
            };
            check.build(k).key(key).w_full().padding(6.)
        } else {
            let item = rune_kit::ListRow::new(name.clone())
                .key(key)
                .on_press(move |s: &mut Studio| s.answer(answer.clone()));
            let item = if meaning.is_empty() {
                item
            } else {
                item.description(meaning.clone())
            };
            item.build(k)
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
        body.child(
            text(question.question.clone())
                .wrap()
                .wrap_anywhere()
                .font(k.ty.ui)
                .color(k.c.text_base),
        )
        .children((count > 1).then(|| small(format!("Question {number} of {count}"), k)))
        .children(options),
    )
    .children(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_summaries_keep_commands_and_paths_folded() {
        let ask = |kind, what: &str| {
            let step = Step {
                id: String::new(),
                kind,
                what: what.into(),
            };
            permission(&step, Agent::Claude, std::path::Path::new("/project"))
        };
        let edit = ask(StepKind::Edit, "/project/drafts/notes.txt");
        assert_eq!(edit, ("Allow Claude to edit “notes.txt”?".into(), None));
        for path in ["/project-backup/notes.txt", "../notes.txt", "~/notes.txt"] {
            let (question, warning) = ask(StepKind::Edit, path);
            assert_eq!(question, edit.0);
            assert!(warning.is_some());
        }
        let check = ask(StepKind::Command, "studio check");
        assert_eq!(check, ("Allow Claude to check this project?".into(), None));
        let (question, warning) = ask(StepKind::Command, "studio check && echo example");
        assert_eq!(question, "Allow Claude to run a task on your Mac?");
        assert!(warning.is_some());
        assert_eq!(
            ask(StepKind::Search, "secret.*").0,
            "Allow Claude to search files?"
        );
    }
}
