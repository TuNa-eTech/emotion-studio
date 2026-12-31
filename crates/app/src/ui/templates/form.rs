//! New videos from a template. One is a form, several are a list with one of them open.

use emotion_project::template::{Code, Kind, Report, Slot};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Spinner};

use super::{
    about_slot, action, back, field, made_with, name, primary, problem, quiet, sample, screen,
};
use crate::studio::Studio;
use crate::templates::form::{Field, Form, Row, Stage};
use crate::templates::takes;
use crate::ui::icons;
use crate::ui::page::{muted, small, tile};

pub(super) fn view(s: &Studio, f: &Form, width: f32, room: f32, k: &Kit) -> El {
    let ready = f.rows.iter().filter(|r| r.can_make()).count();
    let many = f.rows.len() > 1;
    let make = match (f.making, many) {
        (true, _) => "Creating…".to_owned(),
        (false, false) => "Create project".into(),
        (false, true) => format!("Create {ready} projects"),
    };
    let mut head = vec![back(k), name(f.template().name.clone(), k)];
    if !many {
        head.push(
            action("template-ask", "Ask agent", k, |s, _| {
                s.ask_agent_with_template();
            })
            .disabled(f.making)
            .help("Make a project with these files and let your agent choose the moments"),
        );
    }
    let done = !f.making && f.rows.iter().all(|r| matches!(r.stage, Stage::Made(_)));
    if !done {
        head.push(primary(
            "template-create",
            make,
            ready > 0 && !f.is_busy(),
            k,
            |s, _| s.make_from_template(),
        ));
    }
    let mut parts = Vec::new();
    if !f.template().about.is_empty() {
        parts.push(muted(f.template().about.clone(), k));
    }
    parts.extend(finished(s, f, k));
    for (i, row) in f.rows.iter().enumerate() {
        parts.push(video(s, f, i, row, room, k));
    }
    if !f.making && !done {
        let add = action("template-add-videos", "Add more videos…", k, |s, tx| {
            s.choose_template_files(None, tx);
        });
        parts.push(
            row().w_full().gap(10.0).center_y().child(add).child(
                muted(
                    "One new video for each file. Words are copied from the open one.",
                    k,
                )
                .grow(1.0)
                .min_w(0.0),
            ),
        );
    }
    if !f.version.made_with.is_empty() {
        parts.push(muted(made_with(&f.version.made_with), k));
    }
    let page = screen(s, "form", head, parts, (width, room), k);
    let page = match s.templates.dropping {
        true => page.border(2.0, k.c.icon_accent),
        false => page,
    };
    page.accepts_files(crate::importer::can_import)
        .on_drop_files(|s: &mut Studio, files, _: &mut Tx| s.drop_on_template(files.to_vec()))
        .on_drop_hover(|s: &mut Studio, over, _: &mut Tx| s.templates.dropping = over)
}

/// What to do with the projects that were made.
fn finished(s: &Studio, f: &Form, k: &Kit) -> Option<El> {
    let made = f.rows.iter().filter(|r| matches!(r.stage, Stage::Made(_)));
    let count = made.count();
    if count == 0 || f.making {
        return None;
    }
    let queue = &s.exporter.queue;
    let words = match queue.is_empty() {
        true => format!(
            "{count} {} ready. Look at them, or export them all now.",
            if count == 1 {
                "project is"
            } else {
                "projects are"
            }
        ),
        false => queue.words(),
    };
    let button = match queue.is_running() {
        true => quiet("export-stop", "Stop exporting", k, |s, _| {
            s.stop_export_queue()
        }),
        false => action("export-all", "Export all…", k, |s, tx| {
            s.export_templates(tx);
        }),
    };
    Some(
        tile(k)
            .key("template-finished")
            .role("status")
            .w_full()
            .padding(12.0)
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(muted(words, k).color(k.c.text_base).grow(1.0).min_w(0.0))
                    .child(button),
            ),
    )
}

/// How many places are still empty and how many things are wrong. Empty is not wrong yet: nobody
/// wants to read a page of errors while filling in the first line.
fn stops(report: &Report) -> (usize, usize) {
    let stops = report.problems.iter().filter(|p| p.code.stops());
    let (empty, wrong): (Vec<_>, Vec<_>) = stops.partition(|p| p.code == Code::SlotEmpty);
    (empty.len(), wrong.len())
}

