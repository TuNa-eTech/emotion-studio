//! The preview panel's tabs, and the two that show what goes with the video when it is posted.

use emotion_project::{Limit, Post, Size};
use rune::{El, Key, KeyEvent, PopupItem, PopupMenu, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{
    ButtonVariant, ControlSize, CopyButton, IconButton, IconButtonVariant, Kit, SegmentedControl,
    TextArea, TextInput,
};

use super::page::{muted, nothing, small};
use super::{icons, sidebar::picture};
use crate::canvas::timecode;
use crate::post::{Field, Part, Tab};
use crate::studio::Studio;

/// From this width the tabs have their names beside the tools of the video.
const NAMED: f32 = 412.0;
/// From this width the tabs are three icons, below it one button.
const ROW: f32 = 320.0;
/// From this width the preview is beside the fields.
const BESIDE: f32 = 400.0;
/// From this width all three buttons that copy fit side by side.
const BUTTONS: f32 = 360.0;
const ACTIONS: f32 = 44.0;
/// A line of the description, and the height of all around it when the preview is beside it.
const LINE: f32 = 17.55;
const AROUND: f32 = 172.0;

pub fn tabs(s: &Studio, width: f32, k: &Kit) -> El {
    let now = s.post.tab;
    let glyphs = [&icons::DEMO, &icons::MEDIA, &icons::TEXT];
    if width < ROW {
        return IconButton::new(glyphs[now as usize])
            .variant(IconButtonVariant::Ghost)
            .side(26.0)
            .help(format!("{} · choose what to show", now.name()))
            .on_press(choose)
            .build(k)
            .key("preview-tabs")
            .label(format!("Preview panel: {}", now.name()));
    }
    let names = Tab::ALL.map(Tab::name);
    let tabs = SegmentedControl::new(&names, Some(now as usize))
        .as_tabs()
        .label("Preview panel")
        .key("preview-tabs")
        .on_pick(|s: &mut Studio, i, _| s.show_tab(Tab::ALL[i]));
    let tabs = (0..).zip(Tab::ALL).fold(tabs, |tabs, (i, tab)| {
        tabs.segment_key(i, format!("tab-{}", tab.name().to_lowercase()))
    });
    let tabs = match width >= NAMED {
        true => tabs.width(Some(183.0)),
        false => tabs
            .icons(&glyphs.map(Some))
            .icon_only(true)
            .segment_size(28.0, 28.0),
    };
    tabs.build(k).mr(6.0)
}

fn choose(s: &mut Studio, tx: &mut Tx) {
    let menu = PopupMenu::new().items(
        Tab::ALL.map(|tab| PopupItem::new(tab.name(), tab.name()).checked(tab == s.post.tab)),
    );
    tx.popup_menu(menu, "preview-tabs", |s: &mut Studio, picked, _| {
        if let Some(tab) = Tab::ALL.into_iter().find(|t| Some(t.name()) == picked) {
            s.show_tab(tab);
        }
    });
}

pub fn cover(k: &Kit) -> El {
    col()
        .key("cover")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .padding(16.0)
        .child(nothing(
            &icons::MEDIA,
            "The cover is not ready yet",
            "Soon you pick a frame of the video here and put a title over it.",
            k,
        ))
}

pub fn view(s: &Studio, [width, height]: [f32; 2], k: &Kit) -> El {
    let post = &s.history.project().post;
    let beside = width >= BESIDE;
    let working = s.chat.is_working();
    let side = if beside { 16.0 } else { 12.0 };
    let lines = match beside && !working {
        true => ((height - ACTIONS - AROUND) / LINE).max(4.0) as usize,
        false => 6,
    };
    let near = |part| (width < BUTTONS).then(|| copy(s, post, part, false, k));
    let form = col()
        .key("post-form")
        .min_w(0.0)
        .gap(12.0)
        .children(working.then(|| muted("The agent is editing the project.", k).key("post-locked")))
        .child(named("Title", title(s, working, k), near(Part::Title), k))
        .child(named(
            "Description",
            description(s, lines, working, k),
            near(Part::Description),
            k,
        ))
        .child(limits(post, k));
    let room = width - 2.0 * side;
    let body = match beside {
        true => row()
            .items_start()
            .gap(20.0)
            .child(form.grow(1.0))
            .child(card(s, post, (width * 0.34).clamp(140.0, 200.0), k)),
        false => col()
            .gap(16.0)
            .child(form.w_full())
            .child(card(s, post, room.min(260.0), k)),
    };
    col()
        .key("post")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            col()
                .key("post-body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .px(side)
                .pb(16.0)
                .pt(4.0)
                .child(body.w_full()),
        )
        .child(actions(s, post, width, k))
}

/// A field below its name, which can have a button beside it.
fn named(name: &'static str, field: El, button: Option<El>, k: &Kit) -> El {
    let name = text(name)
        .grow(1.0)
        .font(k.ty.small)
        .color(k.c.text_base)
        .a11y_hidden();
    col()
        .w_full()
        .gap(6.0)
        .child(row().w_full().center_y().child(name).children(button))
        .child(
            field
                .fill(k.c.page)
                .border(1.0, k.c.border_base)
                .radius(7.0),
        )
}

fn title(s: &Studio, working: bool, k: &Kit) -> El {
    TextInput::new(&s.post.title)
        .width(None)
        .label("Post title")
        .placeholder("What the video is about")
        .read_only(working)
        .on_edit(|s: &mut Studio| &mut s.post.title)
        .on_change(|s: &mut Studio, _: &mut Tx| s.write_post(Field::Title))
        .on_submit(|_: &mut Studio, tx: &mut Tx| tx.focus("post-description", false))
        .on_focus_change(|s: &mut Studio, focused, _| leave(s, focused))
        .on_key(escape)
        .build(k)
        .key("post-title")
}

fn description(s: &Studio, lines: usize, working: bool, k: &Kit) -> El {
    TextArea::new(&s.post.description)
        .auto_grow(lines, lines)
        .scroll_bar(true)
        .return_inserts_newline(true)
        .width(None)
        .label("Post description")
        .placeholder("Say more, and add links and hashtags")
        .read_only(working)
        .on_edit(|s: &mut Studio| &mut s.post.description)
        .on_change(|s: &mut Studio, _: &mut Tx| s.write_post(Field::Description))
        .on_focus_change(|s: &mut Studio, focused, _| leave(s, focused))
        .on_key(escape)
        .build(k)
        .key("post-description")
}

fn leave(s: &mut Studio, focused: bool) {
    if !focused {
        s.post.stop_typing();
    }
}

/// Escape gives the keys back to the editor.
fn escape(_: &mut Studio, event: &KeyEvent, tx: &mut Tx) -> bool {
    let leaves = event.key == Key::Escape;
    if leaves {
        tx.blur();
    }
    leaves
}

/// How much of what each network takes is used.
fn limits(post: &Post, k: &Kit) -> El {
    col()
        .key("post-limits")
        .w_full()
        .gap(4.0)
        .children(post.limits().map(|limit| {
            let color = match limit.over() {
                0 => k.c.text_muted,
                _ => k.c.danger.fg,
            };
            row()
                .w_full()
                .gap(8.0)
                .child(small(limit.name, k).grow(1.0).min_w(0.0).truncate())
                .child(small(share(&limit), k).color(color))
        }))
}

/// `1,234 / 5,000`, and by how much that is too much.
fn share(limit: &Limit) -> String {
    let share = format!("{} / {}", number(limit.used), number(limit.most));
    match limit.over() {
        0 => share,
        over => format!("{} over · {share}", number(over)),
    }
}

/// With a comma before every three digits.
fn number(n: usize) -> String {
    match n {
        0..1000 => n.to_string(),
        _ => format!("{},{:03}", number(n / 1000), n % 1000),
    }
}

/// Roughly how the post looks in a feed.
fn card(s: &Studio, post: &Post, width: f32, k: &Kit) -> El {
    let project = s.history.project();
    let [w, h] = project.size.pixels();
    let inner = width - 2.0;
    // A vertical video is not shown whole in a feed either.
    let height = match project.size {
        Size::Portrait => inner,
        _ => inner * h as f32 / w as f32,
    };
    let badge = el()
        .absolute(inner - 44.0, height - 24.0)
        .size(38.0, 18.0)
        .center()
        .radius(4.0)
        .fill(rune::Color::BLACK.alpha(0.72))
        .child(
            text(timecode(project.duration, project.fps))
                .font(k.ty.small)
                .color(rune::Color::WHITE),
        );
    let words = |words: &str, none: &'static str, font, color| {
        let words = words.trim();
        let (words, color) = match words.is_empty() {
            true => (none, k.c.text_muted),
            false => (words, color),
        };
        text(words.to_owned())
            .w_full()
            .wrap()
            .max_lines(3)
            .font(font)
            .color(color)
    };
    col()
        .key("post-preview")
        .role("group")
        .label("Post preview")
        .w(width)
        .gap(6.0)
        .child(small("Preview", k).color(k.c.text_base))
        .child(
            col()
                .w_full()
                .radius(10.0)
                .clip_rounded(10.0)
                .border(1.0, k.c.border_muted)
                .child(
                    el().size(inner, height)
                        .child(picture(s, &s.projects.open, [inner, height], 0.0))
                        .child(badge),
                )
                .child(
                    col()
                        .w_full()
                        .padding(10.0)
                        .gap(4.0)
                        .child(words(&post.title, "Title", k.ty.ui_medium, k.c.text_base))
                        .child(words(
                            &post.description,
                            "Description",
                            k.ty.small,
                            k.c.text_muted,
                        )),
                ),
        )
}

