//! The chat panel owns its picker. It replaces the scrollback temporarily,
//! keeping the actual input, keyboard focus and timeline geometry intact.
mod dna;
pub(super) mod generation;
use super::icons;
use crate::abilities::{Ability, Group};
use crate::chat_picker::{Action, Menu};
use crate::local_tools::Op;
use crate::studio::Studio;
use rune::{El, PopupItem, PopupMenu, ScrollSpec, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

fn small(s: impl Into<String>, k: &Kit) -> El {
    text(s.into()).font(k.ty.small).color(k.c.text_muted)
}
pub(super) fn key(
    label: &str,
    id: &str,
    k: &Kit,
    press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    Button::new(label.to_owned())
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(press)
        .build(k)
        .key(id.to_owned())
}
fn glyph(
    g: &'static rune::Icon,
    id: String,
    help: &'static str,
    k: &Kit,
    press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    IconButton::new(g)
        .variant(IconButtonVariant::Ghost)
        .side(24.)
        .help(help)
        .on_press(press)
        .build(k)
        .key(id)
}
fn action(label: &str, id: &str, k: &Kit, press: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    Button::new(label.to_owned())
        .control_size(ControlSize::Small)
        .on_press(press)
        .build(k)
        .key(id.to_owned())
}
pub fn start(agent: emotion_agent::Agent, k: &Kit) -> El {
    let native = agent == emotion_agent::Agent::Emotion;
    let mut list = col()
        .w_full()
        .grow(1.)
        .min_h(158.)
        .px(14.)
        .gap(4.)
        .center()
        .child(icon(&icons::CHAT, 20.).color(k.c.icon_accent))
        .child(
            text("Edit your video")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            small(
                if native {
                    "Tell Emotion what to change. Chat uses credits."
                } else {
                    "Your agent can edit files and use paid services."
                },
                k,
            )
            .wrap()
            .align(rune::Align::Center)
            .pb(4.),
        );
    for (sign, label) in [
        ('@', "Reference a clip or file"),
        ('#', "Choose an ability"),
        (
            '/',
            if native {
                "View tools"
            } else {
                "Run a workflow"
            },
        ),
    ] {
        list = list.child(
            Button::new(label)
                .variant(ButtonVariant::Outline)
                .leading(
                    text(sign.to_string())
                        .font(k.ty.ui_medium)
                        .color(k.c.icon_accent)
                        .w(16.),
                )
                .label_with(move |font, color| {
                    text(label)
                        .font(font)
                        .color(color)
                        .grow(1.)
                        .min_w(0.)
                        .truncate()
                })
                .on_press(move |s: &mut Studio, t: &mut Tx| s.insert_trigger(sign, t))
                .build(k)
                .key(format!("start-{sign}"))
                .w_full()
                .h(27.),
        )
    }
    list
}
pub(super) fn tool_icon(op: Op) -> &'static rune::Icon {
    match op.group() {
        "Mix" => &icons::SOUND,
        "Edit" => &icons::SPLIT,
        "Review" => &icons::RULES,
        "Service" => &icons::GLOBE,
        _ => &icons::SPARKLE,
    }
}

/// The full list is only needed for reordering and adjusting longer sequences.
pub(super) fn belt(s: &Studio, width: f32, picking: bool, k: &Kit) -> El {
    let steps = &s.chat.chats.now().steps;
    let expanded = !picking && s.chat.local.expanded_tools && steps.len() > 1;
    let mut belt = row().key("tool-belt").w_full().h(28.).center_y().gap(6.);
    let visible = if expanded {
        0
    } else if steps.len() <= 1 {
        steps.len()
    } else {
        // Allow for composer padding and the control that expands the full list.
        (((width - 78.) / 120.) as usize).clamp(1, steps.len())
    };
    for (i, step) in steps.iter().take(visible).enumerate() {
        let label = step.name();
        let name = Button::new(label.clone())
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .icon(tool_icon(step.op))
            .label_with({
                let label = label.clone();
                move |font, color| {
                    text(label)
                        .font(font)
                        .color(color)
                        .min_w(0.)
                        .shrink()
                        .truncate_middle()
                }
            })
            .on_press(move |s: &mut Studio, t: &mut Tx| {
                step_options(s, i, format!("compact-tool-{i}"), t)
            })
            .build(k)
            .key(format!("compact-tool-{i}"))
            .help(format!("{label} · Options and target"))
            .min_w(0.)
            .shrink();
        let remove = glyph(
            &icons::CLOSE,
            format!("remove-tool-{i}"),
            "Remove step",
            k,
            move |s, t| {
                if i < s.chat.chats.now().steps.len() {
                    s.chat.chats.now_mut().steps.remove(i);
                    s.save_chats();
                }
                t.focus("composer", false)
            },
        );
        belt = belt.child(
            row()
                .h(28.)
                .min_w(0.)
                .max_w(220.)
                .shrink()
                .center_y()
                .radius(14.)
                .fill(k.c.text_base.alpha(0.065))
                .border(1., k.c.text_base.alpha(0.08))
                .child(name)
                .child(remove),
        );
    }
    if steps.len() > 1 {
        let title = if expanded {
            Some(format!("{} tools", steps.len()))
        } else {
            (steps.len() > visible).then(|| format!("+{}", steps.len() - visible))
        };
        let help = if expanded {
            "Collapse tools"
        } else {
            "Show all tools and reorder"
        };
        belt = belt.child(
            Button::new(title.unwrap_or_default())
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .trailing(
                    icon(if expanded { &icons::UP } else { &icons::DOWN }, 11.)
                        .color(k.c.text_muted),
                )
                .on_press(move |s: &mut Studio, t: &mut Tx| {
                    s.chat.local.expanded_tools = !expanded;
                    if !expanded {
                        t.scroll_to_bottom("tool-stack");
                    }
                    t.focus("composer", false);
                })
                .build(k)
                .key("tool-overflow")
                .help(help)
                .label(help)
                .h(28.),
        )
    }
    col()
        .key("selected-tools")
        .w_full()
        // Make at least one full row of the scrollable list reachable.
        .min_h(if expanded { 60. } else { 28. })
        .shrink()
        .gap(4.)
        .child(belt)
        .children(expanded.then(|| stack(s, k)))
}
fn ability_icon(a: Ability) -> &'static rune::Icon {
    match a {
        Ability::Voiceover => &icons::SPEAKER,
        Ability::Music => &icons::MUSIC,
        Ability::SoundEffects => &icons::SPARKLE,
        Ability::CleanAudio => &icons::SOUND,
        Ability::Captions => &icons::CAPTIONS,
        Ability::RemoveBackground => &icons::ERASER,
        Ability::Multicam => &icons::SPLIT,
        Ability::Storyboard => &icons::PROJECTS,
        Ability::CreateImage => &icons::MEDIA,
        Ability::CreateVideo => &icons::DEMO,
        Ability::VideoTemplate => &icons::TEMPLATE,
        Ability::Cover => &icons::MEDIA,
        Ability::SocialPost => &icons::PUBLISH,
    }
}

