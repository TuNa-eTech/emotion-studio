//! Reference browser mounted at the window root so the chat card cannot clip it.
use super::{chat_tools, icons, media, sidebar};
use crate::{
    browser::MediaSource,
    canvas::minutes,
    chat_picker::{Action, Menu, Row, Section},
    local_tools::caption_style,
    studio::Studio,
    theme::STAGE,
};
use rune::{Color, El, Icon, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit};

fn section_icon(section: Section) -> &'static Icon {
    use Section::*;
    match section {
        Media => &icons::MEDIA,
        Scenes => &icons::BRAND,
        Inspirations => &icons::BOOKMARK,
        Captions => &icons::CAPTIONS,
        Voices => &icons::SPEAKER,
        Projects => &icons::PROJECTS,
        Tools => &icons::SPARKLE,
        Timeline => &icons::SPLIT,
        Preview => &icons::DEMO,
        Notes => &icons::CHAT,
    }
}
fn hint(section: Section) -> &'static str {
    use Section::*;
    match section {
        Media => "Project & library",
        Scenes => "Groups, titles & images",
        Inspirations => "Local Catalog",
        Captions => "Styles & subtitles",
        Voices => "Voices on this Mac",
        Projects => "Other projects",
        Tools => "Add an editing step",
        Timeline => "Clips, tracks & range",
        Preview => "Frames & markup",
        Notes => "Comments & drawings",
    }
}
fn small(t: impl Into<String>, k: &Kit) -> El {
    text(t.into()).font(k.ty.small).color(k.c.text_muted)
}

