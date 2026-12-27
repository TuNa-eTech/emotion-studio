//! The settings rail replaces the project rail while the editor stays mounted in Studio.
mod billing;
mod providers;
mod tools;
mod updates;
mod voice;
mod workspace;
use super::{
    card, icons,
    page::{heading, muted, small, tile},
};
use crate::{
    settings::{Confirm, Section, results},
    studio::Studio,
};
use rune::{El, Icon, PopupItem, PopupMenu, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit};

fn control(k: &Kit) -> El {
    k.focus_ring(k.interactive(row()).focusable(true), 2., 1.)
}
fn btn(id: &str, title: &str, k: &Kit, f: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    Button::new(title.to_owned())
        .variant(ButtonVariant::Outline)
        .on_press(f)
        .build(k)
        .key(id.to_owned())
}
fn line(_: &Kit) -> El {
    row().w_full().center_y().px(16.).py(14.).gap(14.)
}
fn anchor(s: &Studio, name: &'static str, node: El, k: &Kit) -> El {
    let row = node.key(format!("pref-{name}"));
    if s.settings.target == Some(name) {
        row.focusable(true)
            .radius(9.)
            .fill(k.c.icon_accent.alpha(0.10))
            .border(1., k.c.icon_accent)
    } else {
        row
    }
}
fn setting(s: &Studio, name: &'static str, about: El, control: El, k: &Kit) -> El {
    anchor(s, name, line(k), k)
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .gap(4.)
                .child(
                    text(name)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .wrap()
                        .w_full(),
                )
                .child(about),
        )
        .child(control)
}
fn label(s: impl Into<String>, k: &Kit) -> El {
    small(s, k).w_full().wrap().wrap_anywhere()
}
fn group(title: &'static str, rows: Vec<El>, k: &Kit) -> El {
    let mut items = Vec::new();
    for (index, item) in rows.into_iter().enumerate() {
        if index > 0 {
            items.push(
                el().key(format!("divider-{index}"))
                    .w_full()
                    .h(1.)
                    .fill(k.c.border_muted),
            )
        }
        items.push(item);
    }
    col()
        .key(title)
        .w_full()
        .gap(10.)
        .child(heading(title, k))
        .child(
            tile(k)
                .fill(k.c.text_base.alpha(0.028))
                .w_full()
                .children(items),
        )
}
fn note(words: impl Into<String>, k: &Kit) -> El {
    row()
        .gap(9.)
        .w_full()
        .child(icon(&icons::LOCK, 16.).color(k.c.icon_accent))
        .child(muted(words, k).min_w(0.).grow(1.))
}
fn glyph(section: Section) -> Option<&'static Icon> {
    use Section::*;
    Some(match section {
        General => &icons::SETTINGS,
        Billing => &icons::WALLET,
        Editing => &icons::BLADE,
        Export => &icons::EXPORT,
        Storage => &icons::FOLDER,
        Shortcuts => &icons::RULES,
        Agents => &icons::TERMINAL,
        Models => &icons::COMPUTER,
        Voice => &icons::SPEAKER,
        About => return None,
    })
}
fn search(s: &Studio, k: &Kit) -> El {
    let search = rune_kit::TextInput::new(&s.settings.search)
        .width(None)
        .large()
        .label("Search settings")
        .placeholder("Search settings")
        .leading_icon(&icons::SEARCH)
        .on_edit(|s: &mut Studio| &mut s.settings.search)
        .on_submit(Studio::pick_result)
        .on_key(|s: &mut Studio, event, tx| s.settings_key(event, tx));
    let search = if s.settings.search.text.is_empty() {
        search
    } else {
        search.clear_button()
    };
    search.build(k).key("search-settings")
}
fn nav(s: &Studio, wide: bool, short: bool, k: &Kit) -> El {
    let mut list = col()
        .key("settings-nav")
        .role("navigation")
        .label("Settings sections")
        .w_full()
        .min_h(0.)
        .grow(1.)
        .scroll(ScrollSpec::default())
        .gap(3.);
    for section in Section::ALL {
        if let Some(title) = match section {
            Section::General => Some("WORKSPACE"),
            Section::Agents => Some("AI & TOOLS"),
            Section::About => Some("APPLICATION"),
            _ => None,
        } {
            list = list.child(
                small(title, k)
                    .key(title)
                    .px(11.)
                    .pt(if short { 6. } else { 17. })
                    .pb(4.),
            );
        }
        let on = section == s.settings.section && s.settings.search.text.trim().is_empty();
        let entry = rune_kit::SidebarRow::new(section.title());
        let entry = match glyph(section) {
            Some(icon) => entry.icon(icon),
            None => entry.avatar(super::logo(16.)),
        }
        .selected(on)
        .height(if short { 31. } else { 40. })
        .on_select(move |s: &mut Studio, t| s.visit_settings(section, None, t))
        .build(k)
        .key(format!("nav-{section:?}"));
        list = list.child(entry);
    }
    col()
        .key("settings-sidebar")
        .h_full()
        .w(if wide { 218. } else { 182. })
        .pt(6.)
        .gap(10.)
        .child(search(s, k))
        .child(list)
        .children((!short).then(|| {
            row()
                .gap(8.)
                .px(10.)
                .h(32.)
                .center_y()
                .child(icon(&icons::COMPUTER, 17.).color(k.c.text_muted))
                .child(small("On this device", k))
        }))
}
fn choice(s: &Studio, k: &Kit) -> El {
    row()
        .w_full()
        .h(38.)
        .gap(10.)
        .center_y()
        .child(col().grow(1.).min_w(0.).child(search(s, k)))
        .child(btn(
            "settings-menu",
            &format!("{}  ▾", s.settings.section.title()),
            k,
            |s, t| {
                let menu = PopupMenu::new().items(Section::ALL.map(|section| {
                    PopupItem::new(section.title(), section.title())
                        .checked(section == s.settings.section)
                }));
                t.popup_menu(menu, "settings-menu", |s: &mut Studio, key, t| {
                    if let Some(section) = Section::ALL
                        .into_iter()
                        .find(|section| Some(section.title()) == key)
                    {
                        s.visit_settings(section, None, t)
                    }
                });
            },
        ))
}
fn matches(s: &Studio, k: &Kit) -> Vec<El> {
    let hits = results(&s.settings.search.text);
    if hits.is_empty() {
        return vec![muted(
            "No settings found. Try “voice”, “4K” or “captions”.",
            k,
        )];
    }
    let mut list = col().w_full().gap(5.);
    for (i, item) in hits.into_iter().enumerate() {
        let hit = rune_kit::ListRow::new(item.1)
            .key(format!("setting-result-{i}"))
            .leading(match glyph(item.0) {
                Some(g) => icon(g, 17.).color(k.c.text_muted),
                None => super::logo(16.),
            })
            .trailing_accessory(small(item.0.title(), k).color(k.c.icon_accent))
            .selected(s.settings.marked == i)
            .on_press(move |s: &mut Studio, t: &mut Tx| s.visit_settings(item.0, Some(item.1), t))
            .build(k);
        list = list.child(hit);
    }
    vec![list]
}
pub fn view(s: &Studio, (width, height): (f32, f32), k: &Kit, over: &mut Vec<El>) -> El {
    use Section::*;
    let wide = width >= 1040.;
    let narrow = width < 760.;
    let short = height <= 660.;
    let room = width
        - 28.
        - if narrow {
            0.
        } else if wide {
            232.
        } else {
            196.
        };
    let pad = ((room - 820.) / 2.).max(if wide { 38. } else { 20. });
    let inner = room - 2. * pad;
    let sec = s.settings.section;
    let filtering = !s.settings.search.text.trim().is_empty();
    let (title, desc) = if filtering {
        ("Search results", "Select a result to reveal the setting.")
    } else {
        (sec.title(), sec.description())
    };
    let rows = if filtering {
        matches(s, k)
    } else {
        match sec {
            Billing => billing::content(s, k),
            Agents => tools::agents(s, k),
            Models => tools::models(s, k),
            Voice => providers::content(s, k, over),
            _ => workspace::content(s, inner, k),
        }
    };
    let offset = s.settings.offsets[sec as usize].clone();
    let mut body = col()
        .key(if filtering {
            "settings-results".into()
        } else {
            sec.scope()
        })
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(pad)
        .py(if short { 21. } else { 38. })
        .gap(if short { 18. } else { 26. })
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .gap(6.)
                .child(text(title).font(super::page::title(k)).color(k.c.text_base))
                .child(muted(desc, k).w_full()),
        );
    if !filtering {
        body = body.on_scroll_offset(move |p| offset.set(p.offset[1]))
    }
    let mut page = card("page", k)
        .label("Settings")
        .min_h(0.)
        .min_w(0.)
        .grow(1.);
    if !s.settings.failed.is_empty() {
        page = page.child(
            line(k)
                .child(
                    label(
                        "Could not save changes. They only apply to this session.",
                        k,
                    )
                    .min_w(0.)
                    .grow(1.)
                    .color(k.c.danger.fg),
                )
                .child(btn("retry-settings", "Retry", k, |s, _| {
                    s.retry_preferences()
                })),
        )
    }
    let page = page.child(body.children(rows));
    confirm(s, k, over);
    let outer = if narrow {
        col().child(choice(s, k))
    } else {
        row().child(nav(s, wide, short, k))
    };
    outer
        .key("body")
        .w_full()
        .min_h(0.)
        .grow(1.)
        .px(14.)
        .pb(14.)
        .gap(14.)
        .child(page)
}