fn picker(s: &Studio, m: Menu, k: &Kit) -> El {
    let title = match m.sign {
        '@' => "References",
        '#' => "Abilities",
        '/' if m.tabs.is_empty() => "Manual tools",
        _ => "Commands",
    };
    let start = m.start;
    let tabs = (!m.tabs.is_empty()).then(|| {
        let mut tabs = rune_kit::SegmentedControl::new(m.tabs, Some(m.tab))
            .key("chat-filters")
            .label(title)
            .width(None)
            .on_pick(|s: &mut Studio, i, tx| {
                s.chat.local.page = 0;
                s.chat.local.filter = i;
                s.chat.marked = 0;
                tx.scroll_to("chat-options", 0., 0.);
                tx.focus("composer", false)
            });
        for i in 0..m.tabs.len() {
            tabs = tabs.segment_key(i, format!("filter-{i}"));
        }
        // Fit the command tabs in the narrowest chat panel.
        let mut compact = k.clone();
        compact.segments_fit_labels = true;
        compact.metrics.segmented = Some(rune_kit::SegmentedMetrics {
            height: 24.,
            padding_x: 3.,
            ..k.metrics
                .segmented
                .unwrap_or_else(|| rune_kit::SegmentedMetrics::kit(k))
        });
        tabs.build(&compact)
    });
    let total = m.rows.len();
    let marked = s.chat.marked.min(total.saturating_sub(1));
    let mut group = None;
    let mut list = Vec::with_capacity(total + 2);
    for (i, item) in m.rows.into_iter().enumerate() {
        let selected = i == marked;
        let ico = match &item.action {
            Action::Command("emotion-image") => &icons::MEDIA,
            Action::Command("emotion-video") => &icons::DEMO,
            Action::Tool(op) => tool_icon(*op),
            Action::Ability(a) => {
                let next = a.spec().group;
                if group != Some(next) {
                    let label = match next {
                        Group::Audio => "AUDIO",
                        Group::Video => "VIDEO",
                        Group::Publish => "PUBLISH",
                    };
                    list.push(small(label, k).pl(7.).pt(6.).pb(2.));
                    group = Some(next);
                }
                ability_icon(*a)
            }
            Action::Clips(_) => &icons::DEMO,
            Action::Asset(_) => &icons::MEDIA,
            Action::Note(_) => &icons::CHAT,
            Action::Folder(_) | Action::Library => &icons::FOLDER,
            Action::Command(_) => &icons::TERMINAL,
            _ => &icons::HISTORY,
        };
        let name = item.title.clone();
        let mut b = k
            .interactive(row())
            .key(format!("suggestion-{i}"))
            .role("option")
            .label(name.clone())
            .help(format!("{} · {}", item.title, item.detail))
            .w_full()
            .h(43.)
            .center_y()
            .radius(8.)
            .px(7.)
            .gap(7.)
            .child(icon(ico, 16.).color(k.c.icon_accent))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(3.)
                    .child(
                        text(name)
                            .font(k.ty.ui_compact)
                            .color(if selected {
                                k.c.icon_accent
                            } else {
                                k.c.text_base
                            })
                            .truncate_middle(),
                    )
                    .child(small(&item.detail, k).truncate_middle()),
            )
            .child(small(item.tag, k));
        if selected {
            b = b.fill(k.c.pressed)
        }
        if item.tag == "Unavailable" {
            list.push(b.opacity(0.6));
            continue;
        }
        list.push(
            b.on_press(move |s: &mut Studio, tx: &mut Tx| s.pick_row(start, item.clone(), tx)),
        );
    }
    col()
        .key("chat-picker")
        .preserve_focus_on_press(true)
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(10.)
        .gap(3.)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(title)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .grow(1.)
                        .pl(5.),
                )
                .child(small(format!("{total} results"), k))
                .child(glyph(
                    &icons::CLOSE,
                    "close-picker".into(),
                    "Close suggestions",
                    k,
                    move |s, t| {
                        s.chat.unlisted = Some(start);
                        t.focus("composer", false)
                    },
                )),
        )
        .children(tabs)
        .child(
            col()
                .key("chat-options")
                .label(title)
                .role("listbox")
                .w_full()
                .min_h(0.)
                .grow(1.)
                .scroll(ScrollSpec::default())
                .children(list)
                .children((total == 0).then(|| {
                    small("No matches · Esc to keep typing", k)
                        .wrap()
                        .px(10.)
                        .py(10.)
                })),
        )
}
fn stack(s: &Studio, k: &Kit) -> El {
    let steps = &s.chat.chats.now().steps;
    let rows = steps.iter().enumerate().map(|(i, step)| {
        let label = format!("{} · {}", i + 1, step.name());
        let mut r = row()
            .key(format!("tool-row-{i}"))
            .w_full()
            .h(28.)
            .radius(7.)
            .center_y()
            .fill(k.c.pressed);
        r = r.child(
            Button::new(label.clone())
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .label_with(move |font, color| {
                    text(label)
                        .font(font)
                        .color(color)
                        .min_w(0.)
                        .grow(1.)
                        .truncate_middle()
                })
                .trailing(icon(&icons::SMALL_DOWN, 10.).color(k.c.icon_muted))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    step_options(s, i, format!("tool-{i}"), tx)
                })
                .build(k)
                .grow(1.)
                .min_w(0.)
                .key(format!("tool-{i}"))
                .help("Options and target"),
        );
        for (ok, by, g, name) in [
            (i > 0, -1, &icons::UP, "Move up"),
            (i + 1 < steps.len(), 1, &icons::DOWN, "Move down"),
            (true, 0, &icons::CLOSE, "Remove step"),
        ] {
            if ok {
                r = r.child(glyph(g, format!("order-{i}-{by}"), name, k, move |s, t| {
                    let v = &mut s.chat.chats.now_mut().steps;
                    if i >= v.len() {
                        return;
                    }
                    if by == 0 {
                        v.remove(i);
                        if v.len() < 2 {
                            s.chat.local.expanded_tools = false;
                        }
                    } else if let Some(j) = i.checked_add_signed(by)
                        && j < v.len()
                    {
                        v.swap(i, j)
                    }
                    s.save_chats();
                    t.focus("composer", false)
                }))
            }
        }
        r
    });
    col()
        .key("tool-stack")
        .w_full()
        .min_h(0.)
        .shrink()
        .max_h(94.)
        .gap(3.)
        .scroll(ScrollSpec::default())
        .children(rows)
}
fn step_options(s: &mut Studio, i: usize, anchor: String, tx: &mut Tx) {
    use Op::*;
    let Some(step) = s.chat.chats.now().steps.get(i) else {
        return;
    };
    let values: &[i32] = match step.op {
        Gain | Music => &[0, 10, 20, 35, 50, 65, 80, 100, 125, 150, 200],
        TrimIn | TrimOut | FadeIn | FadeOut => &[1, 3, 6, 10, 12, 15, 24, 30, 45, 60, 90, 120],
        Title | Board => &[30, 60, 90, 120, 150, 180, 300],
        Move => &[-60, -30, -15, -5, -1, 1, 5, 15, 30, 60],
        _ => &[],
    };
    let mut menu = PopupMenu::new();
    for &n in values {
        let suffix = if matches!(step.op, Gain | Music) {
            "%"
        } else {
            " frames"
        };
        menu = menu
            .item(PopupItem::new(n.to_string(), format!("{n}{suffix}")).checked(n == step.value))
    }
    if matches!(step.op, Music | Gain | FadeIn | FadeOut | Mute) {
        menu = menu
            .item(PopupItem::new("whole", "Whole clips").checked(step.whole))
            .item(PopupItem::new("range", "Use pinned range or In / Out").checked(!step.whole));
    }
    if matches!(
        step.op,
        Split | Still | Compare | Cameras | Title | Insert | Board | Preset
    ) {
        menu = menu
            .item(PopupItem::new(
                "frame",
                format!("Pin frame {}", s.timeline.playhead()),
            ))
            .item(PopupItem::new("playhead", "Use draft time").checked(step.frame.is_none()));
    }
    if step.op == Captions {
        for (index, style) in crate::local_tools::CAPTION_STYLES.iter().enumerate() {
            menu = menu.item(
                PopupItem::new(index.to_string(), style.name).checked(step.value == index as i32),
            );
        }
        menu = menu.item(PopupItem::new("subtitles", "Choose SRT or VTT…"));
    }
    if matches!(step.op, TrimIn | TrimOut) {
        menu = menu.item(PopupItem::new("ripple", "Ripple trim").checked(step.ripple))
    }
    if !values.is_empty() {
        menu = menu.separator()
    }
    menu = menu
        .item(
            PopupItem::new("pin", "Pin current selection / range")
                .enabled(!s.timeline.selected.is_empty() || s.timeline.region.is_some()),
        )
        .item(PopupItem::new("draft", "Use draft references").checked(step.target.is_none()))
        .item(PopupItem::new("copy", "Duplicate step"));
    tx.popup_menu(menu, anchor, move |s: &mut Studio, picked, tx| {
        let Some(id) = picked else { return };
        if id == "subtitles" {
            return s.import_text(true, tx);
        }
        let target = s.timeline_reference();
        let steps = &mut s.chat.chats.now_mut().steps;
        let Some(step) = steps.get_mut(i) else { return };
        match id {
            "ripple" => step.ripple ^= true,
            "whole" => step.whole = true,
            "range" => step.whole = false,
            "frame" => step.frame = Some(s.timeline.playhead()),
            "playhead" => step.frame = None,
            "pin" => step.target = Some(target),
            "draft" => step.target = None,
            "copy" => {
                let step = step.clone();
                if steps.len() < 32 {
                    steps.insert(i + 1, step)
                }
            }
            _ => {
                if let Ok(value) = id.parse() {
                    step.value = value
                }
            }
        }
        s.save_chats();
        tx.focus("composer", false)
    });
}
fn detail(t: impl Into<String>, k: &Kit) -> El {
    text(t.into())
        .font(k.ty.ui_compact)
        .color(k.c.text_base)
        .w_full()
        .wrap()
        .wrap_anywhere()
        .selectable(true)
}
fn section(title: &str, k: &Kit) -> El {
    col()
        .key("chat-review")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(12.)
        .gap(9.)
        .pb(10.)
        .child(
            text(title.to_owned())
                .font(k.ty.ui_medium)
                .color(k.c.icon_accent),
        )
}
fn scroll() -> El {
    col()
        .key("review-steps")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .gap(8.)
        .scroll(ScrollSpec::default())
}
pub fn overlay(s: &Studio, menu: Option<Menu>, k: &Kit) -> Option<El> {
    let local = &s.chat.local;
    if let Some(m) = menu {
        return Some(picker(s, m, k));
    }
    if let Some(m) = &local.outgoing {
        let native = s.chat.choice.agent == emotion_agent::Agent::Emotion;
        let agent = s.chat.choice.agent.name();
        let notice = if !native {
            format!(
                "{agent} can read and edit files and share project data with its provider. Chat and media may cost money or use Emotion credits without asking again."
            )
        } else if s.needs_consent() {
            "We forward your message, images, project text, timing, scene code, preview frames, instructions and tool results to our AI provider without storing them. Chat and requested media use credits.".into()
        } else {
            "Emotion may edit this project. Chat and requested media use credits.".into()
        };
        // Keep consent visible even when a pasted message fills the whole panel.
        let mut review = scroll().child(detail(notice, k).key("send-notice"));
        if s.chat.review_waiting {
            review = review.child(detail(
                "Check the requests saved with this conversation before sending them together.",
                k,
            ));
        }
        let trust = s.projects.trust_key.is_some() && !s.project_trusted();
        if trust {
            review = review.child(detail(
                "Always allow skips this question for this project. You can turn it off in Chat.",
                k,
            ));
        }
        for request in &m.0 {
            let names = request
                .picks
                .iter()
                .map(|p| p.label.as_str())
                .chain(request.attachments.iter().map(|a| a.name()))
                .collect::<Vec<_>>();
            if !names.is_empty() {
                review = review.child(detail(names.join(" · "), k).color(k.c.text_muted));
            }
            review = review.child(detail(request.words.clone(), k).font(k.ty.ui_medium));
        }
        if let Some(dna) = m.dna() {
            review = review.child(detail(
                format!("{}\n{}", dna.display(), dna.rules.join("\n")),
                k,
            ));
        }
        if let Some(first) = s.chat.chats.now().waiting.first()
            && first.dna() != m.dna()
        {
            review=review.child(detail("Other requests have a different style. Only this group will be sent. Send the others separately.",k));
        }
        return Some(
            section(&format!("Send to {agent}?"), k)
                .child(review)
                .child(
                    row()
                        .w_full()
                        .gap(3.)
                        .child(key(
                            if native { "Go back" } else { "Cancel" },
                            "deny-agent",
                            k,
                            |s, _| s.cancel_outgoing(),
                        ))
                        .child(rune::el().grow(1.))
                        .child(action(
                            if native && !trust {
                                "Send"
                            } else {
                                "Allow once"
                            },
                            "allow-agent",
                            k,
                            |s, _| s.allow_agent_turn(),
                        ))
                        .children(trust.then(|| {
                            Button::new("Always allow")
                                .variant(ButtonVariant::Outline)
                                .control_size(ControlSize::Small)
                                .on_press(Studio::trust_and_send)
                                .build(k)
                                .key("trust-project")
                        })),
                ),
        );
    }
    if let Some(view) = generation::view(s, k) {
        return Some(view);
    }
    if s.dna_editor.reviewing {
        return Some(dna::review(s, k));
    }
    if local.workflows {
        return Some(workflows(s, k));
    }
    if local.help {
        return Some(section("Chat shortcuts",k)
        .child(scroll().children(["@   Pin a file, track, clip, group or note.","#   Choose an ability or let your agent decide.","/brand   Manage kits · @ to use a saved version, then Chat.","/tools   Build manual steps without an agent.","/   Manage chats or load a workflow.","↑ ↓   Browse    Tab   Reference group    ↵   Choose    Esc   Close","Shift + Enter   New line","Turn off Always allow at the top of Chat to confirm each message in this project.","/fork shares this timeline. /compact keeps the original history."].map(|t|detail(t,k))))
        .child(action("Back to chat","dismiss-help",k,|s,t|{s.chat.local.help=false;t.focus("composer",false)})));
    }
    if local.background {
        return None;
    }
    let r = local.review.as_ref()?;
    let setup = s.review_setup();
    let external = r.plan.jobs.contains(&Op::Eleven) && r.product.is_none() && setup.is_none();
    let mut content = scroll().children(r.plan.lines.iter().map(|line| {
        col()
            .w_full()
            .radius(9.)
            .fill(k.c.pressed)
            .px(9.)
            .py(9.)
            .child(detail(line, k))
    }));
    if !r.draft.request.words.is_empty() {
        content = content.child(detail(&r.draft.request.words, k))
    }
    if let Some(reason) = &setup {
        content = content.child(detail(reason, k));
    } else if external {
        let o = &s.chat.choice.access;
        content=content.child(detail(format!("ElevenLabs · {} · {}. One request sends the approved text and may use credits even if cancelled.",o.model_name(),o.voice_name()),k));
        if o.speech.selected.len() > 1 {
            content = content.child(
                key("Switch model…", "review-voice-model", k, |s, t| {
                    let a = &s.chat.choice.access;
                    let menu = PopupMenu::new().items(
                        a.speech
                            .selected
                            .iter()
                            .filter_map(|id| a.speech.model(id))
                            .map(|m| {
                                PopupItem::new(m.id.clone(), m.name.clone())
                                    .checked(m.id == a.voice_model())
                            }),
                    );
                    t.popup_menu(menu, "review-voice-model", |s: &mut Studio, id, _| {
                        if let Some(id) = id {
                            s.set_access(|a| a.speech.select(id, true))
                        }
                    });
                })
                .disabled(s.access_locked()),
            );
        }
        content = content.child(
            key("Voice settings…", "review-voice-settings", k, |s, t| {
                s.chat_settings(Some(Op::Eleven), t)
            })
            .disabled(s.access_locked()),
        );
    } else if !r.plan.edits.is_empty() {
        content = content.child(small(
            format!("{} edits · one Undo step", r.plan.edits.len()),
            k,
        ))
    }
    if let Some(note) = &local.notice {
        content = content.child(detail(note, k))
    }
    if r.draft.steps.iter().any(|v| v.op == Op::Notes) {
        let markdown = format!(
            "# Project notes\n\n{}\n",
            r.draft
                .notes
                .iter()
                .map(|n| format!("- {n}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        content = content.child(key("Save Markdown…", "export-notes", k, move |s, t| {
            s.save_chat_text(markdown.clone(), "Notes.md", t)
        }));
    }
    if let Some(p) = &r.product {
        for (i, path) in p.paths.iter().cloned().enumerate() {
            content = content.child(key(
                &format!("Open result {}", i + 1),
                &format!("preview-output-{i}"),
                k,
                move |s, t| s.show_export(&path, false, t),
            ));
        }
    }
    let buttons = if let Some(job) = &local.job {
        row()
            .center_y()
            .child(small(job.status(), k).grow(1.).min_w(0.).truncate_middle())
            .child(key("To chat", "background-job", k, |s, t| {
                s.chat.local.background = true;
                t.focus("composer", false)
            }))
            .child(action("Stop", "cancel-job", k, |s, _| s.stop_local()))
    } else {
        let launch = if external {
            "Allow once"
        } else if let Some(p) = &r.product {
            if p.media.is_some() {
                "Add to Media"
            } else if !p.proposal.is_empty() {
                "Load steps"
            } else if r.plan.edits.is_empty() {
                "Keep"
            } else {
                "Apply"
            }
        } else if !r.plan.jobs.is_empty() || !r.plan.frames.is_empty() {
            "Run"
        } else if r.plan.export {
            "Export…"
        } else if r.plan.edits.is_empty() {
            "Keep"
        } else {
            "Apply"
        };
        row()
            .w_full()
            .center_y()
            .child(key("Back", "back-draft", k, |s, t| {
                s.dismiss_review(true);
                t.focus("composer", false)
            }))
            .child(key("Later", "later", k, |s, _| s.dismiss_review(false)))
            .child(rune::el().grow(1.))
            .child(if setup.is_some() {
                action("Settings…", "tool-setup", k, |s, tx| {
                    let op = s
                        .chat
                        .local
                        .review
                        .as_ref()
                        .and_then(|r| r.plan.jobs.first().copied());
                    s.chat_settings(op, tx)
                })
            } else {
                action(launch, "apply-tools", k, Studio::apply_review)
                    .disabled(external && local.eleven.busy().is_some())
            })
    };
    Some(
        section(
            if external {
                "Review external request"
            } else {
                "Review local steps"
            },
            k,
        )
        .child(content)
        .child(buttons),
    )
}
// Generated clips place themselves. Only explicit drafts and uploads need
// consent here, where the person can see what the agent is about to send.
fn audio_notice(s: &Studio, k: &Kit) -> Option<El> {
    use emotion_ai_runtime::State;
    let data = s.ai.data()?;
    let project = s.projects.trust_key.as_ref()?;
    let jobs = || data.jobs.iter().rev().filter(|j| &j.project == project);
    let plan = jobs()
        .find(|j| j.state == State::Review)
        .map(|j| j.plan)
        .or(s.ai.focus_plan)?;
    let batch = || jobs().filter(|j| j.plan == plan);
    let j = batch()
        .rev()
        .find(|j| j.state == State::Review)
        .or_else(|| batch().find(|j| j.active()))
        .or_else(|| batch().find(|j| !j.reason.is_empty()))
        .or_else(|| batch().next())?;
    let id = j.id;
    let req = &j.request;
    let mut body = col().w_full().min_w(0.).gap(4.);
    let mut actions = row().w_full().center_y().gap(4.);
    if j.state == State::Review {
        let account = data
            .config
            .account(j.connection())
            .map_or("Disconnected", |a| a.label.as_str());
        body = body.child(
            small(
                format!(
                    "{} · {} · {} · {} · {} · May incur charges",
                    req.capability.title(),
                    req.target.provider,
                    account,
                    req.target.model,
                    req.estimate()
                ),
                k,
            )
            .wrap()
            .wrap_anywhere(),
        );
        if !j.source.is_empty() {
            body = body.child(
                small(format!("Upload full recording · {}", j.source), k)
                    .wrap_anywhere()
                    .wrap(),
            );
        }
        if !req.input.text.is_empty() {
            body = body.child(
                small(format!("{} {}", req.input.voice, req.input.text), k)
                    .wrap()
                    .wrap_anywhere(),
            );
        }
        for line in &req.input.turns {
            body = body.child(
                small(format!("{} · {}", line.voice, line.text), k)
                    .wrap()
                    .wrap_anywhere(),
            );
        }
        actions = actions.child(
            key("Allow once", "ai-approve", k, move |s, _| {
                if !s.projects.verify_trust_folder() {
                    return;
                }
                let result = s
                    .ai_project()
                    .and_then(|p| s.ai.change(|d| d.approve(&p, plan, Some(id))));
                s.chat.local.notice = result.err();
                s.ai.focus_plan = Some(plan);
            })
            .disabled(rune::is_headless()),
        );
        if !req.fresh
            && let Some(prev) = jobs().find(|old| {
                old.fingerprint == j.fingerprint
                    && old.state == State::Ready
                    && old
                        .output
                        .as_ref()
                        .is_some_and(|o| o.file.is_empty() || s.ai.output_path(o).is_ok())
            })
        {
            let old = prev.id;
            actions = actions.child(key("Reuse", "ai-reuse", k, move |s, _| {
                s.chat.local.notice = s.ai_project().and_then(|p| s.ai.reuse(&p, id, old)).err();
                s.ai.focus_plan = Some(plan);
            }));
        }
    } else {
        let label = if s.ai.placing(plan) {
            format!(
                "Audio · {} of {} ready · Auto-add to timeline",
                batch().filter(|j| j.state == State::Ready).count(),
                batch().count()
            )
        } else {
            format!("{} · {:?} {}", req.capability.title(), j.state, j.reason)
        };
        body = body.child(small(label, k).wrap().wrap_anywhere());
        if !s.ai.placing(plan)
            && !batch().any(|j| j.active())
            && batch().any(|j| {
                j.output
                    .as_ref()
                    .is_some_and(|o| !o.file.is_empty() || !o.captions.is_empty())
            })
        {
            actions = actions.child(key("Add to timeline", "ai-apply", k, move |s, _| {
                match s.use_ai(plan, true) {
                    Ok(()) => s.ai.focus_plan = None,
                    Err(e) => s.chat.local.notice = Some(e),
                }
            }));
        }
        actions = actions.child(rune::el().grow(1.)).child(glyph(
            &icons::CLOSE,
            "dismiss-ai-plan".into(),
            "Dismiss",
            k,
            |s, _| s.ai.focus_plan = None,
        ));
    }
    if matches!(j.state, State::Review | State::Queued) {
        actions = actions.child(key("Cancel", "ai-cancel", k, move |s, _| {
            s.chat.local.notice = s
                .ai_project()
                .and_then(|p| s.ai.change(|d| d.cancel(&p, id)))
                .err();
        }));
    }
    if j.state == State::Review {
        return Some(
            col()
                .w_full()
                .gap(5.)
                .child(
                    body.key("upload-details")
                        .max_h(76.)
                        .min_h(0.)
                        .scroll(ScrollSpec::default()),
                )
                .child(actions),
        );
    }
    Some(body.child(actions))
}