fn actions(s: &Studio, post: &Post, width: f32, k: &Kit) -> El {
    let button = |part| copy(s, post, part, true, k);
    let wide = width >= BUTTONS;
    row()
        .key("post-actions")
        .role("toolbar")
        .label("Copy the post")
        .w_full()
        .h(ACTIONS)
        .px(8.0)
        .gap(4.0)
        .center_y()
        .children(wide.then(|| button(Part::Title)))
        .children(wide.then(|| button(Part::Description)))
        .child(el().grow(1.0))
        .child(button(Part::Both))
}

/// A button that copies a part of the post, with its name or as an icon.
fn copy(s: &Studio, post: &Post, part: Part, named: bool, k: &Kit) -> El {
    let (key, name, variant) = match part {
        Part::Title => ("copy-title", "Copy title", ButtonVariant::Ghost),
        Part::Description => ("copy-description", "Copy description", ButtonVariant::Ghost),
        Part::Both => ("copy-both", "Copy both", ButtonVariant::Neutral),
    };
    let i = part as usize;
    let button = CopyButton::lazy(move |s: &mut Studio| {
        Some(part.of(&s.history.project().post)).filter(|words| !words.is_empty())
    })
    .bind(&s.post.copied[i], move |s: &mut Studio| {
        &mut s.post.copied[i]
    })
    .show_label(named)
    .label(name)
    .copied_label("Copied")
    .variant(variant)
    .control_size(ControlSize::Small)
    .disabled(part.of(post).is_empty());
    let button = if named { button } else { button.help(name) };
    button.build(k).key(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_grouped_and_say_what_is_too_much() {
        assert_eq!(
            [0, 999, 1000, 12_034, 1_000_000].map(number),
            ["0", "999", "1,000", "12,034", "1,000,000"]
        );
        let limit = |used| Limit {
            name: "",
            used,
            most: 2200,
        };
        assert_eq!(share(&limit(2200)), "2,200 / 2,200");
        assert_eq!(share(&limit(2212)), "12 over · 2,212 / 2,200");
    }
}
