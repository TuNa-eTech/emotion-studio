use super::*;
use crate::ui::account;
use crate::{
    account::State,
    canvas::{Detail, Safe},
    export::{Level, QUALITIES, SIZES},
    settings::KEYS,
    theme::Theme,
    timeline::Density,
};
use rune::{Color, FileDialogOptions};
use rune_kit::CopyButton;

pub fn content(s: &Studio, width: f32, k: &Kit) -> Vec<El> {
    match s.settings.section {
        Section::General => general(s, width, k),
        Section::Editing => editing(s, k),
        Section::Export => export(s, width, k),
        Section::Storage => storage(s, k),
        Section::Shortcuts => shortcuts(s, k),
        Section::About => about(s, k),
        _ => unreachable!(),
    }
}
fn segments(
    id: &'static str,
    names: &[&str],
    on: usize,
    width: f32,
    k: &Kit,
    f: impl Fn(&mut Studio, usize, &mut Tx) + Clone + 'static,
) -> El {
    let mut group = rune_kit::SegmentedControl::new(names, Some(on))
        .key(id)
        .label(id.replace('-', " "))
        .width(Some(width))
        .on_pick(f);
    for i in 0..names.len() {
        group = group.segment_key(i, format!("{id}-{i}"));
    }
    group.build(k)
}
fn general(s: &Studio, width: f32, k: &Kit) -> Vec<El> {
    let modes = Theme::ALL
        .into_iter()
        .zip(["System", "Light", "Dark"])
        .map(|(mode, name)| {
            let on = mode == s.theme;
            let dark = Color::srgb(0x171615);
            let light = Color::srgb(0xeae7e1);
            let bg = if mode == Theme::Dark { dark } else { light };
            let card = if mode == Theme::Light {
                Color::WHITE
            } else {
                Color::srgb(0x373431)
            };
            let preview = row()
                .w_full()
                .h(if width < 650. { 42. } else { 60. })
                .gap(4.)
                .child(
                    el().grow(1.)
                        .h_full()
                        .radius(4.)
                        .fill(if mode == Theme::System {
                            Color::WHITE
                        } else {
                            card
                        }),
                )
                .child(
                    col()
                        .grow(3.)
                        .h_full()
                        .gap(4.)
                        .child(
                            el().w_full()
                                .grow(1.)
                                .radius(4.)
                                .fill(Color::srgb(0x399e91)),
                        )
                        .child(el().w_full().h(12.).radius(3.).fill(Color::srgb(0x285b53))),
                )
                .child(el().grow(1.).h_full().radius(4.).fill(card));
            let color = if on { k.c.icon_accent } else { k.c.text_base };
            let mut item = control(k)
                .key(format!("theme-{name}"))
                .role("button")
                .label(name)
                .grow(1.)
                .min_w(0.)
                .radius(10.)
                .padding(9.)
                .border(1., if on { color } else { k.c.border_base })
                .child(
                    col()
                        .w_full()
                        .gap(9.)
                        .child(
                            col()
                                .w_full()
                                .padding(5.)
                                .radius(5.)
                                .fill(bg)
                                .child(preview),
                        )
                        .child(
                            row()
                                .center_y()
                                .gap(6.)
                                .child(text(name).font(k.ty.ui_compact).color(color))
                                .children(on.then(|| icon(&icons::CHECK, 14.).color(color))),
                        ),
                )
                .on_press(move |s: &mut Studio| s.set_theme(mode));
            if on {
                item = item.fill(color.alpha(0.09))
            }
            item
        });
    let (id, words) = account::action(s);
    let about = match &s.account.state {
        State::Out => "You sign in on the Emotion Studio website, in your browser.".into(),
        State::In { email } if !email.is_empty() => format!("Signed in as {email}."),
        _ => account::name(s),
    };
    let mut account_rows = vec![setting(
        s,
        "Account",
        label(about, k),
        btn("account-action", words, k, move |s, t| {
            account::choose(s, id, t)
        }),
        k,
    )];
    account_rows.extend(credits_panel(s, k));
    vec![
        group("Emotion Studio account", account_rows, k),
        group(
            "Appearance",
            vec![
                anchor(s, "Appearance", row(), k)
                    .w_full()
                    .gap(10.)
                    .padding(14.)
                    .child(row().key("theme").w_full().gap(10.).children(modes)),
            ],
            k,
        ),
        group(
            "Workspace",
            vec![
                setting(
                    s,
                    "Panel layout",
                    label(
                        "Restore the default sizes and visibility of editor panels.",
                        k,
                    ),
                    btn("reset-layout", "Reset layout…", k, |s, _| {
                        s.settings.confirm = Some(Confirm::Layout)
                    }),
                    k,
                ),
                setting(
                    s,
                    "Projects folder",
                    label(s.projects.library().root().display().to_string(), k),
                    btn("storage-link", "Manage storage", k, |s, t| {
                        s.visit_settings(Section::Storage, None, t)
                    }),
                    k,
                ),
            ],
            k,
        ),
        group(
            "Editing tools",
            vec![setting(
                s,
                "Local models",
                label("Manage model files and runtimes for offline editing.", k),
                btn("models-link", "View models", k, |s, t| {
                    s.visit_settings(Section::Models, None, t)
                }),
                k,
            )],
            k,
        ),
        note(
            "Preferences stay on this Mac. Project edits are saved separately.",
            k,
        ),
    ]
}

