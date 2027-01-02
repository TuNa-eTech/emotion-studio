//! Use the editor’s typography, focus and color.
//! Keep the quoted action in view while the ordered references scroll.
use super::*;
use crate::{
    account::{
        State,
        cloud::{NEED_CREDITS, credits},
    },
    ai::{
        inputs::{self, Input, Source},
        jobs::{Phase, Record},
        managed::Form,
    },
    layout::Panel,
    request::Attachment,
};
use emotion_ai_core::visual::{Item, Operation, Role, VOICES};
use rune::Key;

fn note(t: impl Into<String>, k: &Kit) -> El {
    small(t, k).w_full().wrap().wrap_anywhere().selectable(true)
}
fn heading(t: impl Into<String>, k: &Kit) -> El {
    text(t.into())
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .wrap()
        .w_full()
}
fn close(s: &mut Studio, tx: &mut Tx) {
    s.ai.managed.form = None;
    s.ai.managed.reviewing = None;
    tx.focus("composer", false);
}
fn remedy(s: &Studio, k: &Kit, id: &str) -> El {
    let label = match &s.account.wallet.access {
        Some(a) if a.plan == "pro" || a.manual_credits > 0 => "View credits",
        _ => "View plans",
    };
    key(label, id, k, |s, tx| s.open_billing("composer", tx))
}
pub(crate) fn status(s: &Studio, r: &Record, id: &str, k: &Kit) -> El {
    let mut result = col().key(format!("{id}-status")).w_full().min_w(0.).gap(5.);
    if !r.chat {
        result = result.child(heading(r.op.label(), k));
    }
    let mut message = r.message();
    if r.chat
        && let Some(batch) = &r.batch
    {
        message = if r.phase == Phase::Imported || r.phase == Phase::Failed && batch.number > 1 {
            let saved = s.ai.managed.imported(r).len();
            let reason = if r.phase == Phase::Failed || r.error.is_some() {
                format!(". {message}")
            } else {
                String::new()
            };
            format!("Saved {saved} of {} images to Media{reason}", batch.total)
        } else {
            format!("Image {} of {} · {message}", batch.number, batch.total)
        };
    }
    result = result.child(note(message, k));
    if !r.chat
        && let Some(q) = &r.terms
        && !r.reattach
    {
        result = result.child(note(
            format!(
                "{} quality for {} credits",
                q.quality,
                credits(q.required_credits)
            ),
            k,
        ));
        if q.refund_percent < 100 {
            result = result.child(note(
                format!("{}% refund on a billed failure", q.refund_percent),
                k,
            ));
        }
    }
    let op = r.key.clone();
    if r.phase == Phase::Imported || r.batch.as_ref().is_some_and(|b| b.number > 1) {
        if r.phase == Phase::Imported && r.batch.as_ref().is_some_and(|b| b.number < b.total) {
            result = result.child(note("The remaining images were not submitted.", k));
        }
        let ids =
            s.ai.managed
                .imported(r)
                .into_iter()
                .flat_map(|job| &job.outputs)
                .map(|v| v.media.clone())
                .collect::<Vec<_>>();
        result = result.child(key("Open Media", &format!("{id}-media"), k, move |s, t| {
            close(s, t);
            s.set_open(Panel::Media, true);
            let b = &mut s.media.browser;
            b.switch(crate::browser::MediaSource::Project, t);
            b.directory = None;
            *b.query_mut() = Default::default();
            b.selected.extend(ids.clone());
        }));
    }
    if r.agent_speech() {
        return result;
    }
    if r.phase.poll() {
        if r.missing && r.reattach {
            let key_id = op.clone();
            result = result.child(
                key(
                    "Reattach references",
                    &format!("{id}-attach"),
                    k,
                    move |s, t| s.open_repair(&key_id, t),
                )
                .disabled(s.ai.managed.busy() || s.chat.is_working()),
            );
        } else if r.missing
            && let Some(q) = &r.terms
        {
            let key_id = op.clone();
            let label = if r.chat {
                "Send original".to_owned()
            } else {
                format!("Send original for {} credits", credits(q.required_credits))
            };
            result = result.child(
                key(&label, &format!("{id}-recover"), k, move |s, _| {
                    s.confirm_missing(&key_id)
                })
                .disabled(s.ai.managed.busy() || s.chat.is_working()),
            );
        }
        if !r.chat || r.missing || !s.ai.managed.tracking(&op) {
            result = result.child(
                key("Check status", &format!("{id}-check"), k, move |s, _| {
                    s.ai.managed.check_now(op.clone())
                })
                .disabled(s.ai.managed.busy()),
            );
        }
    } else if r
        .error
        .as_ref()
        .is_some_and(|e| e.contains("credit") || e.contains("Trial") || e.contains("Pro"))
    {
        result = result.child(remedy(s, k, &format!("{id}-account")));
    }
    result
}