fn confirm(s: &Studio, k: &Kit, over: &mut Vec<El>) {
    let Some(action) = s.settings.confirm else {
        return;
    };
    let (title, desc, ok) = match action {
        Confirm::Layout => (
            "Reset panel layout?",
            "Restore the sizes and visibility of editor panels. Project edits and chat history stay intact.".into(),
            "Reset layout",
        ),
        Confirm::Speech => (
            "Generate a voice preview?",
            format!(
                "Send this sample to ElevenLabs using {} and {}. One request will use credits.\n\n{}",
                s.chat.choice.access.model_name(),
                s.chat.choice.access.voice_name(),
                s.chat.local.eleven.sample.text.trim()
            ),
            "Generate & play",
        ),
        #[cfg(target_os = "macos")]
        Confirm::MoveKey => (
            "Move the ElevenLabs key?",
            "Studio will check the key with ElevenLabs and encrypt it on this device. The Keychain entry will be deleted only after Studio verifies the local copy.".into(),
            "Move key",
        ),
        Confirm::RemoveKey => (
            "Remove the ElevenLabs key?",
            "Delete the encrypted API key and its local encryption key. Your voice settings will be kept.".into(),
            "Remove key",
        ),
        Confirm::Forget(i) => (
            "Forget this model?",
            format!("Disconnect {}. Its file stays on disk and Studio will skip it on startup.", crate::models::MODELS[i].label),
            "Forget",
        ),
        Confirm::Cache => ("Clear generated previews?", s.settings.disk.review(), "Clear previews"),
        Confirm::Licenses => (
            "Open-source licenses",
            concat!("Phosphor Icons\n\n", include_str!("../../assets/phosphor/LICENSE"), "\n\nInter\n\n",include_str!("../../../render/assets/Inter-OFL.txt")).to_string(),
            "Done",
        ),
    };
    let close = move |s: &mut Studio| {
        s.settings.confirm = None;
        s.settings.after_dialog = Some(match action {
            Confirm::Layout => "reset-layout".into(),
            Confirm::Speech => "preview-voice".into(),
            #[cfg(target_os = "macos")]
            Confirm::MoveKey => "move-key".into(),
            Confirm::RemoveKey => "remove-key".into(),
            Confirm::Cache => "review-cache".into(),
            Confirm::Licenses => "licenses".into(),
            Confirm::Forget(i) => format!("forget-{}", crate::models::MODELS[i].name),
        });
    };
    let cancel = btn("settings-cancel", "Cancel", k, move |s, _| close(s));
    let accept = Button::new(ok)
        .variant(ButtonVariant::Contrast)
        .on_press(move |s: &mut Studio, _: &mut Tx| {
            close(s);
            match action {
                Confirm::Layout => {
                    s.panels = Default::default();
                    s.save_panels()
                }
                Confirm::Speech => s.service_action(crate::services::ServiceAction::Preview),
                #[cfg(target_os = "macos")]
                Confirm::MoveKey => s.service_action(crate::services::ServiceAction::MoveKey),
                Confirm::RemoveKey => s.service_action(crate::services::ServiceAction::Remove),
                Confirm::Forget(i) => {
                    s.forget_model(i);
                    s.settings.after_dialog =
                        Some(format!("choose-{}", crate::models::MODELS[i].name));
                }
                Confirm::Cache => {
                    s.scan_storage(true);
                    s.settings.after_dialog = Some("nav-Storage".into())
                }
                Confirm::Licenses => {}
            }
        })
        .build(k)
        .key("settings-confirm");
    Dialog::new("settings-dialog", title)
        .open(true)
        .width(490.)
        .height(if action == Confirm::Licenses {
            400.
        } else {
            248.
        })
        .body_scrollable(false)
        .body_padded(false)
        .on_close(close)
        .child(
            col()
                .w_full()
                .h_full()
                .padding(16.)
                .gap(12.)
                .child(
                    col()
                        .key("settings-dialog-text")
                        .scroll(ScrollSpec::default())
                        .w_full()
                        .grow(1.)
                        .min_h(0.)
                        .child(muted(desc, k).w_full().wrap().wrap_anywhere()),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.)
                        .child(el().grow(1.))
                        .children((action != Confirm::Licenses).then_some(cancel))
                        .child(accept),
                ),
        )
        .build(k, over)
}