pub(super) fn toggle(
    id: impl Into<String>,
    title: &str,
    on: bool,
    k: &Kit,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    rune_kit::Switch::new(on)
        .label(title.to_owned())
        .hide_label()
        .on_toggle(f)
        .build(k)
        .key(id.into())
}
fn editing(s: &Studio, k: &Kit) -> Vec<El> {
    let look = s.canvas.look;
    let sw = &s.timeline.switches;
    let density = [Density::Compact, Density::Standard, Density::Tall];
    let controls = vec![
        setting(
            s,
            "Preview quality",
            label(
                "Lower for smoother playback. Export resolution stays unchanged.",
                k,
            ),
            segments(
                "preview-quality",
                &Detail::ALL.map(|v| v.1),
                Detail::ALL
                    .iter()
                    .position(|v| v.0 == look.detail)
                    .unwrap_or_default(),
                230.,
                k,
                |s, i, _| s.set_look(|a| a.detail = Detail::ALL[i].0),
            ),
            k,
        ),
        setting(
            s,
            "Grid",
            label("Show alignment guides.", k),
            toggle("settings-grid", "Grid", look.grid, k, |s| {
                s.set_look(|a| a.grid ^= true)
            }),
            k,
        ),
        setting(
            s,
            "Safe area",
            label("Protect content from app controls.", k),
            segments(
                "settings-safe",
                &["Off", "TikTok", "Reels", "Shorts"],
                Safe::ALL
                    .iter()
                    .position(|v| Some(v.0) == look.safe)
                    .map_or(0, |i| i + 1),
                265.,
                k,
                |s, i, _| s.set_look(|a| a.safe = i.checked_sub(1).map(|n| Safe::ALL[n].0)),
            ),
            k,
        ),
    ];
    let timeline = vec![
        setting(
            s,
            "Track height",
            label("Choose how much detail to show.", k),
            segments(
                "settings-density",
                &["Compact", "Standard", "Tall"],
                density.iter().position(|d| *d == sw.density).unwrap_or(1),
                262.,
                k,
                move |s, i, _| {
                    s.timeline.switches.density = density[i];
                    s.save_switches()
                },
            ),
            k,
        ),
        setting(
            s,
            "Snapping",
            label("Align clips with nearby edges.", k),
            toggle("settings-snap", "Snapping", sw.snapping, k, |s| {
                s.timeline.switches.snapping ^= true;
                s.save_switches()
            }),
            k,
        ),
        setting(
            s,
            "Ripple editing",
            label("Move later clips when trimming or deleting.", k),
            toggle("settings-ripple", "Ripple editing", sw.ripple, k, |s| {
                s.timeline.switches.ripple ^= true;
                s.save_switches()
            }),
            k,
        ),
    ];
    vec![
        group("Preview", controls, k),
        group("Timeline", timeline, k),
    ]
}
fn pick_export(s: &mut Studio, tx: &mut Tx) {
    tx.open_folder(
        FileDialogOptions {
            title: "Choose the default export folder".into(),
            directory: s.exporter.fixed.clone(),
            ..Default::default()
        },
        |s: &mut Studio, result, _| match result {
            Ok(Some(dir)) => s.change_destination(Some(dir)),
            Err(e) => s.settings.folder_error = Some(e.to_string()),
            _ => (),
        },
    )
}
fn export(s: &Studio, width: f32, k: &Kit) -> Vec<El> {
    let c = s.exporter.choice;
    let [w, h] = c.how().dimensions(s.history.project());
    let sizes = segments(
        "settings-resolution",
        &SIZES.map(|v| v.0),
        SIZES.iter().position(|v| v.1 == c.resolution).unwrap_or(2),
        398f32.min(width - 34.),
        k,
        |s, i, _| s.set_choice(|v| v.resolution = SIZES[i].1),
    );
    let desc = label(
        format!("{w} × {h} for this project. The aspect ratio stays the same."),
        k,
    );
    let resolution = if width < 650. {
        anchor(s, "Resolution", col().w_full(), k)
            .gap(8.)
            .padding(15.)
            .child(heading("Resolution", k))
            .child(desc)
            .child(sizes)
    } else {
        setting(s, "Resolution", desc, sizes, k)
    };
    let dest = s.exporter.fixed.as_ref();
    let mut folders = vec![setting(
        s,
        "Save to",
        label(
            "Suggest a recent folder or always start in one location.",
            k,
        ),
        segments(
            "settings-destination",
            &["Last used", "Fixed folder"],
            usize::from(dest.is_some()),
            228.,
            k,
            |s, i, t| {
                if i == 0 {
                    s.change_destination(None)
                } else {
                    pick_export(s, t)
                }
            },
        ),
        k,
    )];
    if let Some(dir) = dest {
        folders.push(setting(
            s,
            "Fixed folder",
            label(dir.display().to_string(), k),
            btn("choose-export-folder", "Browse…", k, pick_export),
            k,
        ));
    }
    if let Some(error) = &s.settings.folder_error {
        folders.push(label(error, k).padding(12.).color(k.c.danger.fg))
    }
    vec![
        group(
            "MP4 · H.264",
            vec![
                resolution,
                setting(
                    s,
                    "Quality",
                    label("Controls target bitrate.", k),
                    segments(
                        "settings-quality",
                        &QUALITIES.map(|v| v.0),
                        c.quality as usize,
                        260.,
                        k,
                        |s, i, _| s.set_choice(|v| v.quality = Level::ALL[i]),
                    ),
                    k,
                ),
            ],
            k,
        ),
        group("Destination", folders, k),
        note(
            "Shared with Export video. Running exports and manually chosen destinations stay unchanged.",
            k,
        ),
    ]
}
fn storage(s: &Studio, k: &Kit) -> Vec<El> {
    let a = &s.chat.choice.access;
    let locked = s.access_locked() || s.settings.disk.cleaning;
    let mut buttons = col()
        .gap(5.)
        .child(btn("choose-temp", "Choose folder…", k, Studio::choose_scratch).disabled(locked));
    if a.scratch.is_some() {
        buttons = buttons.child(
            btn("reset-temp", "Reset", k, |s, _| {
                s.settings.disk.error = None;
                s.set_access(|o| o.scratch = None)
            })
            .disabled(locked),
        )
    }
    let disk = &s.settings.disk;
    let mut controls = vec![
        setting(
            s,
            "Projects folder",
            label(s.projects.library().root().display().to_string(), k).key("library-folder"),
            btn("show-library", "Show in Finder", k, |s, t| {
                s.settings.disk.error = t
                    .reveal_path(s.projects.library().root())
                    .err()
                    .map(|e| e.to_string())
            }),
            k,
        ),
        setting(
            s,
            "Temporary files",
            label(
                a.scratch
                    .as_ref()
                    .map_or_else(|| "Project cache".into(), |p| p.display().to_string()),
                k,
            ),
            buttons,
            k,
        ),
    ];
    if let Some(message) = &disk.error {
        controls.push(label(message, k).color(k.c.danger.fg).padding(14.))
    }
    let mut usage = vec![setting(
        s,
        "Disk usage",
        label(disk.summary(), k),
        if disk.busy() {
            btn("cancel-scan", "Cancel", k, |s, _| s.settings.disk.cancel())
        } else {
            btn("refresh-usage", "Refresh", k, |s, _| s.scan_storage(false))
        },
        k,
    )];
    if !disk.busy() && disk.can_clear() {
        usage.push(setting(
            s,
            "Preview cache",
            label(disk.review(), k),
            btn("review-cache", "Review…", k, |s, _| {
                s.settings.confirm = Some(Confirm::Cache)
            }),
            k,
        ))
    }
    if let Some(msg) = &disk.message {
        usage.push(label(msg, k).padding(14.))
    }
    vec![
        group("Folders", controls, k),
        group("On this Mac", usage, k),
        note(
            "Only generated previews from closed projects with available originals are eligible for cleanup.",
            k,
        ),
    ]
}
fn shortcuts(s: &Studio, k: &Kit) -> Vec<El> {
    [
        "Workspace",
        "Preview",
        "Timeline",
        "Media",
        "Chat",
        "Settings",
    ]
    .into_iter()
    .map(|g| {
        let rows = KEYS
            .iter()
            .filter(|r| r.0 == g)
            .map(|&(_, name, keys)| {
                anchor(s, name, line(k), k)
                    .py(10.)
                    .child(
                        text(name)
                            .font(k.ty.ui_compact)
                            .color(k.c.text_base)
                            .grow(1.)
                            .min_w(0.)
                            .wrap(),
                    )
                    .child(
                        text(keys)
                            .font(super::super::chat::mono(k))
                            .color(k.c.text_base)
                            .px(8.)
                            .py(3.)
                            .radius(6.)
                            .fill(k.c.pressed),
                    )
            })
            .collect();
        group(g, rows, k)
    })
    .collect()
}
fn about(s: &Studio, k: &Kit) -> Vec<El> {
    let version = format!(
        "Emotion Studio {} · macOS · {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH
    );
    vec![
        row().w_full().center().child(crate::ui::logo(84.)),
        group(
            "Emotion Studio",
            vec![
                setting(
                    s,
                    "Version",
                    label(version.clone(), k),
                    CopyButton::new(version)
                        .help("Copy version")
                        .copied_help("Copied")
                        .build(k)
                        .key("copy-version"),
                    k,
                ),
                setting(
                    s,
                    "Licenses",
                    label("Phosphor Icons · MIT     Inter · OFL", k),
                    btn("licenses", "View licenses", k, |s, _| {
                        s.settings.confirm = Some(Confirm::Licenses)
                    }),
                    k,
                ),
            ],
            k,
        ),
    ]
}

