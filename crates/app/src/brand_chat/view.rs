use super::changes::Change;
use super::{Plan, Request};
use crate::chat::Found;
use crate::studio::Studio;
use crate::ui::brand::accent;
use crate::ui::icons;
use crate::ui::page::{heading, muted, small, tile};
use emotion_agent::{Agent, Writing};
use emotion_library::brand::Item;
use rune::{Color, El, PopupItem, PopupMenu, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, MarkdownStyle, TextArea};

pub fn panel(s: &Studio, width: f32, k: &Kit) -> El {
    let chat = &s.brand.chat;
    let state = match (&chat.job, &chat.approval, &chat.proposal) {
        (Some(_), _, _) => "brand-running",
        (_, Some(_), _) => "brand-approval",
        (_, _, Some(_)) => "brand-proposal",
        _ => "brand-compose",
    };
    let mut body = col().key(state).w_full().gap(14.).child(heading(
        if chat.editor {
            "Chat about this edit"
        } else {
            "Chat about this kit"
        },
        k,
    ));
    if !chat.history.is_empty() {
        let mut transcript = col()
            .w_full()
            .key("brand-transcript")
            .gap(8.)
            .max_h(200.)
            .scroll(ScrollSpec { stick_bottom: true });
        let style = MarkdownStyle::from_kit(k);
        for (index, item) in chat.history.iter().enumerate() {
            transcript = transcript
                .child(
                    col()
                        .w_full()
                        .padding(8.)
                        .radius(8.)
                        .fill(k.c.pressed)
                        .child(message(&item.question, k)),
                )
                .child(crate::ui::reply::signed(
                    s,
                    format!("brand-{index}"),
                    item.agent.name(),
                    &item.answer,
                    &style,
                    k,
                ));
            if let Some(charge) = &item.charge {
                transcript =
                    transcript.child(muted(charge.label(), k).key(format!("brand-cost-{index}")));
            }
        }
        body = body.child(transcript);
    } else {
        let hint = if chat.editor {
            "Ask to apply or check selected styles. Confirm the target in Studio."
        } else {
            "Ask to add, edit or remove items. You choose which changes to save."
        };
        body = body.child(muted(hint, k));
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
                    .key("brand-chat-status"),
            )
    }
    if let Some(job) = &chat.job {
        return body
            .child(muted(
                format!("{} is working…", job.request.agent.name()),
                k,
            ))
            .child(
                button("Stop")
                    .on_press(|s: &mut Studio| s.brand.chat.stop())
                    .build(k)
                    .key("brand-stop"),
            );
    }
    if let Some(r) = &chat.approval {
        let ready = s.chat.found(r.agent);
        let notice = s.writing_notice(r.model.as_deref());
        let note = match ready {
            Some(Found::Ready(_)) if r.agent == Agent::Emotion => notice.as_str(),
            Some(Found::Looking) => "Checking agent…",
            Some(Found::Ready(_)) => {
                "Your CLI may send this text to its service and use your account allowance. No media or editor tools are attached."
            }
            _ => "Agent unavailable. Check Settings → Chat agents. Your message is kept.",
        };
        return body
            .child(heading("What will be sent", k))
            .child(muted(
                format!(
                    "{} / {}",
                    r.agent.name(),
                    s.approved_model(&chat.choice, r.model.as_deref())
                ),
                k,
            ))
            .child(
                col()
                    .w_full()
                    .max_h(if r.agent == Agent::Emotion {
                        140.
                    } else {
                        220.
                    })
                    .scroll(ScrollSpec::default())
                    .key("brand-prompt")
                    .child(message(&r.prompt, k)),
            )
            .child(muted(note, k).key("writing-notice"))
            .children(
                (r.agent == Agent::Emotion)
                    .then(|| crate::ui::dna_chat::availability(s, k))
                    .flatten(),
            )
            .child(
                row()
                    .gap(8.)
                    .child(
                        button("Back")
                            .on_press(|s: &mut Studio, tx: &mut Tx| {
                                s.brand.chat.stop();
                                tx.focus("brand-message", false);
                            })
                            .build(k)
                            .key("brand-chat-back"),
                    )
                    .child(
                        accent(button("Allow once"), k)
                            .disabled(!matches!(ready, Some(Found::Ready(_))))
                            .on_press(Studio::send_brand_message)
                            .build(k)
                            .key("brand-allow"),
                    ),
            );
    }
    if let Some((r, p)) = &chat.proposal {
        return body.child(review(r, p, k));
    }
    let refs = if chat.refs.is_empty() {
        "@ All items".into()
    } else {
        format!(
            "@ {} {}",
            chat.refs.len(),
            if chat.refs.len() == 1 {
                "item"
            } else {
                "items"
            }
        )
    };
    let goal = chat
        .goal
        .map_or("# Goal".into(), |goal| format!("# {goal}"));
    let mut tools = row()
        .w_full()
        .center_y()
        .gap(6.)
        .child(chooser(&refs, k).key("brand-refs").on_press(references))
        .child(chooser(&goal, k).key("brand-goal").on_press(goals));
    if !chat.editor {
        tools = tools.child(
            chooser("/ Commands", k)
                .key("brand-commands")
                .on_press(commands)
                .disabled(!chat.composer.text.trim().is_empty())
                .help("Choose a local action in an empty message"),
        );
    }
    let agent = chat.choice.agent;
    if agent == Agent::Emotion {
        body = body.children(crate::ui::dna_chat::availability(s, k));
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
        .auto_grow(3, 6)
        .label("Brand message")
        .placeholder(if chat.editor {
            "Check my captions and keep their positions…"
        } else {
            "Create a caption style for vertical videos…"
        })
        .on_key_preview(|s: &mut Studio, event, tx| {
            let input = &s.brand.chat.composer;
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
        .on_edit(|s: &mut Studio| &mut s.brand.chat.composer)
        .on_submit(|s: &mut Studio, _: &mut Tx| s.review_brand_message())
        .build(k)
        .key("brand-message");
    let local = chat.composer.text.trim().starts_with('/');
    let review = accent(
        button(if local {
            "Open action"
        } else if width < 360. {
            "Review"
        } else {
            "Review message"
        }),
        k,
    )
    .disabled(chat.composer.text.trim().is_empty() || (!local && !Writing::available(agent)))
    .on_press(Studio::review_brand_message)
    .build(k)
    .key("brand-send");
    let choices = row()
        .w_full()
        .center_y()
        .gap(5.)
        .child(
            chooser(agent.name(), k)
                .help("Choose agent")
                .key("brand-agent")
                .on_press(agents),
        )
        .child(
            chooser(model, k)
                .help("Choose model. Discovery may contact this provider.")
                .key("brand-model")
                .on_press(models),
        )
        .child(el().grow(1.))
        .child(review);
    body = body.child(
        tile(k)
            .key("brand-composer")
            .w_full()
            .padding(10.)
            .gap(10.)
            .child(tools)
            .child(input)
            .child(choices),
    );
    let mut context = col()
        .w(202.)
        .padding(14.)
        .radius(12.)
        .fill(k.c.page)
        .gap(12.)
        .child(heading("Chat context", k));
    if let Some(kit) = &s.brand.kit {
        let mut items = col()
            .w_full()
            .gap(10.)
            .max_h(176.)
            .key("brand-chat-context")
            .scroll(ScrollSpec::default());
        let mut count = 0;
        for item in kit.items.iter().filter(|item| {
            (!chat.editor || !s.brand.excluded.contains(&item.id))
                && (chat.refs.is_empty() || chat.refs.contains(&item.id))
        }) {
            count += 1;
            let mark = if let Ok(rgb) = u32::from_str_radix(item.color.trim_start_matches('#'), 16)
            {
                el().size(18., 18.).radius(4.).fill(Color::srgb(rgb))
            } else {
                rune::icon(
                    if item.logo.is_empty() {
                        &icons::TEXT
                    } else {
                        &icons::MEDIA
                    },
                    18.,
                )
                .color(k.c.icon_muted)
            };
            items = items.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.)
                    .child(mark)
                    .child(message(&item.name, k).min_w(0.).grow(1.)),
            );
        }
        if count == 0 {
            context = context.child(muted(
                "No items yet. Describe your brand to start a draft.",
                k,
            ))
        } else {
            context = context
                .child(items)
                .child(muted("Use @ to change which items are included.", k))
        }
    }
    if !chat.history.is_empty() {
        context = context.child(
            button(if chat.fresh {
                "Include recent chat"
            } else {
                "Omit recent chat"
            })
            .on_press(|s: &mut Studio| s.brand.chat.fresh = !s.brand.chat.fresh)
            .build(k)
            .key("brand-omit-history"),
        );
    }
    context = context.child(
        small(
            "Text only. Review the message before sharing it with your agent.",
            k,
        )
        .wrap(),
    );
    row()
        .w_full()
        .items_start()
        .gap(20.)
        .child(col().min_w(0.).grow(1.).child(body))
        .child(context)
}

