//! The Creative DNA composer uses one-shot approvals, even in a trusted project.
use emotion_agent::{Agent, Missing, Writing};
use rune::{El, PopupItem, PopupMenu, ScrollSpec, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, MarkdownStyle, TextArea};

use super::brand::accent;
use super::page::{heading, muted, small, tile};
use crate::chat::Found;
use crate::dna::Tab;
use crate::dna_chat::GOALS;
use crate::studio::Studio;

pub fn view(s: &Studio, width: f32, k: &Kit) -> El {
    let chat = &s.dna_chat;
    let mut body = col().w_full().gap(10.);
    if !chat.history.is_empty() || chat.job.is_some() {
        body = body.child(transcript(s, k));
    } else {
        body = body
            .child(heading("What should your videos feel like?", k))
            .child(muted(
                "Describe a style or choose a starting point. You can review the full message before sending.",
                k,
            ));
    }
    if chat.history.is_empty() && chat.approval.is_none() && chat.job.is_none() {
        let mut examples = row().w_full().gap(6.);
        for (i, goal, prompt) in [
            (
                0,
                GOALS[0],
                "Suggest three concrete editing rules for this style. Ask about my audience and format first.",
            ),
            (
                1,
                GOALS[1],
                "Check my rules for conflicts. Explain which rules would apply and why.",
            ),
            (
                3,
                GOALS[3],
                "Propose a variant for a new audience. Ask which audience and what should stay the same.",
            ),
        ] {
            examples = examples.child(
                button(goal)
                    .disabled(!chat.composer.text.is_empty())
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.dna_chat.goal = Some(goal);
                        s.dna_chat.composer = rune::TextEdit::new(prompt);
                        tx.focus("dna-message", false)
                    })
                    .build(k)
                    .key(format!("dna-starter-{i}")),
            );
        }
        body = body.child(examples);
    }
    if !chat.message.is_empty() {
        body = body
            .children(
                chat.failed_charge
                    .as_ref()
                    .map(|c| muted(c.label(), k).key("writing-failed-charge")),
            )
            .child(
                muted(&chat.message, k)
                    .role("status")
                    .key("dna-chat-status"),
            );
    }
    if let Some(job) = &chat.job {
        return body.child(
            row()
                .w_full()
                .center_y()
                .gap(6.)
                .child(
                    muted(format!("{} is working…", job.request.agent.name()), k)
                        .grow(1.)
                        .min_w(0.),
                )
                .child(
                    button("Stop")
                        .on_press(|s: &mut Studio| s.dna_chat.stop())
                        .build(k)
                        .key("dna-stop"),
                ),
        );
    }
    if let Some(send) = &chat.approval {
        let ready = s.chat.found(send.agent);
        let notice = s.writing_notice(send.model.as_deref());
        let note = match ready {
            Some(Found::Ready(_)) if send.agent == Agent::Emotion => notice.as_str(),
            Some(Found::Looking) => "Checking agent…",
            Some(Found::Ready(_)) => {
                "The agent may send this text to its service and use your allowance. No media files or editor tools are attached."
            }
            Some(Found::Missing(Missing::NotInstalled)) => {
                "Install the CLI or choose another agent. Your message is kept."
            }
            Some(Found::Missing(Missing::SignedOut)) => "Sign in to this agent, then review again.",
            _ => "Agent unavailable. Check Settings → Chat agents.",
        };
        let model = s.approved_model(&chat.choice, send.model.as_deref());
        let name = send.agent.name();
        let mut panel = tile(k)
            .w_full()
            .padding(12.)
            .gap(8.)
            .child(heading("Review message", k))
            .child(muted(format!("{name} · {model}"), k))
            .child(message(&send.question, k))
            .child(muted(note, k).key("writing-notice"))
            .children(
                (send.agent == Agent::Emotion)
                    .then(|| crate::ui::dna_chat::availability(s, k))
                    .flatten(),
            )
            .child(
                button(if chat.details {
                    "Hide context"
                } else {
                    "What will be sent"
                })
                .on_press(|s: &mut Studio| s.dna_chat.details = !s.dna_chat.details)
                .build(k)
                .key("dna-context-preview"),
            );
        if chat.details {
            panel = panel.child(
                col()
                    .key("dna-prompt")
                    .w_full()
                    .max_h(220.)
                    .scroll(ScrollSpec::default())
                    .child(message(&send.prompt, k)),
            );
        }
        return body.child(
            panel.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.)
                    .child(
                        button("Back")
                            .on_press(|s: &mut Studio, tx: &mut Tx| {
                                s.dna_chat.stop();
                                tx.focus("dna-message", false);
                            })
                            .build(k)
                            .key("dna-back"),
                    )
                    .child(
                        accent(button("Allow once"), k)
                            .disabled(!matches!(ready, Some(Found::Ready(_))))
                            .on_press(Studio::send_dna_message)
                            .build(k)
                            .key("dna-allow"),
                    ),
            ),
        );
    }

    let group = s
        .dna
        .selected
        .as_ref()
        .and_then(|id| s.dna.current.as_ref()?.groups.iter().find(|g| &g.id == id));
    let scope = group.map_or("All groups", |g| &g.name);
    let refs = if chat.sources.is_empty() {
        "@ Sources".into()
    } else {
        format!("@ {}", chat.sources.len())
    };
    let goal = chat
        .goal
        .map_or("# Goal".into(), |goal| format!("# {goal}"));
    let actions = row()
        .w_full()
        .center_y()
        .gap(6.)
        .child(
            chooser(scope, k)
                .help("Limit the agent to one group")
                .key("dna-scope")
                .on_press(groups),
        )
        .child(
            button(refs)
                .on_press(references)
                .build(k)
                .key("dna-refs")
                .help("Choose reference observations"),
        )
        .child(
            chooser(&goal, k)
                .help("Choose a goal for this message")
                .key("dna-goal")
                .on_press(goals),
        );
    body = body.child(actions.key("dna-actions"));
    if !chat.sources.is_empty() {
        body = body.child(muted(
            format!(
                "Selected observations to share as text · {}",
                chat.sources.len()
            ),
            k,
        ));
    }
    let agent = chat.choice.agent;
    if agent == Agent::Emotion {
        body = body.children(crate::ui::dna_chat::availability(s, k));
    }
    if !Writing::available(agent) {
        body=body.child(muted(
            "Antigravity has no tool-free mode. Choose Emotion, Claude or Codex here. Your Editor selection will stay the same.",
            k,
        ));
    }
    let model = match s.chat.found(agent) {
        Some(Found::Ready(ready)) => chat
            .choice
            .model(ready)
            .map(|m| m.name.as_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("Default model"),
        Some(Found::Looking) => "Checking…",
        _ => chat.choice.saved_model().unwrap_or("Default model"),
    };
    let input = TextArea::new(&chat.composer)
        .width(None)
        .plain()
        .auto_grow(2, 5)
        .label("Creative DNA message")
        .placeholder("Ask about this DNA…")
        .on_key_preview(|s: &mut Studio, event, tx| {
            let input = &s.dna_chat.composer;
            if input.is_composing()
                || input.text.get(..input.focus).is_none_or(|prefix| {
                    !prefix.is_empty() && !prefix.ends_with(char::is_whitespace)
                })
            {
                return false;
            }
            match &event.key {
                rune::Key::Text(sign) if sign == "@" => references(s, tx),
                rune::Key::Text(sign) if sign == "#" => goals(s, tx),
                _ => return false,
            }
            true
        })
        .on_edit(|s: &mut Studio| &mut s.dna_chat.composer)
        .on_submit(|s: &mut Studio, _: &mut Tx| s.review_dna_message())
        .build(k)
        .key("dna-message");
    let review = accent(
        button(if width < 400. {
            "Review"
        } else {
            "Review message"
        }),
        k,
    )
    .disabled(chat.blocked() || chat.composer.text.trim().is_empty() || !Writing::available(agent))
    .on_press(Studio::review_dna_message)
    .build(k)
    .key("dna-send");
    let choices = row()
        .w_full()
        .center_y()
        .gap(5.)
        .child(
            chooser(agent.name(), k)
                .help("Choose agent")
                .key("dna-agent")
                .on_press(agents),
        )
        .child(
            chooser(model, k)
                .help("Choose model. Discovery may contact this provider.")
                .key("dna-model")
                .on_press(models),
        )
        .child(review);
    body = body.child(
        tile(k)
            .key("dna-composer")
            .w_full()
            .padding(8.)
            .gap(8.)
            .child(input.fill(k.c.page).radius(6.))
            .child(choices),
    );
    if !chat.history.is_empty() {
        let mut options = row().w_full().gap(6.).center_y();
        if chat.clear_confirm {
            options = options
                .child(
                    button("Keep history")
                        .on_press(|s: &mut Studio| s.dna_chat.clear_confirm = false)
                        .build(k)
                        .key("dna-history-cancel"),
                )
                .child(
                    button("Delete chat history")
                        .on_press(Studio::clear_dna_history)
                        .build(k)
                        .key("dna-history-delete"),
                );
        } else {
            options = options
                .child(
                    button(if chat.fresh {
                        "Include recent chat"
                    } else {
                        "Omit recent chat"
                    })
                    .on_press(|s: &mut Studio| s.dna_chat.fresh = !s.dna_chat.fresh)
                    .build(k)
                    .key("dna-history-toggle"),
                )
                .child(
                    button("Clear history")
                        .on_press(|s: &mut Studio| s.dna_chat.clear_confirm = true)
                        .build(k)
                        .key("dna-history-clear"),
                );
        }
        body = body.child(options).child(
            small(
                "The last 40 messages and replies are kept locally for this DNA.",
                k,
            )
            .wrap(),
        );
    }
    body
}

