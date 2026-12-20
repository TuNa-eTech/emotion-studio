//! Pages for what the app cannot do yet. They show what will be there; their buttons are off.

use rune::{Color, El, Icon, col, el, icon, row, text};
use rune_kit::{Kit, SegmentedControl, TextInput};

use super::icons;
use super::page::{
    GAP, grid, heading, idle, muted, not_yet, nothing, page, room, small, tile, title,
};
use crate::calendar::today;
use crate::pages::Page;
use crate::studio::Studio;

/// What a page is about: an icon, a name and what it is for.
type Part = (&'static Icon, &'static str, &'static str);

fn parts(parts: &[Part], room: f32, k: &Kit) -> El {
    grid(room, 220.0, parts.len(), |i, width| {
        let (glyph, title, hint) = parts[i];
        tile(k)
            .key(title)
            .w(width)
            .h(136.0)
            .padding(16.0)
            .gap(4.0)
            .child(icon(glyph, 18.0).color(k.c.text_muted).a11y_hidden())
            .child(heading(title, k).mt(6.0))
            .child(small(hint, k).wrap())
    })
}

pub fn brand_kits(s: &Studio, width: f32, k: &Kit) -> El {
    let site = TextInput::new(&s.pages.site)
        .label("Your website")
        .placeholder("yoursite.com")
        .leading_icon(&icons::GLOBE)
        .width(Some(300.0))
        .on_edit(|s: &mut Studio| &mut s.pages.site)
        .build(k)
        .key("site");
    let swatches = [0x4f46e5, 0x0ea5e9, 0x10b981, 0xf59e0b, 0xef4444];
    let swatches = swatches.map(|color| {
        el().size(28.0, 28.0)
            .radius(8.0)
            .fill(Color::srgb(color))
            .a11y_hidden()
    });
    let start =
        tile(k)
            .w_full()
            .padding(24.0)
            .gap(14.0)
            .child(
                row()
                    .w_full()
                    .gap(16.0)
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(4.0)
                            .child(heading("Every video in your brand", k))
                            .child(muted(
                                "Paste your website. The app finds your colors, fonts and logo.",
                                k,
                            )),
                    )
                    .child(row().gap(6.0).children(swatches)),
            )
            .child(row().gap(8.0).center_y().child(site).child(idle(
                "Read website",
                "read-site",
                k,
            )))
            .child(small(
                "No website? Bring your logo, fonts, colors and files.",
                k,
            ));
    const PARTS: [Part; 6] = [
        (&icons::LOGO, "Logos", "The main logo and its other forms."),
        (&icons::BRAND, "Colors", "Each with its name and its job."),
        (
            &icons::TEXT,
            "Text styles",
            "Fonts for titles, text and captions.",
        ),
        (&icons::MUSIC, "Audio", "Stings, music and voices."),
        (
            &icons::SCREENSHOT,
            "Screenshots",
            "Pictures of your product.",
        ),
        (
            &icons::RULES,
            "Rules",
            "What a video must always or never do.",
        ),
    ];
    let inside = col()
        .w_full()
        .gap(12.0)
        .child(heading("What a kit holds", k))
        .child(parts(&PARTS, room(width), k));
    page(
        Page::BrandKits,
        "Colors, fonts and logos the agent uses in your videos.",
        vec![idle("New brand kit", "new-kit", k)],
        vec![
            not_yet("This page is a design. No kit can be made or used yet.", k),
            start,
            inside,
        ],
        width,
        k,
    )
}

pub fn creative_dna(width: f32, k: &Kit) -> El {
    const PARTS: [Part; 5] = [
        (&icons::EYE, "Visual guides", "The look you come back to."),
        (&icons::BRAND, "Colors", "Palettes that feel like you."),
        (&icons::TEXT, "Typography", "Typefaces and how they move."),
        (
            &icons::DEMO,
            "Video references",
            "Videos whose style you like.",
        ),
        (
            &icons::SPARKLE,
            "Lessons",
            "What the agent learned from your edits.",
        ),
    ];
    let inside = col()
        .w_full()
        .gap(12.0)
        .child(heading("What it is made of", k))
        .child(parts(&PARTS, room(width), k));
    page(
        Page::CreativeDna,
        "Your own style, so that every video looks like you made it.",
        vec![idle("New Creative DNA", "new-dna", k)],
        vec![
            not_yet("This page is a design. The agent does not use it yet.", k),
            nothing(
                &icons::DNA,
                "No Creative DNA yet",
                "Collect what you like, and the agent follows it in new videos.",
                k,
            ),
            inside,
        ],
        width,
        k,
    )
}