fn commands(_: &mut Studio, tx: &mut Tx) {
    let options = [
        ("/new", "New kit"),
        ("/list", "Open library"),
        ("/publish", "Save version"),
        ("/history", "Version history"),
        ("/variant", "New variant"),
        ("/sync", "Review updates"),
        ("/copy", "Make a copy"),
        ("/sources", "Sample colors"),
        ("/share", "Share kit"),
        ("/trash", "Trash"),
        ("/delete", "Delete kit"),
    ];
    let menu = PopupMenu::new()
        .items(options.map(|(cmd, name)| PopupItem::new(cmd, format!("{name}    {cmd}"))));
    tx.popup_menu(menu, "brand-commands", |s: &mut Studio, picked, tx| {
        tx.focus("brand-message", false);
        if let Some(cmd) = picked
            && s.brand.chat.composer.text.trim().is_empty()
        {
            s.brand.chat.composer = rune::TextEdit::new(cmd.to_owned());
        }
    });
}

fn button(name: impl Into<String>) -> Button {
    Button::new(name.into())
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Large)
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

fn agents(s: &mut Studio, tx: &mut Tx) {
    s.chat.emotion.requested = true;
    let menu = PopupMenu::new().items(Agent::ALL.map(|agent| {
        let label = if Writing::available(agent) {
            agent.name()
        } else {
            "Antigravity (requires tools)"
        };
        PopupItem::new(agent.id(), label)
            .checked(s.brand.chat.choice.agent == agent)
            .enabled(Writing::available(agent))
    }));
    tx.popup_menu(menu, "brand-agent", |s: &mut Studio, picked, _| {
        if let Some(agent) = Agent::ALL.into_iter().find(|a| Some(a.id()) == picked)
            && Writing::available(agent)
        {
            s.brand.chat.unpicked = false;
            s.brand.chat.choice.agent = agent;
            s.brand.chat.fresh = true;
        }
    });
}