fn button(name: impl Into<String>) -> Button {
    Button::new(name.into()).variant(ButtonVariant::Outline)
}

fn chooser(name: &str, k: &Kit) -> El {
    let label = name.to_string();
    button(name)
        .variant(ButtonVariant::Ghost)
        .label_with(move |font, color| {
            text(label)
                .font(font)
                .color(color)
                .min_w(0.)
                .shrink()
                .truncate_middle()
        })
        .build(k)
        .min_w(36.)
        .shrink()
}

fn message(content: &str, k: &Kit) -> El {
    text(content.to_string())
        .font(k.ty.ui_compact)
        .color(k.c.text_base)
        .wrap()
        .selectable(true)
}

fn transcript(s: &Studio, k: &Kit) -> El {
    let chat = &s.dna_chat;
    let start = if chat.expanded {
        0
    } else {
        chat.history.len().saturating_sub(5)
    };
    let mut list = col()
        .w_full()
        .key("dna-transcript")
        .label("Creative DNA conversation")
        .role("log")
        .gap(14.)
        .max_h(if chat.expanded { 350. } else { 200. })
        .scroll(ScrollSpec { stick_bottom: true });
    if chat.history.len() > 5 {
        list = list.child(
            button(if chat.expanded {
                "Show fewer"
            } else {
                "Show older messages"
            })
            .on_press(|s: &mut Studio| s.dna_chat.expanded = !s.dna_chat.expanded)
            .build(k)
            .key("dna-expand-history"),
        );
    }
    let style = MarkdownStyle::from_kit(k);
    for (index, item) in chat.history.iter().enumerate().skip(start) {
        let mut block = col()
            .w_full()
            .gap(6.)
            .key(format!("dna-exchange-{index}"))
            .child(
                col()
                    .w_full()
                    .padding(10.)
                    .radius(10.)
                    .fill(k.c.pressed)
                    .child(message(&item.question, k)),
            )
            .child(super::reply::signed(
                s,
                format!("dna-{index}"),
                item.agent.name(),
                item.answer(),
                &style,
                k,
            ));
        if let Some(charge) = &item.charge {
            block = block.child(muted(charge.label(), k).key(format!("dna-cost-{index}")));
        }
        for (j, variant) in item.variants.iter().enumerate() {
            let label = if *variant {
                format!("Review variant {}", j + 1)
            } else {
                format!("Review changes {}", j + 1)
            };
            let stale = s
                .dna
                .current
                .as_ref()
                .is_none_or(|profile| !item.current(profile));
            block = block.child(
                button(if stale { "Draft changed".into() } else { label })
                    .disabled(chat.blocked() || stale)
                    .on_press(move |s: &mut Studio| {
                        if s.dna.proposal.is_some() {
                            s.dna.tab = Tab::Review;
                        } else {
                            s.recover_dna_change(index, j);
                        }
                    })
                    .build(k)
                    .key(format!("dna-reopen-{index}-{j}")),
            );
        }
        list = list.child(block);
    }
    if let Some(job) = &chat.job {
        list = list
            .child(message(&job.request.question, k))
            .child(message(job.progress(), k));
    }
    list
}

