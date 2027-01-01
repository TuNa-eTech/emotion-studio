//! The list of fonts to pick from, each written in itself.

use rune::{El, GrowthSpec, Key, PopupItem, PopupMenu, ScrollSpec, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, Kit, SegmentedControl, Spinner};

use super::icons;
use super::page::small;
use crate::fonts::picker::{Choice, From, KINDS, LANGUAGES, Picker, Place, Row, Target};
use crate::fonts::{Style, kept};
use crate::studio::Studio;

const WIDTH: f32 = 620.0;
const HEIGHT: f32 = 500.0;
const ROW: f32 = 46.0;

pub fn view(s: &Studio, k: &Kit, over: &mut Vec<El>) {
    let Some(picker) = &s.fonts.picker else {
        return;
    };
    let title = match picker.target {
        Target::Media => "Add fonts",
        Target::Words | Target::Scene { .. } => "Choose a font",
    };
    let rows = picker.rows();
    let count = rows.len();
    let field = rune_kit::TextInput::new(&picker.query)
        .width(None)
        .plain()
        .label("Search fonts")
        .placeholder("Search fonts")
        .on_edit_opt(|s: &mut Studio| s.fonts.picker.as_mut().map(|p| &mut p.query))
        .on_submit(|s: &mut Studio, _: &mut Tx| s.choose_font(None))
        .on_key(move |s: &mut Studio, event, tx: &mut Tx| {
            let by = match event.key {
                Key::Down => 1,
                Key::Up => -1,
                Key::PageDown => 7,
                Key::PageUp => -7,
                Key::Escape => {
                    s.fonts.picker = None;
                    return true;
                }
                _ => return false,
            };
            if let Some(picker) = &mut s.fonts.picker
                && count > 0
            {
                let to = (picker.marked() as i64 + by).clamp(0, count as i64 - 1) as usize;
                picker.mark(to);
                tx.scroll_into_view(format!("font-{to}"));
            }
            true
        })
        .build(k)
        .key("font-query")
        .grow(1.)
        .min_w(0.);
    let head = row()
        .w_full()
        .h(50.0)
        .px(18.0)
        .gap(10.0)
        .center_y()
        .child(
            icon(&icons::SEARCH, 16.0)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(field);
    let list = match (count, picker.is_loading()) {
        (0, true) => message("Reading the fonts of this computer…", k),
        (0, false) => message(nothing(picker), k),
        _ => {
            let (k, marked) = (k.clone(), picker.marked());
            col()
                .key(format!("fonts-{}", picker.place.name()))
                .growth(GrowthSpec::default())
                .w_full()
                .virtual_rows(
                    count,
                    ROW,
                    |_: &Studio, i| format!("font-{i}").into(),
                    move |s: &Studio, i| match rows.get(i) {
                        Some(row) => entry(s, row, i, i == marked, &k),
                        None => col(),
                    },
                )
        }
    };
    let body = col()
        .w_full()
        .h_full()
        .child(head)
        .child(line(k))
        .child(filters(picker, k))
        .child(
            col()
                .key("fonts")
                .role("listbox")
                .label("Fonts")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(8.0)
                .scroll(ScrollSpec::default())
                .child(list),
        )
        .child(line(k))
        .child(footer(picker, k));
    Dialog::new("font-picker", title)
        .open(true)
        .header(false)
        .width(WIDTH)
        .height(HEIGHT)
        .on_close(|s: &mut Studio| s.fonts.picker = None)
        .child(body)
        .build(k, over);
}

fn line(k: &Kit) -> El {
    rune::el().w_full().h(1.0).fill(k.c.border_muted)
}

fn message(words: &'static str, k: &Kit) -> El {
    col()
        .w_full()
        .px(12.0)
        .py(18.0)
        .child(small(words, k).wrap())
}

fn nothing(picker: &Picker) -> &'static str {
    match picker.place {
        Place::Project => "No such font in this project. Look in Google Fonts.",
        Place::Google => "No font matches. Try another name, style or language.",
        Place::Mac => "No font on this computer has that name.",
    }
}