fn models(s: &mut Studio, tx: &mut Tx) {
    let agent = s.brand.chat.choice.agent;
    if agent == Agent::Emotion {
        return crate::ui::dna_chat::emotion_models(s, tx, false);
    }
    if !Writing::available(agent) {
        return;
    }
    let Some(Found::Ready(ready)) = s.chat.found(agent) else {
        s.chat.look_again(agent);
        s.brand.chat.message = "Checking models. Open the model menu again after the check.".into();
        return;
    };
    let choice = &s.brand.chat.choice;
    let menu = PopupMenu::new().items(ready.models.iter().enumerate().map(|(i, m)| {
        let name = if m.name.is_empty() {
            "Default model"
        } else {
            &m.name
        };
        PopupItem::new(i.to_string(), name).checked(choice.model(ready) == Some(m))
    }));
    s.brand.chat.message.clear();
    tx.popup_menu(menu, "brand-model", move |s: &mut Studio, picked, _| {
        if s.brand.chat.choice.agent == agent
            && let Some(Found::Ready(r)) = s.chat.found(agent)
            && let Some(index) = picked.and_then(|i| i.parse::<usize>().ok())
            && let Some(model) = r.models.get(index)
        {
            s.brand.chat.choice.set_model(model.id.clone());
        }
    });
}

fn references(s: &mut Studio, tx: &mut Tx) {
    let Some(kit) = &s.brand.kit else { return };
    let menu = PopupMenu::new()
        .item(PopupItem::new("all", "All items").checked(s.brand.chat.refs.is_empty()))
        .items(
            kit.items
                .iter()
                .enumerate()
                .filter(|(_, item)| !s.brand.editor || !s.brand.excluded.contains(&item.id))
                .map(|(i, item)| {
                    PopupItem::new(i.to_string(), format!("{} / {}", item.group, item.name))
                        .checked(s.brand.chat.refs.contains(&item.id))
                }),
        );
    tx.popup_menu(menu, "brand-refs", |s: &mut Studio, key, tx| {
        tx.focus("brand-message", false);
        let refs = &mut s.brand.chat.refs;
        if key == Some("all") {
            refs.clear();
        }
        if let Some(item) = key
            .and_then(|k| k.parse::<usize>().ok())
            .and_then(|i| s.brand.kit.as_ref()?.items.get(i))
        {
            if refs.contains(&item.id) {
                refs.retain(|id| id != &item.id)
            } else {
                refs.push(item.id.clone())
            }
        }
    });
}

fn goals(s: &mut Studio, tx: &mut Tx) {
    let list = if s.brand.editor {
        ["Apply brand", "Check brand"]
    } else {
        ["Organize kit", "Create styles"]
    };
    let menu = PopupMenu::new()
        .item(PopupItem::new("auto", "Auto").checked(s.brand.chat.goal.is_none()))
        .items(list.map(|g| PopupItem::new(g, g).checked(s.brand.chat.goal == Some(g))));
    tx.popup_menu(menu, "brand-goal", move |s: &mut Studio, key, tx| {
        tx.focus("brand-message", false);
        if let Some(k) = key {
            s.brand.chat.goal = list.into_iter().find(|g| *g == k);
        }
    });
}