fn credits_panel(s: &Studio, k: &Kit) -> Vec<El> {
    use crate::account::{cloud::credits, wallet::Action};
    let w = &s.account.wallet;
    if !matches!(s.account.state, State::In { .. }) {
        return vec![line(k).child(label("Editing, local models and personal connections are free to use without signing in. Your provider may charge separately.",k))];
    }
    let date = |value: &str| value.get(..10).unwrap_or("—").to_owned();
    let body = || col().w_full().min_w(0.).padding(16.).gap(8.);
    let mut rows = vec![];
    let title = match w.access.as_ref().map(|a| a.plan.as_str()) {
        Some("pro") => "Pro",
        Some("trial") => "Trial",
        Some("free") => "Free",
        _ if w.legacy_balance.is_some() => "Credit balance",
        _ if w.busy() => "Loading credits…",
        _ => "Credits unavailable",
    };
    let mut balances = body().key("wallet").child(
        row()
            .w_full()
            .center_y()
            .child(
                text(title)
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .min_w(0.)
                    .grow(1.)
                    .wrap(),
            )
            .child(
                btn("wallet-refresh", "Refresh", k, |s, _| {
                    s.wallet_action(Action::Refresh)
                })
                .disabled(w.busy()),
            ),
    );
    if let Some(a) = &w.access {
        balances = balances.child(
            text(format!(
                "{} credits available",
                credits(a.available_credits)
            ))
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .wrap()
            .w_full(),
        );
        let period = if a.plan == "trial" {
            "Trial"
        } else {
            "This period"
        };
        for (name, n) in [
            (period, a.period_credits),
            ("Purchased", a.top_up_credits),
            ("Other grants", a.manual_credits),
            ("Held", a.held_credits),
            ("Locked", a.locked_credits),
            ("Expired", a.expired_credits),
        ] {
            if n == 0 && matches!(name, "Other grants" | "Expired") {
                continue;
            }
            balances = balances.child(
                row()
                    .w_full()
                    .center_y()
                    .child(label(name, k).min_w(0.).grow(1.))
                    .child(text(credits(n)).font(k.ty.ui_compact).color(k.c.text_base)),
            );
        }
        if let Some(end) = &a.period_end {
            balances = balances.child(label(
                format!(
                    "Period ends {} UTC. Unused period credits expire.",
                    date(end)
                ),
                k,
            ));
        }
        if a.plan == "free" || !a.enabled || a.locked_credits > 0 {
            balances=balances.child(label(if a.plan=="pro"{"Generation is restricted. Check your subscription or contact support."}else{"Purchased credits require Pro. Editing and personal connections remain available."},k));
        }
        for q in &a.quotas {
            let left = q.limit.saturating_sub(q.used.saturating_add(q.held));
            let reset = q
                .resets_at
                .as_ref()
                .map_or(String::new(), |t| format!(" Resets {} UTC.", date(t)));
            balances = balances.child(label(
                format!(
                    "{left} of {} {} requests left. {} used, {} held.{reset}",
                    q.limit, q.kind, q.used, q.held
                ),
                k,
            ));
        }
    }
    if let Some(n) = w.legacy_balance {
        balances = balances.child(label(
            format!("{} credits on the previous service", credits(n)),
            k,
        ));
    }
    if let Some(e) = &w.error {
        balances = balances.child(label(e, k).role("alert"));
    }
    rows.push(balances);
    if !w.status.is_empty() || w.offers.is_some() || w.access.is_some() {
        let mut pay = body().key("wallet-billing");
        if !w.status.is_empty() {
            pay = pay.child(label(&w.status, k));
        }
        if w.pending && !w.status.contains("review") {
            pay = pay.child(
                btn("checkout-resume", "Reopen checkout", k, |s, _| {
                    s.wallet_action(Action::Resume)
                })
                .disabled(w.busy()),
            );
        }
        if let Some(a) = &w.access {
            if let Some(o) = &w.offers {
                let pro = a.plan == "pro";
                let offer = if pro {
                    format!(
                        "From ${} USD for {} credits. Purchased credits carry over.",
                        o.min_top_up_usd,
                        credits(o.min_top_up_usd.saturating_mul(o.credits_per_usd))
                    )
                } else {
                    format!(
                        "Pro costs ${}.{:02} USD per month for {} credits.",
                        o.pro_price_cents / 100,
                        o.pro_price_cents % 100,
                        credits(o.pro_credits)
                    )
                };
                pay = pay.child(label(offer, k));
                if o.enabled && !w.pending {
                    pay = pay.child(
                        Button::new(if pro { "Buy credits" } else { "Upgrade to Pro" })
                            .variant(ButtonVariant::Contrast)
                            .on_press(move |s: &mut Studio| {
                                s.wallet_action(if pro { Action::TopUp } else { Action::Pro })
                            })
                            .disabled(w.busy())
                            .build(k)
                            .key("wallet-checkout")
                            .help("Open Polar in your browser"),
                    );
                } else if !o.enabled {
                    pay = pay.child(label("Purchases are currently unavailable.", k));
                }
            } else {
                pay = pay.child(label("No purchase offers available.", k));
            }
            if a.plan == "pro" || a.top_up_credits > 0 {
                pay = pay.child(
                    btn("wallet-portal", "Manage subscription", k, |s, _| {
                        s.wallet_action(Action::Portal)
                    })
                    .disabled(w.busy()),
                );
            }
        }
        rows.push(pay);
    }
    if !w.history.is_empty() || w.access.is_some() {
        let mut history = body().key("wallet-history").child(
            text("Credit history")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        );
        if w.history_failed {
            history = history.child(label(
                "Couldn’t load credit history. Refresh to try again.",
                k,
            ));
        } else if w.history.is_empty() {
            history = history.child(label("No credit activity yet.", k));
        }
        for entry in &w.history {
            let reason = match entry.kind.as_str() {
                "grant" => "Credit grant",
                "settle" => "Settlement",
                "hold" => "Hold",
                "expire" => "Expiry",
                "reversal" => "Reversal",
                _ => "Adjustment",
            };
            let source = match entry.source.as_deref() {
                Some("topup") => "Purchased",
                Some("pro") => "Pro",
                Some("trial") => "Trial",
                Some("manual") => "Manual",
                _ => "",
            };
            let job = entry
                .job_id
                .as_ref()
                .and_then(|id| id.get(..8))
                .map_or(String::new(), |id| format!("  Job {id}"));
            history = history.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.)
                    .child(
                        label(
                            format!("{}  {source} {reason}{job}", date(&entry.created_at)),
                            k,
                        )
                        .min_w(0.)
                        .grow(1.),
                    )
                    .child(
                        text(format!(
                            "{}{}",
                            if entry.amount < 0 { "−" } else { "+" },
                            credits(entry.amount.unsigned_abs())
                        ))
                        .font(k.ty.ui_compact)
                        .color(k.c.text_base),
                    ),
            );
        }
        if w.more {
            history = history.child(
                btn("older-credits", "Show older entries", k, |s, _| {
                    s.wallet_action(Action::Older)
                })
                .disabled(w.busy()),
            );
        }
        rows.push(history);
    }
    rows
}
