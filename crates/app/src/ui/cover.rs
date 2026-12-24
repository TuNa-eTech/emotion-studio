//! What surrounds the stage while it shows the cover: things to add above it, and the frame of
//! the video below it.

use rune::{El, Icon, PopupItem, PopupMenu, Tx, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use super::icons;
use super::media_tools::action;
use super::page::small;
use crate::abilities::Ability;
use crate::canvas::timecode;
use crate::cover_actions::is_picture;
use crate::importer::Then;
use crate::studio::Studio;

/// From this width there is a button for each thing to add, below it one with a menu.
const BUTTONS: f32 = 300.0;
/// From this width the buttons below have their names.
const NAMED: f32 = 400.0;
/// Pictures the menu lists. The media panel has them all.
const PICTURES: usize = 12;

/// The buttons that add something to the cover.
pub fn tools(s: &Studio, width: f32, k: &Kit) -> Vec<El> {
    if s.chat.is_working() {
        return Vec::new();
    }
    if width < BUTTONS {
        return vec![action(
            "cover-add",
            "Add to the cover",
            &icons::PLUS,
            k,
            add,
        )];
    }
    let button = |key, help, glyph: &'static Icon, press: fn(&mut Studio, &mut Tx)| {
        action(key, help, glyph, k, press)
    };
    vec![
        button("cover-text", "Add text", &icons::TEXT, |s, _| {
            s.add_cover_text();
        }),
        button("cover-shape", "Add a shape", &icons::RECTANGLE, |_, tx| {
            tx.popup_menu(shapes(), "cover-shape", picked);
        }),
        button(
            "cover-picture",
            "Add a picture",
            &icons::SCREENSHOT,
            |s, tx| {
                tx.popup_menu(pictures(s), "cover-picture", picked);
            },
        ),
        button(
            "cover-ask",
            "Ask your agent for a cover",
            &icons::CHAT,
            |s, tx| s.ask_for(Ability::Cover, tx),
        ),
    ]
}

fn add(s: &mut Studio, tx: &mut Tx) {
    let menu = PopupMenu::new()
        .item(PopupItem::new("text", "Text"))
        .submenu("Shape", shapes())
        .submenu("Picture", pictures(s))
        .separator()
        .item(PopupItem::new("ask", "Ask your agent"));
    tx.popup_menu(menu, "cover-add", picked);
}

fn shapes() -> PopupMenu {
    PopupMenu::new()
        .item(PopupItem::new("box", "Rectangle"))
        .item(PopupItem::new("glow", "Glow"))
}

/// The project's newest pictures, and a way to bring in another.
fn pictures(s: &Studio) -> PopupMenu {
    let project = s.history.project();
    let assets = project.assets.iter().rev().filter(is_picture);
    let item = |a: &emotion_project::Asset| {
        PopupItem::new(format!("asset-{}", a.id), a.name.clone())
            .enabled(!s.media.is_missing(&a.id))
    };
    PopupMenu::new()
        .items(assets.take(PICTURES).map(item))
        .separator()
        .item(PopupItem::new("import", "Import…"))
}

fn picked(s: &mut Studio, key: Option<&str>, tx: &mut Tx) {
    match key {
        Some("text") => s.add_cover_text(),
        Some("box") => s.add_cover_box(),
        Some("glow") => s.add_cover_glow(),
        Some("ask") => s.ask_for(Ability::Cover, tx),
        Some("import") => s.choose_media(Then::Cover, tx),
        Some(key) => {
            if let Some(asset) = key.strip_prefix("asset-") {
                s.add_cover_picture(asset);
            }
        }
        None => {}
    }
}

/// Which frame of the video is under the layers, and what else is done with the whole cover.
pub fn bar(s: &Studio, width: f32, height: f32, k: &Kit) -> El {
    let project = s.history.project();
    let made = project.cover.is_some();
    let working = s.chat.is_working();
    let same = made && s.playhead() == s.cover.frame;
    let named = width >= NAMED;
    let step = |key, help, glyph, by| {
        action(key, help, glyph, k, move |s: &mut Studio, _: &mut Tx| {
            s.step_cover(by);
        })
    };
    let (name, help) = match made {
        true => ("Use playhead", "Use the frame at the timeline's playhead"),
        false => ("Use this frame", "Make a cover from this frame"),
    };
    let take = match named {
        true => Button::new(name)
            .variant(match made {
                true => ButtonVariant::Ghost,
                false => ButtonVariant::Neutral,
            })
            .control_size(ControlSize::Small)
            .help(help)
            .disabled(same || working)
            .on_press(|s: &mut Studio, _: &mut Tx| s.use_playhead_frame())
            .build(k)
            .key("cover-playhead"),
        false => action("cover-playhead", help, &icons::CHECK, k, |s, _| {
            s.use_playhead_frame();
        }),
    };
    let (glyph, words) = match s.hides_text() {
        true => (&icons::EYE_OFF, "Show the video's text"),
        false => (&icons::EYE, "Hide the video's text"),
    };
    row()
        .key("cover-bar")
        .role("toolbar")
        .label("Cover")
        .w_full()
        .h(height)
        .px(if width < 270.0 { 4.0 } else { 8.0 })
        .gap(2.0)
        .center_y()
        .child(step(
            "cover-back",
            "Back one frame (,)",
            &icons::PREVIOUS,
            -1,
        ))
        .child(step(
            "cover-forward",
            "Forward one frame (.)",
            &icons::NEXT,
            1,
        ))
        .children((width >= 220.0).then(|| {
            text(timecode(s.cover.frame, project.fps))
                .key("cover-time")
                .w(56.0)
                .pl(4.0)
                .font(k.ty.small)
                .color(k.c.text_base)
                .live_text(&s.canvas.clock)
        }))
        .children((width >= 480.0 && !made).then(|| small("No cover yet", k)))
        .child(el().grow(1.0))
        .child(take)
        .child(action("cover-video-text", words, glyph, k, |s, _| {
            s.toggle_video_text();
        }))
        .children(made.then(|| {
            let save = |s: &mut Studio, tx: &mut Tx| s.save_cover(tx);
            action(
                "cover-save",
                "Save the cover as a picture",
                &icons::EXPORT,
                k,
                save,
            )
        }))
        .child(action(
            "cover-more",
            "Cover options",
            &icons::MORE,
            k,
            options,
        ))
}

fn options(s: &mut Studio, tx: &mut Tx) {
    let made = s.history.project().cover.is_some() && !s.chat.is_working();
    let zoomed = s.canvas.zoom != 1.0;
    let menu = PopupMenu::new()
        .item(PopupItem::new("fit", "Fit · 0").enabled(zoomed))
        .item(PopupItem::new("grid", "Grid").checked(s.canvas.look.grid))
        .separator()
        .item(PopupItem::new("remove", "Remove cover").enabled(made));
    tx.popup_menu(menu, "cover-more", |s: &mut Studio, key, _| match key {
        Some("fit") => s.canvas.reset_view(),
        Some("grid") => s.set_look(|look| look.grid ^= true),
        Some("remove") => s.remove_cover(),
        _ => {}
    });
}