pub(crate) fn describe(i: &Item) -> String {
    let mut parts = vec![
        i.group.clone(),
        i.name.clone(),
        i.role.clone(),
        i.color.clone(),
        i.when.clone(),
        i.note.clone(),
        i.term.clone(),
    ];
    if let Some(size) = i.size {
        parts.push(format!("Size {:.2}%", size * 100.))
    }
    if let Some(p) = i.position {
        parts.push(format!("Center {:.1}% / {:.1}%", p[0] * 100., p[1] * 100.))
    }
    if let Some(w) = i.width {
        parts.push(format!("Width {:.2}%", w * 100.))
    }
    if !i.font.is_empty() {
        parts.push(format!(
            "Font / {}",
            i.font.chars().take(8).collect::<String>()
        ))
    }
    if !i.logo.is_empty() {
        parts.push("Logo".into())
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" / ")
}

fn review(r: &Request, plan: &Plan, k: &Kit) -> El {
    let mut body = col()
        .w_full()
        .gap(8.)
        .child(heading("Review suggestions", k));
    let label = match plan {
        Plan::Items(items) => {
            for (idx, d) in items.iter().enumerate() {
                let mut block = col().min_w(0.).grow(1.).gap(5.);
                let mut line = tile(k).w_full().padding(9.);
                let mut fields = row().w_full().center_y().gap(8.);
                if let Change::Item {
                    after: Some(item), ..
                } = &d.change
                    && let Ok(color) = u32::from_str_radix(item.color.trim_start_matches('#'), 16)
                {
                    fields = fields.child(
                        el().size(26., 26.)
                            .radius(6.)
                            .fill(Color::srgb(color))
                            .a11y_hidden(),
                    );
                }
                match &d.change {
                    Change::Tags(tags) => {
                        block = block
                            .child(muted(format!("Tags / {}", r.kit.tags), k))
                            .child(message(&format!("After / {tags}"), k))
                    }
                    Change::Name(name) => {
                        block = block
                            .child(muted(format!("Kit name / {}", r.kit.name), k))
                            .child(message(&format!("After / {name}"), k))
                    }
                    Change::Item { id, after } => {
                        if let Some(i) = r.kit.items.iter().find(|i| &i.id == id) {
                            block = block.child(muted(format!("Before / {}", describe(i)), k));
                        }
                        block = block.child(message(
                            &after.as_ref().map_or("Remove item".into(), |i| {
                                format!("After / {}", describe(i))
                            }),
                            k,
                        ));
                    }
                }
                line = line.child(
                    fields.child(block).child(
                        button(if d.selected { "Exclude" } else { "Include" })
                            .on_press(move |s: &mut Studio| {
                                if let Some((_, Plan::Items(items))) = &mut s.brand.chat.proposal
                                    && let Some(d) = items.get_mut(idx)
                                {
                                    d.selected = !d.selected
                                }
                            })
                            .build(k)
                            .key(format!("brand-change-{idx}")),
                    ),
                );
                if !d.selected {
                    line = line.child(small("Excluded", k));
                }
                body = body.child(line.key(format!("brand-patch-{idx}")));
            }
            "Update draft"
        }
        Plan::Editor(e) => {
            for item in r.kit.items.iter().filter(|i| e.ids.contains(&i.id)) {
                body = body.child(muted(describe(item), k))
            }
            let fields = [
                (e.color, "color"),
                (e.size, "size"),
                (e.position, "text position"),
                (e.logo, "logo"),
                (e.font, "font"),
                (e.term, "protected spelling"),
            ]
            .into_iter()
            .filter_map(|(on, name)| on.then_some(name))
            .collect::<Vec<_>>()
            .join(", ");
            body = body.child(message(
                &format!(
                    "{} / {fields}",
                    if e.check {
                        "Check only"
                    } else {
                        "Preview changes"
                    }
                ),
                k,
            ));
            if e.check { "Run check" } else { "Review edit" }
        }
    };
    body.child(
        row()
            .gap(6.)
            .child(
                button("Discard")
                    .on_press(|s: &mut Studio| {
                        s.brand.chat.proposal = None;
                        s.brand.chat.message.clear()
                    })
                    .build(k)
                    .key("brand-discard"),
            )
            .child(
                accent(button(label), k)
                    .on_press(Studio::use_brand_proposal)
                    .build(k)
                    .key("brand-use-proposal"),
            ),
    )
}