fn filters(picker: &Picker, k: &Kit) -> El {
    let place = Place::ALL.iter().position(|place| *place == picker.place);
    let places = SegmentedControl::new(&Place::ALL.map(Place::name), place)
        .label("Where to look")
        .key("font-place")
        .width(None)
        .on_pick(|s: &mut Studio, i, _| {
            if let Some(picker) = &mut s.fonts.picker {
                (picker.place, picker.problem) = (Place::ALL[i], None);
            }
        })
        .build(k)
        .w(342.0);
    let kind = picker.kind.unwrap_or("Any style");
    let language = LANGUAGES
        .iter()
        .find(|(id, _)| Some(*id) == picker.language);
    let language = language.map_or("Any language", |(_, name)| name);
    let google = picker.place == Place::Google;
    row()
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(4.0)
        .center_y()
        .child(places)
        .child(rune::el().grow(1.0))
        .children(google.then(|| {
            choices("font-kind", "Style", kind, k, |s, tx| {
                let Some(picker) = &s.fonts.picker else {
                    return;
                };
                let now = picker.kind;
                let any = PopupItem::new("any", "Any style").checked(now.is_none());
                let kinds = KINDS.map(|k| PopupItem::new(k, k).checked(now == Some(k)));
                let menu = PopupMenu::new().item(any).separator().items(kinds);
                tx.popup_menu(menu, "font-kind", |s: &mut Studio, picked, _| {
                    if let Some((picker, picked)) = s.fonts.picker.as_mut().zip(picked) {
                        picker.kind = KINDS.into_iter().find(|kind| *kind == picked);
                    }
                });
            })
        }))
        .children(google.then(|| {
            choices("font-language", "Language", language, k, |s, tx| {
                let Some(picker) = &s.fonts.picker else {
                    return;
                };
                let now = picker.language;
                let any = PopupItem::new("any", "Any language").checked(now.is_none());
                let items =
                    LANGUAGES.map(|(id, name)| PopupItem::new(id, name).checked(now == Some(id)));
                let menu = PopupMenu::new().item(any).separator().items(items);
                tx.popup_menu(menu, "font-language", |s: &mut Studio, picked, _| {
                    if let Some((picker, picked)) = s.fonts.picker.as_mut().zip(picked) {
                        let ids = LANGUAGES.map(|(id, _)| id);
                        picker.language = ids.into_iter().find(|id| *id == picked);
                    }
                });
            })
        }))
}

/// A button with the present choice, for a menu of others.
fn choices(
    key: &'static str,
    label: &'static str,
    now: impl Into<String>,
    k: &Kit,
    open: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let now = now.into();
    Button::new(now.clone())
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .trailing(icon(&icons::SMALL_DOWN, 9.0).a11y_hidden())
        .on_press(open)
        .build(k)
        .key(key)
        .label(format!("{label}: {now}"))
}

fn entry(s: &Studio, font: &Row, index: usize, marked: bool, k: &Kit) -> El {
    let shown = match &font.from {
        From::Google(family) => {
            let kept = || kept(s.projects.library());
            s.fonts.samples.get(family, kept, &s.waker)
        }
        _ => font.shown.clone(),
    };
    let name = text(font.name.clone());
    let name = match shown {
        Some(family) => name.span_family(0..font.name.len(), family),
        None => name,
    };
    let about = match font.styles.len() {
        0 | 1 => font.about.to_owned(),
        several if font.about.is_empty() => format!("{several} styles"),
        several => format!("{} · {several} styles", font.about),
    };
    let row = k.interactive(row());
    let row = if marked { row.fill(k.c.pressed) } else { row };
    row.key(format!("font-{index}"))
        .role("option")
        .label(font.name.clone())
        .a11y_selected(marked)
        .w_full()
        .h(ROW)
        .px(12.0)
        .gap(12.0)
        .radius(8.0)
        .center_y()
        .on_press(move |s: &mut Studio| {
            let picker = s.fonts.picker.as_mut().filter(|p| !p.is_adding());
            if picker.is_some_and(|picker| picker.press(index)) {
                s.choose_font(Some(index));
            }
        })
        .child(
            name.grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(rune::TextStyle::new(20.0, 400.0))
                .color(k.c.text_base),
        )
        .child(small(about, k))
}