fn agents(s: &mut Studio, tx: &mut Tx) {
    s.chat.emotion.requested = true;
    let menu = PopupMenu::new().items(Agent::ALL.map(|agent| {
        let label = if Writing::available(agent) {
            agent.name()
        } else {
            "Antigravity (requires tools)"
        };
        PopupItem::new(agent.id(), label)
            .checked(s.dna_chat.choice.agent == agent)
            .enabled(Writing::available(agent))
    }));
    tx.popup_menu(menu, "dna-agent", |s: &mut Studio, picked, _| {
        if let Some(agent) = Agent::ALL.into_iter().find(|a| Some(a.id()) == picked) {
            s.dna_chat.set_agent(agent);
        }
    });
}

fn models(s: &mut Studio, tx: &mut Tx) {
    let agent = s.dna_chat.choice.agent;
    if agent == Agent::Emotion {
        return crate::ui::dna_chat::emotion_models(s, tx, true);
    }
    if !Writing::available(agent) {
        return;
    }
    let Some(Found::Ready(ready)) = s.chat.found(agent) else {
        s.chat.look_again(agent);
        s.dna_chat.message = "Checking models. Open the model menu again after the check.".into();
        return;
    };
    let choice = &s.dna_chat.choice;
    let menu = PopupMenu::new().items(ready.models.iter().enumerate().map(|(i, m)| {
        let name = if m.name.is_empty() {
            "Default model"
        } else {
            &m.name
        };
        PopupItem::new(i.to_string(), name).checked(choice.model(ready) == Some(m))
    }));
    s.dna_chat.message.clear();
    tx.popup_menu(menu, "dna-model", move |s: &mut Studio, picked, _| {
        if s.dna_chat.choice.agent == agent
            && let Some(Found::Ready(r)) = s.chat.found(agent)
            && let Some(index) = picked.and_then(|i| i.parse::<usize>().ok())
            && let Some(model) = r.models.get(index)
        {
            s.dna_chat.choice.set_model(model.id.clone());
        }
    });
}