pub fn bar(s: &Studio, k: &Kit) -> Option<El> {
    let local = &s.chat.local;
    let pending = &s.chat.chats.now().pending;
    let ai = audio_notice(s, k);
    let managed=s.ai.managed.selected().filter(|r|!r.chat||!s.chat.chats.now().items.iter().any(|item|
        matches!(item,crate::chat::Item::You(m) if m.0.iter().any(|v|v.generation.as_deref()==Some(r.chat_key())))));
    if managed.is_none()
        && ai.is_none()
        && pending.is_empty()
        && local.notice.is_none()
        && local.last_result.is_none()
    {
        return None;
    }
    let mut list = col()
        .key("local-waiting")
        .w_full()
        .px(12.)
        .gap(4.)
        .min_h(0.)
        .max_h(if managed.is_some() || ai.is_some() {
            168.
        } else {
            99.
        })
        .shrink()
        .scroll(ScrollSpec::default());
    if !local.background || local.review.is_none() {
        for (i, d) in pending.iter().enumerate().rev() {
            let name = d.steps.first().map_or("Draft", |s| s.op.label());
            list = list.child(
                row()
                    .w_full()
                    .center_y()
                    .child(small(name, k).min_w(0.).grow(1.).truncate_middle())
                    .child(
                        action("Review", &format!("review-{i}"), k, move |s, _| {
                            s.review_draft(i)
                        })
                        .disabled(s.chat.is_working() || local.job.is_some()),
                    )
                    .child(glyph(
                        &icons::PENCIL,
                        format!("edit-draft-{i}"),
                        "Edit draft",
                        k,
                        move |s, t| {
                            s.restore_draft(i);
                            t.focus("composer", false)
                        },
                    ))
                    .child(glyph(
                        &icons::CLOSE,
                        format!("drop-draft-{i}"),
                        "Remove",
                        k,
                        move |s, _| {
                            s.chat.chats.now_mut().pending.remove(i);
                            s.save_chats()
                        },
                    )),
            )
        }
    }
    if let Some(notice) = ai {
        list = list.child(notice);
    }
    if let Some(r) = managed {
        list = list.child(generation::status(s, r, "recent", k)).child(key(
            "Dismiss",
            "dismiss-gen",
            k,
            |s, _| s.ai.managed.focus = None,
        ));
    }
    if let Some(t) = &local.notice {
        list = list.child(
            row()
                .center_y()
                .w_full()
                .child(small(t, k).wrap().min_w(0.).grow(1.))
                .child(glyph(
                    &icons::CLOSE,
                    "local-dismiss".into(),
                    "Dismiss",
                    k,
                    |s, _| s.chat.local.notice = None,
                )),
        )
    }
    if let Some(p) = &local.last_result
        && !p.paths.is_empty()
    {
        list = list.child(
            row()
                .child(key("Show latest result", "show-result", k, |s, t| {
                    if let Some(path) = s
                        .chat
                        .local
                        .last_result
                        .as_ref()
                        .and_then(|r| r.paths.first())
                        .cloned()
                    {
                        s.show_export(&path, true, t)
                    }
                }))
                .children(
                    p.paths
                        .iter()
                        .all(|path| path.extension().is_some_and(|ext| ext == "png"))
                        .then(|| {
                            key("Pin frames", "pin-frames", k, |s, _| {
                                if let Some(p) = s.chat.local.last_result.take() {
                                    s.chat.local.import_sources.push(p.temp.clone());
                                    s.import(p.paths, crate::importer::Then::Mention);
                                }
                            })
                        }),
                )
                .child(glyph(
                    &icons::CLOSE,
                    "result-dismiss".into(),
                    "Dismiss",
                    k,
                    |s, _| s.chat.local.last_result = None,
                )),
        )
    }
    if local.background && local.review.is_some() {
        let status = local.job.as_ref().map_or("Result ready", |j| j.status());
        list = list.child(
            row()
                .w_full()
                .center_y()
                .child(small(status, k).grow(1.).min_w(0.).truncate_middle())
                .child(key("View", "view-job", k, |s, _| {
                    s.chat.local.background = false
                }))
                .children(
                    local
                        .job
                        .is_some()
                        .then(|| key("Stop", "cancel-job", k, |s, _| s.stop_local())),
                ),
        );
        let others = pending.len().saturating_sub(1);
        if others > 0 {
            list = list.child(small(format!("{others} waiting for review"), k))
        }
        return Some(list);
    }
    Some(list)
}