fn footer(picker: &Picker, k: &Kit) -> El {
    let picked = picker.picked();
    let adding = picker.is_adding();
    let note = match (&picker.problem, &picked) {
        (Some(problem), _) => text(problem.clone()).color(k.c.danger.fg),
        (None, None) => text("").color(k.c.text_muted),
        (None, Some(row)) => text(match row.from {
            From::Inter => "For text without a font of its own.",
            From::Project(_) => "In this project.",
            From::Google(_) => "Free for any video. It is copied into the project.",
            From::Mac => "Copied into the project. Check its license before you share the file.",
        })
        .color(k.c.text_muted),
    };
    let style = picked
        .as_ref()
        .filter(|row| row.styles.len() > 1)
        .map(|row| {
            let now = match (picker.choice, picker.styles(row).as_slice()) {
                (Choice::All, [_, _, ..]) => "All styles".to_owned(),
                (_, styles) => {
                    let names: Vec<_> = styles.iter().map(|style| style.name()).collect();
                    names.join(", ")
                }
            };
            choices("font-style", "Weight", now, k, styles)
        });
    let usable = match (&picked, &picker.target) {
        (None, _) => false,
        (Some(row), Target::Media) => !matches!(row.from, From::Project(_)),
        _ => true,
    };
    let accept = Button::new(match (&picker.target, adding) {
        (_, true) => "Adding…",
        (Target::Media, _) => "Add to project",
        _ => "Use font",
    })
    .variant(ButtonVariant::Contrast)
    .disabled(adding || !usable)
    .on_press(|s: &mut Studio, _: &mut Tx| s.choose_font(None))
    .build(k)
    .key("use-font");
    row()
        .w_full()
        .h(60.0)
        .px(16.0)
        .gap(8.0)
        .center_y()
        .child(
            note.key("font-note")
                .grow(1.0)
                .min_w(0.0)
                .wrap()
                .max_lines(3)
                .font(k.ty.small),
        )
        .children(adding.then(|| Spinner::new().size(14.0).build(k)))
        .children(style)
        .child(accept)
}

/// The weights of the marked family. A video takes the files of those it uses.
fn styles(s: &mut Studio, tx: &mut Tx) {
    let Some(picker) = &s.fonts.picker else {
        return;
    };
    let Some(row) = picker.picked() else {
        return;
    };
    let now = picker.styles(&row);
    let mut menu = PopupMenu::new();
    if picker.target == Target::Media {
        let all = picker.choice == Choice::All;
        let usual = picker.choice == Choice::Usual;
        menu = menu
            .item(PopupItem::new("usual", "Regular and bold").checked(usual))
            .item(PopupItem::new("all", format!("All {} styles", row.styles.len())).checked(all))
            .separator();
    }
    let single = |style: &Style| now == [*style];
    let items = row
        .styles
        .iter()
        .map(|style| PopupItem::new(style.to_string(), style.name()).checked(single(style)));
    tx.popup_menu(
        menu.items(items),
        "font-style",
        |s: &mut Studio, picked, _| {
            let Some((picker, picked)) = s.fonts.picker.as_mut().zip(picked) else {
                return;
            };
            picker.choice = match picked {
                "usual" => Choice::Usual,
                "all" => Choice::All,
                style => Style::read(style).map_or(Choice::Usual, Choice::One),
            };
        },
    );
}