/// How a video is doing, in a few words.
fn state(s: &Studio, f: &Form, row_: &Row) -> (String, bool) {
    match &row_.stage {
        Stage::Making => ("Creating…".into(), false),
        Stage::Made(id) => match s.exporter.queue.state(id) {
            Some(words) => words,
            None => ("Project created".into(), false),
        },
        Stage::Failed(why) => (why.clone(), true),
        Stage::Open => match row_.report() {
            _ if row_.is_blank() => (String::new(), false),
            None => ("Checking…".into(), false),
            Some(report) if report.stops() => match stops(report) {
                (n, 0) => (format!("{n} left to fill"), false),
                (_, 1) => ("1 thing to fix".into(), true),
                (_, n) => (format!("{n} things to fix"), true),
            },
            Some(report) => {
                let seconds = f64::from(report.duration) / f64::from(f.template().fps);
                (format!("Fits · {seconds:.1} s"), false)
            }
        },
    }
}

fn video(s: &Studio, f: &Form, index: usize, row_: &Row, room: f32, k: &Kit) -> El {
    let many = f.rows.len() > 1;
    let open = f.open == index && !matches!(row_.stage, Stage::Made(_));
    let (words, bad) = state(s, f, row_);
    let status = small(words.clone(), k).wrap();
    let status = if bad {
        status.color(k.c.danger.fg)
    } else {
        status
    };
    if many && !open {
        return folded(index, row_, status, k);
    }
    let mut line = row().w_full().gap(8.0).items_end().child(field(
        format!("video-title-{}", row_.key),
        "Name of the new project",
        "New video",
        &row_.title,
        k,
        move |s| {
            let row = s.templates.form.as_mut()?.rows.get_mut(index)?;
            row.titled = true;
            Some(&mut row.title)
        },
    ));
    if many {
        line = line.child(remove(index, f.making, k));
    }
    let slots = f.template().slots.iter();
    let slots = slots.map(|slot| ask(s, f, index, row_, slot, room, k));
    let own = |at: &str| f.template().slot(at).is_some();
    let report = row_.report().filter(|_| !row_.is_blank());
    let others = report.into_iter().flat_map(|r| &r.problems);
    let others: Vec<El> = others
        .filter(|p| !own(&p.at))
        .map(|p| {
            let mut p = p.clone();
            if !p.at.is_empty() {
                p.words = format!("{}: {}", p.at, p.words);
            }
            problem(&p, k)
        })
        .collect();
    let left = report.filter(|r| !r.left.is_empty()).map(|r| {
        muted(
            format!(
                "Not in the template, to be made after: {}.",
                r.left.join("; ")
            ),
            k,
        )
    });
    let body = col()
        .key(format!("video-{}", row_.key))
        .role("group")
        .label(row_.title.text.clone())
        .w_full()
        .gap(14.0)
        .child(line)
        .children((!words.is_empty()).then_some(status))
        .children(slots.collect::<Vec<_>>())
        .children(others)
        .children(left);
    match many {
        true => tile(k).w_full().padding(14.0).child(body),
        false => body,
    }
}

fn remove(index: usize, making: bool, k: &Kit) -> El {
    IconButton::new(&icons::CLOSE)
        .variant(IconButtonVariant::Ghost)
        .side(32.0)
        .help("Leave this video out")
        .disabled(making)
        .on_press(move |s: &mut Studio, _: &mut Tx| {
            if let Some(form) = &mut s.templates.form {
                form.remove(index);
            }
        })
        .build(k)
        .key(format!("video-remove-{index}"))
}

fn folded(index: usize, row_: &Row, status: El, k: &Kit) -> El {
    let made = match &row_.stage {
        Stage::Made(id) => Some(id.clone()),
        _ => None,
    };
    let making = row_.stage == Stage::Making;
    let last = match &made {
        Some(id) => {
            let id = id.clone();
            action(format!("video-open-{index}"), "Open", k, move |s, _| {
                s.visit(&id);
            })
        }
        None if making => Spinner::new().build(k),
        None => action(format!("video-edit-{index}"), "Edit", k, move |s, _| {
            if let Some(form) = &mut s.templates.form {
                form.open = index;
            }
        }),
    };
    let line = tile(k)
        .key(format!("video-{}", row_.key))
        .role("group")
        .label(row_.title.text.clone())
        .w_full()
        .padding(10.0);
    let mut body = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(row_.title.text.clone())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(status),
        )
        .child(last);
    if made.is_none() {
        body = body.child(remove(index, making, k));
    }
    line.child(body)
}