fn groups(s: &mut Studio, tx: &mut Tx) {
    let Some(p) = &s.dna.current else { return };
    let menu = PopupMenu::new()
        .item(PopupItem::new("all", "All groups").checked(s.dna.selected.is_none()))
        .items(p.groups.iter().enumerate().map(|(i, g)| {
            PopupItem::new(i.to_string(), &g.name).checked(s.dna.selected.as_ref() == Some(&g.id))
        }));
    tx.popup_menu(menu, "dna-scope", |s: &mut Studio, picked, _| {
        if let Some(key) = picked {
            s.dna.selected = key
                .parse::<usize>()
                .ok()
                .and_then(|i| s.dna.current.as_ref()?.groups.get(i))
                .map(|g| g.id.clone());
        }
    });
}

fn references(s: &mut Studio, tx: &mut Tx) {
    let menu = PopupMenu::new()
        .item(PopupItem::new("open", "Choose observations in Sources…"))
        .item(
            PopupItem::new("all", "Attach selected observations")
                .enabled(!s.dna.sources.is_empty()),
        )
        .item(PopupItem::new("clear", "Clear selection"))
        .items(s.dna.sources.iter().enumerate().map(|(i, source)| {
            PopupItem::new(i.to_string(), source.chars().take(72).collect::<String>())
                .checked(s.dna_chat.sources.contains(source))
        }));
    tx.popup_menu(menu, "dna-refs", |s: &mut Studio, picked, tx| {
        if picked != Some("open") {
            tx.focus("dna-message", false);
        }
        if picked == Some("all") {
            s.dna_chat.sources = s.dna.sources.clone();
        }
        if picked == Some("open") {
            s.dna.tab = Tab::References;
        }
        if picked == Some("clear") {
            s.dna_chat.sources.clear();
        }
        if let Some(source) = picked
            .and_then(|i| i.parse::<usize>().ok())
            .and_then(|i| s.dna.sources.get(i))
        {
            let refs = &mut s.dna_chat.sources;
            if refs.contains(source) {
                refs.retain(|r| r != source);
            } else {
                refs.push(source.clone());
            }
        }
    });
}