fn choice(
    id: impl Into<String>,
    name: &str,
    items: Vec<String>,
    selected: Option<usize>,
    k: &Kit,
    change: impl Fn(&mut Studio, usize) + Clone + 'static,
) -> El {
    let id = id.into();
    let label = selected
        .and_then(|i| items.get(i))
        .map(String::as_str)
        .unwrap_or("Choose…");
    let caption = if label.chars().count() > 17 {
        format!("{}…", label.chars().take(16).collect::<String>())
    } else {
        label.to_owned()
    };
    let anchor = id.clone();
    let control = Button::new(caption)
        .trailing(icon(&icons::SMALL_DOWN, 10.).color(k.c.icon_muted))
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Small)
        .on_press(move |_: &mut Studio, t: &mut Tx| {
            let menu = PopupMenu::new().items(items.iter().enumerate().map(|(i, label)| {
                PopupItem::new(i.to_string(), label.clone()).checked(Some(i) == selected)
            }));
            let apply = change.clone();
            t.popup_menu(menu, &anchor, move |s: &mut Studio, option, _| {
                if let Some(i) = option.and_then(|s| s.parse::<usize>().ok()) {
                    apply(s, i);
                }
            });
        })
        .build(k)
        .key(id);
    row()
        .w_full()
        .min_w(0.)
        .gap(5.)
        .center_y()
        .child(small(name, k).grow(1.).min_w(0.).wrap())
        .child(control)
}
fn update(s: &mut Studio, change: impl FnOnce(&mut Form)) {
    if let Some(f) = &mut s.ai.managed.form {
        change(f);
        // The original slots keep their roles when a replacement is
        // removed or moved. Never carry its sound to an image slot.
        if f.repair.is_some() {
            for (input, pin) in f.inputs.iter_mut().zip(&f.intent.references) {
                input.role = pin.role;
                input.sound &= pin.role.video();
            }
        }
        f.reset();
    }
}
fn options(mut body: El, f: &Form, item: &Item, k: &Kit) -> El {
    for (name, id, list, selected) in [
        (
            "Aspect ratio",
            "aspect",
            &item.aspect_ratios,
            &f.intent.aspect_ratio,
        ),
        (
            "Resolution",
            "resolution",
            &item.resolutions,
            &f.intent.resolution,
        ),
    ] {
        if list.is_empty() {
            continue;
        }
        let values = list.clone();
        let selected = selected
            .as_ref()
            .and_then(|v| values.iter().position(|i| i == v))
            .map_or(0, |i| i + 1);
        let items = std::iter::once("Default".to_owned())
            .chain(values.iter().cloned())
            .collect();
        body = body.child(choice(
            format!("gen-{id}"),
            name,
            items,
            Some(selected),
            k,
            move |s, i| {
                let v = i.checked_sub(1).and_then(|n| values.get(n)).cloned();
                update(s, |f| {
                    if id == "aspect" {
                        f.intent.aspect_ratio = v
                    } else {
                        f.intent.resolution = v
                    }
                });
            },
        ));
    }
    if !item.durations_ms.is_empty() {
        let values = item.durations_ms.clone();
        let items = values
            .iter()
            .map(|v| format!("{} s", f64::from(*v) / 1000.))
            .collect();
        let selected = values
            .iter()
            .position(|n| Some(*n) == f.intent.duration_ms)
            .unwrap_or(0);
        body = body.child(choice(
            "gen-duration",
            "Duration",
            items,
            Some(selected),
            k,
            move |s, i| update(s, |f| f.intent.duration_ms = values.get(i).copied()),
        ));
    }
    if item.max_count > 1 {
        let counts = (1..=item.max_count.min(16))
            .map(|n| n.to_string())
            .collect();
        body = body.child(choice(
            "gen-count",
            "Results",
            counts,
            Some(f.intent.count.unwrap_or(1) as usize - 1),
            k,
            |s, i| update(s, |f| f.intent.count = Some((i + 1) as u32)),
        ));
    }
    body
}
fn reference(s: &Studio, input: &Input, index: usize, roles: &[Role], audio: bool, k: &Kit) -> El {
    let m = &s.ai.managed;
    let review = m.reviewing;
    let mut body = col().w_full().min_w(0.).gap(6.).py(4.);
    let name = format!("{}. {}", index + 1, input.name);
    body = body.child(
        row()
            .w_full()
            .center_y()
            .gap(3.)
            .child(
                text(name)
                    .font(k.ty.ui_compact)
                    .color(k.c.text_base)
                    .min_w(0.)
                    .grow(1.)
                    .wrap()
                    .wrap_anywhere(),
            )
            .children((review.is_none() && index > 0).then(|| {
                key("Up", &format!("gen-up-{index}"), k, move |s, _| {
                    update(s, |f| f.inputs.swap(index, index - 1))
                })
            }))
            .children(review.is_none().then(|| {
                glyph(
                    &icons::CLOSE,
                    format!("gen-remove-{index}"),
                    "Remove reference",
                    k,
                    move |s, _| {
                        update(s, |f| {
                            f.inputs.remove(index);
                        })
                    },
                )
            })),
    );
    let change =
        move |s: &mut Studio, role: Option<Role>, preview: Option<bool>, sound: Option<bool>| {
            if let Some(index) = review {
                if let Some(Attachment::Timeline(t)) = s.chat.attachments.get_mut(index) {
                    if let Some(role) = role {
                        t.role = Some(role);
                        if !role.video() {
                            t.sound = false;
                        }
                    }
                    if let Some(v) = preview {
                        t.preview = v;
                    }
                    if let Some(v) = sound {
                        t.sound = v;
                    }
                    s.save_chats();
                }
            } else {
                update(s, |f| {
                    let v = &mut f.inputs[index];
                    if let Some(role) = role {
                        v.role = role;
                        if !role.video() {
                            v.sound = false;
                        }
                    }
                    if let Some(mode) = preview {
                        v.preview = mode;
                    }
                    if let Some(audio) = sound {
                        v.sound = audio;
                    }
                });
            }
        };
    let allowed = roles
        .iter()
        .copied()
        .filter(|role| *role != Role::VideoReference || input.video || input.preview)
        .collect::<Vec<_>>();
    if !allowed.is_empty() {
        let selected = allowed.iter().position(|v| *v == input.role);
        body = body.child(choice(
            format!("gen-role-{index}"),
            "Role",
            allowed.iter().map(|r| r.label().to_owned()).collect(),
            selected,
            k,
            move |s, i| change(s, allowed.get(i).copied(), None, None),
        ));
    }
    if matches!(input.source, Source::Timeline(_)) {
        body = body.child(choice(
            format!("gen-scope-{index}"),
            "Send",
            vec!["Source clip".into(), "Preview".into()],
            Some(usize::from(input.preview)),
            k,
            move |s, i| change(s, None, Some(i == 1), None),
        ));
        body = body.child(note(
            if input.preview {
                "Visible layers and any requested mix will be included."
            } else {
                "Only this clip and its selected range will be sent."
            },
            k,
        ));
    }
    if audio && input.role.video() && (input.video || input.preview) {
        body = body.child(choice(
            format!("gen-sound-{index}"),
            "Sound",
            vec![
                "Muted".into(),
                if input.preview {
                    "Mixed audio"
                } else {
                    "Clip audio"
                }
                .into(),
            ],
            Some(usize::from(input.sound)),
            k,
            move |s, i| change(s, None, None, Some(i == 1)),
        ));
    }
    let input = input.clone();
    body.child(key(
        "Preview file",
        &format!("gen-preview-{index}"),
        k,
        move |s, t| {
            if let Some(path) =
                s.ai.managed
                    .form
                    .as_ref()
                    .and_then(|f| f.estimate.as_ref())
                    .and_then(|e| e.bundle.files.get(index))
                    .map(|v| v.path.clone())
            {
                s.show_export(&path, false, t);
            } else {
                s.preview_input(input.clone(), t);
            }
        },
    ))
}
fn attach(s: &mut Studio, tx: &mut Tx) {
    let p = s.history.project();
    let menu = PopupMenu::new()
        .item(PopupItem::new("timeline", "Timeline selection"))
        .separator()
        .items(
            p.assets
                .iter()
                .filter(|a| a.media.size().is_some())
                .map(|a| PopupItem::new(a.id.clone(), a.name.clone())),
        );
    tx.popup_menu(menu, "gen-add", |s: &mut Studio, picked, _| {
        let Some(id) = picked else {
            return;
        };
        let p = s.history.project();
        let a = if id == "timeline" {
            Attachment::Timeline(Box::new(s.timeline_reference()))
        } else if let Some(asset) = p.asset(id) {
            Attachment::Asset {
                id: id.into(),
                name: asset.name.clone(),
            }
        } else {
            return;
        };
        if let Some(mut v) = inputs::available(p, &[a]).pop() {
            if let Some(f) = &s.ai.managed.form
                && f.repair.is_none()
                && let Some(item) = s.account.wallet.catalog.selected(&f.intent)
                && let Some(role) = item
                    .roles
                    .iter()
                    .find(|r| r.video() == v.video)
                    .or(item.roles.first())
            {
                v.role = *role;
            }
            update(s, |f| f.inputs.push(v));
        }
    });
}
pub(super) fn view(s: &Studio, k: &Kit) -> Option<El> {
    let m = &s.ai.managed;
    let w = &s.account.wallet;
    if let Some(index) = m.reviewing {
        let mut body = scroll();
        if let Some(a) = s.chat.attachments.get(index)
            && let Some(v) = inputs::available(s.history.project(), std::slice::from_ref(a)).pop()
        {
            let mut roles = vec![];
            for item in w.catalog.items.iter().filter(|i| i.op().is_some()) {
                for role in &item.roles {
                    if !roles.contains(role) {
                        roles.push(*role);
                    }
                }
            }
            body = body.child(reference(
                s,
                &v,
                0,
                &roles,
                w.catalog.items.iter().any(|i| i.allow_audio),
                k,
            ));
        }
        if let Some(e) = &m.error {
            body = body.child(note(e, k));
        }
        return Some(section("Generation input", k).child(body).child(action(
            "Back to chat",
            "gen-back",
            k,
            close,
        )));
    }
    let f = m.form.as_ref()?;
    let intent = &f.intent;
    let video = intent.capability.video();
    let speech = intent.capability == Operation::Speech;
    let repair = f.repair.is_some();
    let title = if repair && f.submitted.is_none() {
        "Reattach references"
    } else if speech {
        "Voiceover with Emotion"
    } else if video {
        "Emotion Video Gen"
    } else {
        "Emotion Image Gen"
    };
    let prompt = rune_kit::TextArea::new(&m.prompt)
        .width(None)
        .auto_grow(2, 5)
        .label("Generation prompt")
        .placeholder(if speech {
            "Enter only the words to read aloud"
        } else if video {
            "Describe the scene and motion"
        } else {
            "Describe the image"
        })
        .on_edit(|s: &mut Studio| &mut s.ai.managed.prompt)
        .on_key(|s: &mut Studio, event, t: &mut Tx| {
            if event.key == Key::Escape {
                close(s, t);
                true
            } else {
                false
            }
        })
        .build(k)
        .key("generation-prompt");
    let mut body = col()
        .key("generation-scroll")
        .w_full()
        .min_h(0.)
        .grow(1.)
        .gap(9.)
        .scroll(ScrollSpec::default());
    if !repair {
        body = body.child(prompt);
    }
    let mut ops = vec![];
    for op in w
        .catalog
        .items
        .iter()
        .filter_map(Item::op)
        .filter(|o| *o != Operation::Speech && o.video() == video)
    {
        if !ops.contains(&op) {
            ops.push(op);
        }
    }
    let available = if speech {
        w.speech_enabled()
    } else {
        w.access.as_ref().is_some_and(|a| a.can_generate()) && !ops.is_empty()
    };
    if repair && available {
        if f.submitted.is_none() {
            let roles = intent
                .references
                .iter()
                .map(|p| p.role.label())
                .collect::<Vec<_>>()
                .join(", ");
            let instruction = if intent.references.len() == 1 {
                format!("Choose a file for the {} role.", roles.to_lowercase())
            } else {
                format!("Choose files in this order\n{roles}")
            };
            body = body
                .child(note(&intent.prompt, k))
                .child(note(instruction, k));
            if let Some(item) = w.catalog.selected(intent) {
                for (i, input) in f.inputs.iter().enumerate() {
                    body = body.child(reference(s, input, i, &[input.role], item.allow_audio, k));
                }
                if f.inputs.len() < intent.references.len() {
                    body = body.child(key("@ Add reference", "gen-add", k, attach));
                }
            } else {
                body = body.child(note(
                    "The original quality is unavailable. Check the catalog again later.",
                    k,
                ));
            }
        }
    } else if speech && available {
        let names = VOICES.iter().map(|v| v.to_string()).collect();
        body = body
            .child(choice(
                "speech-voice",
                "Voice",
                names,
                VOICES
                    .iter()
                    .position(|v| Some(*v) == intent.voice.as_deref()),
                k,
                |s, i| update(s, |f| f.intent.voice = Some(VOICES[i].to_owned())),
            ))
            .child(note(
                "Only this text and voice go to Emotion. The recording will appear in Media.",
                k,
            ));
    } else if available {
        body = body.child(choice(
            "gen-operation",
            "Action",
            ops.iter().map(|o| o.label().into()).collect(),
            ops.iter().position(|o| o == &intent.capability),
            k,
            move |s, i| {
                update(s, |f| {
                    f.intent.capability = ops[i];
                    f.intent.quality = None;
                    f.reset_options();
                })
            },
        ));
        let models = w
            .catalog
            .items
            .iter()
            .filter(|i| i.op() == Some(intent.capability))
            .collect::<Vec<_>>();
        if models.len() > 1 || models.iter().all(|i| !i.is_default) {
            let titles = models.iter().map(|i| i.quality.clone()).collect::<Vec<_>>();
            let selected = models.iter().position(|i| {
                intent
                    .quality
                    .as_ref()
                    .map_or(i.is_default, |q| *q == i.quality)
            });
            body = body.child(choice(
                "gen-quality",
                "Quality",
                titles.clone(),
                selected,
                k,
                move |s, i| {
                    update(s, |f| {
                        f.intent.quality = Some(titles[i].clone());
                        f.reset_options();
                    })
                },
            ));
        }
        if let Some(item) = w.catalog.selected(intent) {
            body = options(body, f, item, k);
            for (i, input) in f.inputs.iter().enumerate() {
                body = body.child(reference(s, input, i, &item.roles, item.allow_audio, k));
            }
            if f.inputs.len() < item.max_references {
                body = body.child(key("@ Add reference", "gen-add", k, attach));
            }
        }
    } else {
        let why = if matches!(s.account.state, State::Out) {
            "Sign in to generate with Emotion credits. Personal connections stay free."
        } else if w.busy() {
            "Loading your plan and options…"
        } else if w
            .access
            .as_ref()
            .is_some_and(|a| a.plan == "free" && a.manual_credits == 0)
        {
            NEED_CREDITS
        } else {
            w.error
                .as_deref()
                .unwrap_or("Generation is unavailable. Check your plan and supported options.")
        };
        body = body.child(note(why, k)).child(remedy(s, k, "gen-account"));
    }
    if !repair && f.submitted.is_none() && !m.rows.is_empty() {
        let recent = m
            .rows
            .iter()
            .filter(|r| (r.op == Operation::Speech) == speech && r.op.video() == video)
            .collect::<Vec<_>>();
        let keys = recent.iter().map(|r| r.key.clone()).collect::<Vec<_>>();
        if !keys.is_empty() {
            let selected = keys.iter().position(|key| Some(key) == f.recent.as_ref());
            let options = recent
                .iter()
                .enumerate()
                .map(|(i, r)| format!("{} · {} · {:?}", i + 1, r.op.label(), r.phase))
                .collect();
            body = body.child(choice(
                "gen-recent",
                "Recent requests",
                options,
                selected,
                k,
                move |s, i| {
                    if let Some(f) = &mut s.ai.managed.form {
                        f.recent = keys.get(i).cloned();
                    }
                },
            ));
            if let Some(row) = selected.and_then(|i| recent.get(i)) {
                body = body.child(status(s, row, "previous", k));
            }
        }
    }
    let mut policy = None;
    let mut price = if f.busy() {
        "Checking price…"
    } else {
        "Generate"
    }
    .to_owned();
    if let Some(e) = &f.estimate {
        let q = &e.quote;
        body = body.child(note(
            format!(
                "{} quality. {} credits available.",
                q.quality,
                credits(q.available_credits)
            ),
            k,
        ));
        if q.refund_percent < 100 {
            policy = Some(
                note(
                    format!("{}% refund on a billed failure", q.refund_percent),
                    k,
                )
                .key("gen-policy"),
            );
        }
        if repair
            && let Some(old) = f
                .repair
                .as_ref()
                .and_then(|key| m.row(key))
                .and_then(|row| row.terms.as_ref())
            && !old.same_terms(q)
        {
            body = body.child(
                note(
                    format!(
                        "Terms changed. Previously {} credits with a {}% refund.",
                        credits(old.required_credits),
                        old.refund_percent
                    ),
                    k,
                )
                .role("alert"),
            );
        }
        price = format!("Generate for {} credits", credits(q.required_credits));
    }
    if let Some(e) = f.error.as_ref().or(m.error.as_ref())
        && available
    {
        body = body.child(note(e, k).role("alert"));
        if e.contains("credits") || e.contains("Trial") {
            body = body.child(remedy(s, k, "gen-recharge"));
        }
        body = body.child(key("Refresh price", "gen-refresh", k, |s, _| {
            update(s, |_| {})
        }));
    }
    let mut terminal = false;
    if let Some(r) = f.submitted.as_ref().and_then(|id| m.row(id)) {
        body = body.child(status(s, r, "manual", k));
        terminal = matches!(r.phase, Phase::Failed | Phase::Imported);
        price = if terminal { "New request" } else { "Submitted" }.into();
    }
    let generate = Button::new(price)
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Small)
        .disabled(
            !terminal
                && (!available
                    || f.estimate.is_none()
                    || m.busy()
                    || f.submitted.is_some()
                    || intent.prompt != m.prompt.text.trim()),
        )
        .on_press(move |s: &mut Studio, t: &mut Tx| {
            if terminal && repair {
                close(s, t);
                s.open_generation(video, t);
                return;
            }
            if terminal {
                update(s, |_| {});
                t.focus("generation-prompt", false);
                return;
            }
            s.create_manual();
            t.scroll_to_bottom("generation-scroll");
        })
        .build(k)
        .key(if terminal { "gen-again" } else { "gen-create" })
        .w_full();
    Some(
        section(title, k).child(body).children(policy).child(
            row()
                .w_full()
                .gap(4.)
                .center_y()
                .child(key("Back", "gen-back", k, close))
                .child(generate.min_w(0.).grow(1.)),
        ),
    )
}