fn workflows(s: &Studio, k: &Kit) -> El {
    let mut list=scroll().child(detail("Use /save with a stack of tools. The first line names it. Steps use the current draft and pins. Imported workflows start disabled.",k));
    for (i, w) in s.chat.chats.workflows.iter().enumerate() {
        let mut entry = col()
            .w_full()
            .gap(5.)
            .radius(8.)
            .fill(k.c.pressed)
            .px(7.)
            .py(7.)
            .child(detail(&w.name, k));
        let steps = w.steps();
        if let Ok(steps) = &steps {
            for step in steps {
                let kind = match step.op {
                    Op::Eleven => "External · Allow once required",
                    Op::Prompt | Op::Transcribe | Op::Cutout => "Local model",
                    _ => "Local",
                };
                entry = entry.child(detail(format!("{} · {kind}", step.name()), k));
            }
        } else {
            entry = entry.child(small("Unsupported workflow", k));
        }
        let actions = row()
            .center_y()
            .child(key(
                if w.enabled { "Disable" } else { "Enable" },
                &format!("enable-flow-{i}"),
                k,
                move |s, _| {
                    if let Some(w) = s.chat.chats.workflows.get_mut(i) {
                        w.enabled ^= true;
                        s.save_chats();
                    }
                },
            ))
            .children((w.enabled && steps.is_ok()).then(|| {
                key("Load", &format!("load-flow-{i}"), k, move |s, t| {
                    s.load_workflow(i);
                    t.focus("composer", false)
                })
            }))
            .child(key("Save…", &format!("save-flow-{i}"), k, move |s, t| {
                if let Some(w) = s.chat.chats.workflows.get(i)
                    && let Ok(json) = serde_json::to_string_pretty(w)
                {
                    s.save_chat_text(json, "Workflow.json", t)
                }
            }))
            .child(glyph(
                &icons::CLOSE,
                format!("delete-flow-{i}"),
                "Remove workflow",
                k,
                move |s, _| {
                    if i < s.chat.chats.workflows.len() {
                        s.chat.chats.workflows.remove(i);
                        s.save_chats();
                    }
                },
            ));
        list = list.child(entry.child(actions));
    }
    if let Some(n) = &s.chat.local.notice {
        list = list.child(detail(n, k));
    }
    section("Project workflows", k).child(list).child(
        row()
            .w_full()
            .center_y()
            .child(key("Import…", "import-flow", k, |s, t| {
                s.import_text(false, t)
            }))
            .child(rune::el().grow(1.))
            .child(action("Done", "flows-done", k, |s, t| {
                s.chat.local.workflows = false;
                t.focus("composer", false)
            })),
    )
}