fn goals(s: &mut Studio, tx: &mut Tx) {
    let menu = PopupMenu::new()
        .item(PopupItem::new("auto", "Auto").checked(s.dna_chat.goal.is_none()))
        .items(
            GOALS
                .iter()
                .map(|&goal| PopupItem::new(goal, goal).checked(s.dna_chat.goal == Some(goal))),
        );
    tx.popup_menu(menu, "dna-goal", |s: &mut Studio, picked, tx| {
        tx.focus("dna-message", false);
        if let Some(key) = picked {
            s.dna_chat.goal = GOALS.iter().copied().find(|goal| *goal == key);
        }
    });
}

pub(crate) fn availability(s: &Studio, k: &Kit) -> Option<El> {
    let words = match s.chat.found(Agent::Emotion) {
        Some(Found::Missing(Missing::Broken(w))) => w.as_str(),
        Some(Found::Ready(_)) => return None,
        _ => return Some(muted("Checking Emotion…", k)),
    };
    Some(
        col().gap(6.).w_full().child(muted(words, k)).child(
            button(s.chat.emotion.button)
                .on_press(Studio::emotion_action)
                .build(k)
                .key("writing-action"),
        ),
    )
}

pub(crate) fn emotion_models(s: &mut Studio, tx: &mut Tx, dna: bool) {
    s.chat.emotion.requested = true;
    let Some(Found::Ready(ready)) = s.chat.found(Agent::Emotion) else {
        return;
    };
    let choice = if dna {
        &s.dna_chat.choice
    } else {
        &s.brand.chat.choice
    };
    let mut options = vec![];
    let mut items = vec![];
    for model in &ready.models {
        let ceiling = s
            .chat
            .emotion
            .models
            .as_ref()
            .and_then(|l| l.models.iter().find(|m| Some(&m.id) == model.id.as_ref()))
            .map(|m| crate::account::cloud::credits(m.ceiling_credits))
            .unwrap_or_default();
        for effort in std::iter::once(None).chain(model.efforts.iter().cloned().map(Some)) {
            let label = format!(
                "{} · {} · Up to {ceiling} credits",
                model.name,
                effort.as_deref().unwrap_or("Default")
            );
            items.push(PopupItem::new(options.len().to_string(), label).checked(
                choice.model(ready) == Some(model) && choice.effort(model) == effort.as_deref(),
            ));
            options.push((model.id.clone(), effort));
        }
    }
    tx.popup_menu(
        PopupMenu::new().items(items),
        if dna { "dna-model" } else { "brand-model" },
        move |s: &mut Studio, picked, _| {
            let choice = if dna {
                &mut s.dna_chat.choice
            } else {
                &mut s.brand.chat.choice
            };
            if choice.agent == Agent::Emotion
                && let Some((model, effort)) = picked
                    .and_then(|x| x.parse::<usize>().ok())
                    .and_then(|i| options.get(i))
            {
                choice.set_model(model.clone());
                choice.set_effort(effort.clone());
            }
        },
    );
}