pub fn inspirations(s: &Studio, width: f32, k: &Kit) -> El {
    const KINDS: [Part; 6] = [
        (&icons::SPARKLE, "Openers", "The first three seconds."),
        (
            &icons::DEMO,
            "Product demos",
            "Showing how something works.",
        ),
        (
            &icons::SPEAKER,
            "Talking heads",
            "One person and what they say.",
        ),
        (
            &icons::CAPTIONS,
            "Captions",
            "Words that move with the voice.",
        ),
        (
            &icons::MUSIC,
            "Cut to music",
            "Pictures that follow the beat.",
        ),
        (&icons::AD, "Ads", "Short, with one thing to do."),
    ];
    let link = TextInput::new(&s.pages.link)
        .label("Paste a link")
        .placeholder("Paste a link to a video")
        .leading_icon(&icons::BOOKMARK)
        .width(Some(270.0))
        .on_edit(|s: &mut Studio| &mut s.pages.link)
        .build(k)
        .key("link");
    let which = SegmentedControl::new(&["Library", "Saved"], Some(s.pages.saved.into()))
        .key("which-ideas")
        .label("Which inspirations")
        .width(Some(160.0))
        .on_pick(|s: &mut Studio, i, _| s.pages.saved = i == 1)
        .build(k);
    let tools = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(link)
        .child(idle("Save", "save-link", k))
        .child(el().grow(1.0))
        .child(which);
    let content = match s.pages.saved {
        true => nothing(
            &icons::BOOKMARK,
            "Nothing saved yet",
            "Videos you save show up here, ready to use as a reference.",
            k,
        ),
        false => parts(&KINDS, room(width), k),
    };
    page(
        Page::Inspirations,
        "Videos worth learning from, for you and the agent.",
        vec![idle("New folder", "new-ideas-folder", k)],
        vec![
            not_yet("This page is a design. Links are not read or kept yet.", k),
            tools,
            content,
        ],
        width,
        k,
    )
}

pub fn publish(s: &Studio, width: f32, k: &Kit) -> El {
    let which = SegmentedControl::new(
        &["Calendar", "Performance"],
        Some(s.pages.performance.into()),
    )
    .key("publish-view")
    .label("Publish view")
    .width(Some(240.0))
    .on_pick(|s: &mut Studio, i, _| s.pages.performance = i == 1)
    .build(k);
    let content = match s.pages.performance {
        true => performance(room(width), k),
        false => calendar(s, room(width), k),
    };
    page(
        Page::Publish,
        "Finished videos, straight to your channel.",
        vec![idle("Connect YouTube", "connect", k)],
        vec![
            not_yet(
                "This page is a design. Export a video and upload it yourself for now.",
                k,
            ),
            row().w_full().child(which),
            content,
        ],
        width,
        k,
    )
}

fn performance(room: f32, k: &Kit) -> El {
    const NUMBERS: [&str; 6] = [
        "Views",
        "Watch time",
        "Subscribers",
        "Likes",
        "Comments",
        "Shares",
    ];
    let numbers = grid(room, 150.0, NUMBERS.len(), |i, width| {
        tile(k)
            .key(NUMBERS[i])
            .w(width)
            .padding(16.0)
            .gap(4.0)
            .child(small(NUMBERS[i], k))
            .child(text("–").font(title(k)).color(k.c.text_muted))
    });
    col().w_full().gap(GAP).child(numbers).child(nothing(
        &icons::PUBLISH,
        "Nothing published yet",
        "Numbers show up here once a video is on your channel.",
        k,
    ))
}

fn calendar(s: &Studio, room: f32, k: &Kit) -> El {
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let month = s.pages.month;
    let (this, today) = today();
    let turn = |glyph, help, key: &'static str, by: i64| {
        rune_kit::IconButton::new(glyph)
            .variant(rune_kit::IconButtonVariant::Ghost)
            .side(28.0)
            .help(help)
            .on_press(move |s: &mut Studio| s.pages.month = s.pages.month.later(by))
            .build(k)
            .key(key)
    };
    let head = row()
        .w_full()
        .gap(4.0)
        .center_y()
        .child(
            text(month.name())
                .grow(1.0)
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(turn(&icons::LEFT, "Previous month", "month-before", -1))
        .child(
            rune_kit::Button::new("Today")
                .variant(rune_kit::ButtonVariant::Ghost)
                .on_press(move |s: &mut Studio| s.pages.month = this)
                .build(k)
                .key("this-month"),
        )
        .child(turn(&icons::RIGHT, "Next month", "month-after", 1));
    let side = (room / 7.0).floor();
    let names = row().children(DAYS.map(|day| small(day, k).w(side).px(10.0)));
    let weeks = (month.starts_on() + month.days()).div_euclid(7)
        + i64::from((month.starts_on() + month.days()) % 7 > 0);
    let weeks = (0..weeks).map(|week| {
        let days = (0..7).map(|weekday| {
            let day = week * 7 + weekday - month.starts_on() + 1;
            let cell = el()
                .w(side)
                .h(76.0)
                .px(6.0)
                .py(6.0)
                .border(0.5, k.c.border_muted);
            if day < 1 || day > month.days() {
                return cell.fill(k.c.pressed);
            }
            let now = (month, day) == (this, today);
            let number = small(day.to_string(), k);
            let number = match now {
                true => number.color(k.c.bg_base),
                false => number,
            };
            let mark = el().size(24.0, 24.0).radius(12.0).center().child(number);
            cell.child(if now {
                mark.fill(k.c.icon_accent)
            } else {
                mark
            })
        });
        row().key(format!("week-{week}")).children(days)
    });
    let weeks = col()
        .key("month")
        .radius(10.0)
        .clip_rounded(10.0)
        .border(1.0, k.c.border_muted)
        .children(weeks);
    col()
        .w_full()
        .gap(10.0)
        .child(head)
        .child(names)
        .child(weeks)
        .child(small(
            "Nothing published yet. Videos you publish show up here by date.",
            k,
        ))
}