pub(super) fn show(
    s: &Studio,
    menu: Menu,
    window: (f32, f32),
    panel: f32,
    k: &Kit,
    over: &mut Vec<El>,
) {
    let start = menu.start;
    let active = Section::ALL[menu.tab];
    let width = (window.0 - 24.).min(if panel < 310. { 364. } else { 480. });
    let height = (window.1 * 0.6).min(380.);
    let narrow = width < 400.;
    let rail_width = if narrow { 46. } else { 180. };
    let fill = if k.dark {
        k.c.bg_base.mix(k.c.text_base, 0.011).alpha(1.)
    } else {
        Color::WHITE
    };
    let groups = Section::ALL.into_iter().enumerate().map(|(i, g)| {
        let on = g == active;
        let count = menu.counts[i];
        let name = g.title();
        let mut button = k
            .interactive(row())
            .key(format!("ref-section-{i}"))
            .role("button")
            .label(format!("{name} ({count})"))
            .help(format!("{name} · {} · {count}", hint(g)))
            .w_full()
            .h(if narrow {
                26.
            } else if on {
                46.
            } else {
                33.
            })
            .radius(7.)
            .center_y()
            .gap(6.)
            .px(8.)
            .child(icon(section_icon(g), 16.).color(if on {
                k.c.icon_accent
            } else {
                k.c.text_muted
            }))
            .on_press(move |s: &mut Studio, t: &mut Tx| s.select_section(g, t));
        if !narrow {
            button = button
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(3.)
                        .child(
                            text(name)
                                .font(k.ty.ui_compact)
                                .color(k.c.text_base)
                                .truncate(),
                        )
                        .children(on.then(|| small(hint(g), k).truncate())),
                )
                .child(small(count.to_string(), k));
        }
        if on {
            button = button.fill(fill)
        }
        button
    });
    let rail = col()
        .w(rail_width)
        .h_full()
        .fill(if k.dark {
            k.c.bg_base.alpha(1.)
        } else {
            k.c.text_base.alpha(0.045)
        })
        .child(
            col()
                .key("reference-groups")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .padding(6.)
                .gap(1.)
                .scroll(ScrollSpec::default())
                .children(groups),
        );
    let title = row()
        .w_full()
        .h(32.)
        .center_y()
        .px(3.)
        .gap(6.)
        .child(
            text(active.title())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .min_w(0.)
                .truncate(),
        )
        .child(el().grow(1.))
        .children((!narrow).then(|| small("Tab ⇥", k).help("Next group · Shift Tab for previous")))
        .child(
            IconButton::new(&icons::CLOSE)
                .variant(IconButtonVariant::Ghost)
                .side(24.)
                .help("Close (Esc)")
                .on_press(move |s: &mut Studio, t: &mut Tx| s.dismiss_picker(start, t))
                .build(k)
                .key("close-picker"),
        );
    let across = if matches!(
        active,
        Section::Media | Section::Inspirations | Section::Projects | Section::Scenes
    ) && width - rail_width >= 238.
    {
        2
    } else {
        1
    };
    let space = width - rail_width - 20.;
    let w = if across == 2 {
        ((space - 6.) / 2.).floor()
    } else {
        space
    };
    let marked = s.chat.marked.min(menu.rows.len().saturating_sub(1));
    let mut list = col()
        .key("chat-options")
        .role("listbox")
        .label(active.title())
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .gap(5.)
        .pb(5.);
    if menu.rows.is_empty() {
        let message = match active {
            Section::Scenes => "No matching titles, images or groups in this project.",
            Section::Projects => "No other matching projects in this library.",
            _ => "No matches. Choose another group or change your search.",
        };
        list = list.child(small(message, k).w_full().wrap().padding(8.));
    }
    for (line, items) in menu.rows.chunks(across).enumerate() {
        let mut strip = row().key(format!("ref-row-{line}")).w_full().gap(6.);
        for (column, item) in items.iter().enumerate() {
            let i = line * across + column;
            let mut choice = k
                .interactive(col())
                .key(format!("suggestion-{i}"))
                .role("option")
                .label(item.title.clone())
                .help(format!("{} · {}", item.title, item.detail))
                .radius(8.)
                .w(w)
                .padding(5.)
                .gap(5.);
            if marked == i {
                choice = choice
                    .fill(k.c.pressed)
                    .border(1., k.c.icon_accent.alpha(0.6));
            }
            let label = text(item.title.clone())
                .font(k.ty.ui_compact)
                .color(k.c.text_base)
                .truncate_middle();
            if across == 2 {
                choice = choice
                    .child(picture(s, item, w - 10., k))
                    .child(label.w_full());
            } else {
                choice = choice.child(
                    row()
                        .center_y()
                        .w_full()
                        .gap(8.)
                        .child(symbol(s, item, active, k))
                        .child(
                            col()
                                .grow(1.)
                                .min_w(0.)
                                .gap(3.)
                                .child(label)
                                .child(small(&item.detail, k).truncate_middle()),
                        )
                        .child(small(item.tag, k)),
                );
            }
            let item = item.clone();
            strip = strip
                .child(choice.on_press(move |s: &mut Studio, t: &mut Tx| {
                    s.pick_row(start, item.clone(), t)
                }));
        }
        list = list.child(strip);
    }
    let content = col()
        .grow(1.)
        .min_w(0.)
        .h_full()
        .px(8.)
        .pt(2.)
        .pb(4.)
        .child(title)
        .child(list);
    let anchor = if s.chat.local.add_open {
        "attach"
    } else {
        "composer"
    };
    over.push(
        el().key("reference-backdrop")
            .preserve_focus_on_press(true)
            .anchored_backdrop(anchor)
            .w_full()
            .h_full()
            .on_press(move |s: &mut Studio, t: &mut Tx| s.dismiss_picker(start, t)),
    );
    over.push(
        row()
            .key("reference-browser")
            .preserve_focus_on_press(true)
            .role("group")
            .label("References")
            .anchored_fit(anchor, rune::Side::Top, rune::Align::Start, 8.)
            .anchored_margin(12.)
            .size(width, height)
            .radius(13.)
            .clip_rounded(13.)
            .fill(fill)
            .border(1., k.c.border_base)
            .shadow(8., 24., Color::BLACK.alpha(0.32))
            .on_background_press(|_: &mut Studio, t: &mut Tx| t.focus("composer", false))
            .child(rail)
            .child(content),
    );
}
fn symbol(s: &Studio, item: &Row, section: Section, k: &Kit) -> El {
    let frame = el()
        .size(34., 32.)
        .radius(6.)
        .clip_rounded(6.)
        .fill(k.c.pressed)
        .center();
    let glyph = match &item.action {
        Action::Tool(op) => chat_tools::tool_icon(*op),
        Action::Frame => &icons::SCREENSHOT,
        Action::Review(crate::review::Mode::Draw) => &icons::PENCIL,
        Action::Review(_) => &icons::CHAT,
        Action::CaptionStyle(index) => {
            let color = caption_style(*index).color;
            return frame
                .fill(STAGE)
                .child(text("Aa").font(k.ty.ui_medium).color(Color::srgb(
                    u32::from_str_radix(&color[1..], 16).unwrap_or(0xffffff),
                )));
        }
        Action::Note(id) if s.review.photos.cache.contains_key(id) => {
            return frame.pixels_fit(&s.review.photos.cache[id], SurfaceFit::Fit);
        }
        Action::Clips(_) => &icons::DEMO,
        Action::Track(_) => &icons::RULES,
        Action::Upload => &icons::EXPORT,
        _ => section_icon(section),
    };
    frame.child(icon(glyph, 17.).color(k.c.icon_accent))
}
fn picture(s: &Studio, item: &Row, w: f32, k: &Kit) -> El {
    use MediaSource::*;
    let h = (w * 0.5625).round();
    let mut tile = el().size(w, h).clip_rounded(6.).radius(6.).fill(STAGE);
    let p = s.history.project();
    let (id, source) = match &item.action {
        Action::Project(id) if s.projects.thumbnail(id).is_some() => {
            return sidebar::picture(s, id, [w, h], 6.);
        }
        Action::Asset(id) => (id.as_str(), Project),
        Action::LibraryFile(id) => (id.as_str(), Library),
        Action::Preset(id) => (id.as_str(), Catalog),
        action => {
            let glyph = match action {
                Action::Upload => &icons::EXPORT,
                Action::Library => &icons::FOLDER_OPEN,
                Action::Project(_) => &icons::PROJECTS,
                Action::Folder(_) => &icons::FOLDER,
                Action::Clips(ids) if ids.len() == 1 => &icons::TEXT,
                Action::Clips(_) => &icons::PROJECTS,
                Action::Page(_) => &icons::MORE,
                _ => &icons::MEDIA,
            };
            return tile
                .fill(k.c.pressed)
                .center()
                .child(icon(glyph, 22.).color(k.c.text_base));
        }
    };
    if item.tag == "Missing" {
        return tile.center().child(media::tag("Missing", k));
    }
    let library = s
        .media
        .browser
        .index
        .items
        .get(id)
        .filter(|_| source == Library);
    let asset = match source {
        Project => p.asset(id),
        Library => library.map(|v| &v.asset),
        Catalog => None,
    };
    let fps = library.map_or(p.fps, |v| v.fps);
    let variant = (source == Catalog)
        .then(|| s.media.browser.variant(id))
        .flatten();
    let duration = asset
        .and_then(|a| a.media.frames())
        .or_else(|| variant.map(|v| v.duration(fps)));
    if let Some(asset) = asset
        && matches!(asset.media, emotion_project::Media::Audio { .. })
    {
        tile = tile.child(media::wave(s, asset, w, h));
    } else {
        let cache = variant.map_or_else(
            || id.to_owned(),
            |v| format!("{}-{}", v.key(), p.size.name()),
        );
        let pixels = s.media.posters.cache.get(&cache);
        let id = id.to_owned();
        tile = tile
            .key(format!("ref-poster-{cache}"))
            .on_visible(move |s: &mut Studio, visible, _| {
                s.poster_visible(&id, source, cache.clone(), visible)
            })
            .children(pixels.map(|px| {
                el().absolute(0., 0.)
                    .size(w, h)
                    .pixels_fit(px, SurfaceFit::Fit)
            }));
    }
    if let Some(d) = duration {
        tile = tile.child(
            row()
                .absolute(0., h - 21.)
                .w(w - 4.)
                .justify_end()
                .child(media::tag(minutes(d, fps), k)),
        );
    }
    tile
}