fn ask(s: &Studio, f: &Form, index: usize, row_: &Row, slot: &Slot, room: f32, k: &Kit) -> El {
    let template = f.template();
    let empty = Field::default();
    let given = row_.fields.get(&slot.id).unwrap_or(&empty);
    let key = (f.id.clone(), f.version.revision, slot.id.clone());
    let picture = s.templates.pictures.get(&key);
    let id = slot.id.clone();
    let input = match slot.kind {
        Kind::Words => field(
            format!("fill-{index}-{}", slot.id),
            "Words",
            &slot.name,
            &given.words,
            k,
            move |s| {
                let form = s.templates.form.as_mut()?;
                let field = form.rows.get_mut(index)?.fields.get_mut(&id)?;
                Some(&mut field.words)
            },
        ),
        Kind::Picture | Kind::Sound => file(f, index, given, slot, k),
    };
    let report = row_.report().filter(|_| !row_.is_blank());
    let problems = report.into_iter().flat_map(|r| &r.problems);
    let problems = problems.filter(|p| p.at == slot.id && p.code != Code::SlotEmpty);
    let side = if room < 560.0 { 84.0 } else { 120.0 };
    row()
        .key(format!("ask-{}", slot.id))
        .role("group")
        .label(slot.name.clone())
        .w_full()
        .gap(14.0)
        .items_start()
        .child(
            sample(
                picture,
                template.size.pixels(),
                [side, (side * 0.8).round()],
                k,
            )
            .help("The old video"),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(about_slot(&slot.name, &slot.hint, takes(template, slot), k))
                .child(input)
                .children(problems.map(|p| problem(p, k)).collect::<Vec<_>>()),
        )
}

fn file(f: &Form, index: usize, given: &Field, slot: &Slot, k: &Kit) -> El {
    let chosen = given.file.as_deref();
    let words = chosen.map(|p| {
        p.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    let label = words.clone().unwrap_or_else(|| "Choose file…".into());
    let id = slot.id.clone();
    let choose = Button::new(label.clone())
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Large)
        .icon(match slot.kind {
            Kind::Sound => &icons::MUSIC,
            _ => &icons::MEDIA,
        })
        .label_with(move |font, color| {
            text(label)
                .font(font)
                .color(color)
                .min_w(0.0)
                .shrink()
                .truncate_middle()
        })
        .disabled(f.making)
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            s.choose_template_files(Some(id.clone()), tx);
        })
        .build(k)
        .key(format!("choose-{index}-{}", slot.id))
        .max_w(360.0)
        .min_w(0.0)
        .shrink();
    let mut line = row().w_full().gap(8.0).center_y().child(choose);
    if chosen.is_some() {
        let id = slot.id.clone();
        line = line.child(quiet(
            format!("clear-{index}-{}", slot.id),
            "Remove",
            k,
            move |s, _| {
                let form = s.templates.form.as_mut();
                let row = form.and_then(|f| f.rows.get_mut(index));
                if let Some(field) = row.and_then(|r| r.fields.get_mut(&id)) {
                    *field = Field::default();
                }
            },
        ));
    }
    let length = chosen.and_then(|p| f.length(p));
    let from = length.map(|seconds| {
        let id = slot.id.clone();
        row().w_full().child(
            field(
                format!("from-{index}-{}", slot.id),
                &format!("Begin at second (file has {seconds:.1} s)"),
                "0",
                &given.from,
                k,
                move |s| {
                    let form = s.templates.form.as_mut()?;
                    let field = form.rows.get_mut(index)?.fields.get_mut(&id)?;
                    Some(&mut field.from)
                },
            )
            .max_w(240.0),
        )
    });
    col().w_full().gap(8.0).child(line).children(from)
}