pub(super) fn pinned(s: &Studio, pin: &crate::request::Attachment, i: usize, k: &Kit) -> El {
    use crate::request::Attachment;
    let project = s.history.project();
    let (kind, id) = match pin {
        Attachment::Asset { id, .. } => (
            if project.asset(id).is_none() || s.media.is_missing(id) {
                "Missing"
            } else {
                "Media"
            },
            id.clone(),
        ),
        Attachment::Track { id, name } => (
            match project.tracks.iter().find(|t| t.id == *id) {
                Some(t) if t.name == *name => "Track",
                Some(_) => "Changed",
                None => "Missing",
            },
            id.clone(),
        ),
        Attachment::Project { id, .. } => ("Project", id.clone()),
        Attachment::Tool(crate::request::AgentTool::Ability(a)) => {
            return row()
                .center_y()
                .gap(6.)
                .px(7.)
                .h(23.)
                .radius(7.)
                .fill(k.c.icon_accent.alpha(0.10))
                .min_w(0.)
                .grow(1.)
                .child(icon(ability_icon(*a), 14.).color(k.c.icon_accent))
                .child(
                    text(format!("#{}", a.spec().name))
                        .font(k.ty.ui_compact)
                        .color(k.c.icon_accent)
                        .min_w(0.)
                        .shrink()
                        .truncate_middle(),
                );
        }
        Attachment::Tool(tool) => {
            return small(format!("#{} · Agent", tool.name()), k)
                .color(k.c.icon_accent)
                .grow(1.)
                .min_w(0.)
                .truncate_middle();
        }
        _ => return small(pin.name(), k).grow(1.).min_w(0.).truncate_middle(),
    };
    let title = format!("{kind} · {}", pin.name());
    Button::new(title.clone())
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .label_with(move |font, color| {
            text(title)
                .font(font)
                .color(color)
                .min_w(0.)
                .grow(1.)
                .truncate_middle()
        })
        .on_press(move |s: &mut Studio, tx: &mut Tx| match kind {
            "Media" => {
                s.media
                    .browser
                    .switch(crate::browser::MediaSource::Project, tx);
                s.media.browser.selected.insert(id.clone());
                s.set_open(crate::layout::Panel::Media, true);
                s.open_viewer(&id)
            }
            "Track" => {
                let p = s.history.project();
                s.timeline.selected = p.on_track(&id).map(|c| c.id.clone()).collect();
                s.timeline.show_selected(p);
            }
            "Project" => s.local_error(format!(
                "Read-only project · {id}. Import a copy from Library to edit."
            )),
            _ => s.local_error("Missing or changed. Locate the file in Media or pin it again."),
        })
        .build(k)
        .key(format!("open-pin-{i}"))
        .grow(1.)
        .min_w(0.)
}
