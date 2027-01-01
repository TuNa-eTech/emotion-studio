//! One place to review an offer before leaving the editor for checkout.
use super::*;
use crate::{
    account::{
        State,
        cloud::credits,
        wallet::{Access, Action, Offers, Wallet, date},
    },
    ui::brand::accent,
};
use rune_kit::{ControlSize, TextInput};

pub(super) fn plan(a: &Access) -> &'static str {
    match a.plan.as_str() {
        "pro" => "Pro",
        "trial" => "Trial",
        "free" => "Free",
        _ => "Unknown",
    }
}

pub(super) fn summary(s: &Studio) -> String {
    if matches!(s.account.state, State::In { .. })
        && let Some(a) = &s.account.wallet.access
    {
        return format!(
            "{} plan with {} credits available.",
            plan(a),
            credits(a.available_credits)
        );
    }
    "Compare plans, buy credits and review your usage.".into()
}

fn panel(k: &Kit) -> El {
    tile(k)
        .w_full()
        .min_w(0.)
        .padding(18.)
        .gap(12.)
        .fill(k.c.text_base.alpha(0.028))
}

fn title(words: impl Into<String>, k: &Kit) -> El {
    text(words.into())
        .font(rune::TextStyle {
            size: 18.,
            ..k.ty.ui_medium
        })
        .color(k.c.text_base)
        .wrap()
        .w_full()
}

fn primary(
    id: &'static str,
    words: &'static str,
    k: &Kit,
    click: impl Fn(&mut Studio) + 'static,
    disabled: bool,
) -> El {
    accent(Button::new(words).control_size(ControlSize::Large), k)
        .on_press(click)
        .disabled(disabled)
        .build(k)
        .key(id)
}

fn guest(s: &Studio, k: &Kit) -> Vec<El> {
    let action = if matches!(s.account.state, State::Out) {
        primary("billing-sign-in", "Sign in", k, Studio::sign_in, false)
    } else {
        btn(
            "billing-cancel",
            "Cancel sign-in",
            k,
            Studio::cancel_sign_in,
        )
    };
    let header = row()
        .w_full()
        .gap(16.)
        .center_y()
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(6.)
                .child(title("Sign in to see your balance", k))
                .child(label(
                    "Use your Emotion Studio account to check prices and manage purchases.",
                    k,
                )),
        )
        .child(action);
    let item = |name, detail: &str| {
        line(k)
            .child(heading(name, k).w(60.))
            .child(muted(detail, k).min_w(0.).grow(1.))
    };
    vec![
        anchor(s, "Plans & credits", panel(k), k).child(header),
        group(
            "Plan options",
            vec![
                item(
                    "Free",
                    "Edit projects, run local models and use your own connections without spending Emotion credits.",
                ),
                item(
                    "Pro",
                    "Get monthly credits for Emotion AI. Buy extra credits as needed and keep them between months.",
                ),
            ],
            k,
        ),
    ]
}

pub(super) fn content(s: &Studio, k: &Kit) -> Vec<El> {
    let w = &s.account.wallet;
    let State::In { email } = &s.account.state else {
        return guest(s, k);
    };
    let mut rows = Vec::new();
    let mut overview = panel(k).key("wallet");
    let mut identity = col().min_w(0.).grow(1.).gap(6.);
    if let Some(a) = &w.access {
        identity = identity
            .child(heading(plan(a), k).color(k.c.icon_accent))
            .child(title(
                format!("{} credits available", credits(a.available_credits)),
                k,
            ));
    } else if let Some(n) = w.legacy_balance {
        identity = identity.child(title(
            format!("{} credits on the previous service", credits(n)),
            k,
        ));
    } else {
        identity = identity.child(title(
            if w.busy() {
                "Loading your plan…"
            } else {
                "Plan unavailable"
            },
            k,
        ));
    }
    if !email.is_empty() {
        identity = identity.child(label(email, k));
    }
    overview = overview.child(
        row().w_full().center_y().gap(10.).child(identity).child(
            btn(
                "wallet-refresh",
                if w.busy() { "Updating…" } else { "Refresh" },
                k,
                |s, _| s.wallet_action(Action::Refresh),
            )
            .disabled(w.busy()),
        ),
    );
    if let Some(err) = &w.error {
        overview = overview.child(label(err, k).role("alert").color(k.c.danger.fg));
    }
    if !w.status().is_empty() {
        overview = overview.child(muted(w.status(), k).w_full().role("status"));
    }
    rows.push(anchor(s, "Plans & credits", col().w_full(), k).child(overview));
    if w.pending() {
        if w.can_resume() {
            rows.push(
                row()
                    .w_full()
                    .center_y()
                    .gap(12.)
                    .child(
                        label(
                            "Continue the existing checkout to avoid a second payment.",
                            k,
                        )
                        .min_w(0.)
                        .grow(1.),
                    )
                    .child(
                        btn("checkout-resume", "Reopen checkout", k, |s, _| {
                            s.wallet_action(Action::Resume)
                        })
                        .disabled(w.busy()),
                    ),
            );
        }
    } else if let Some(a) = &w.access {
        match &w.offers {
            Some(o) if a.plan == "pro" => rows.push(top_up(w, o, k)),
            Some(o) if matches!(a.plan.as_str(), "free" | "trial") => rows.push(upgrade(w, o, k)),
            _ if w.offers_failed => rows.push(
                muted("Couldn’t load pricing. Refresh to try again.", k)
                    .role("alert")
                    .w_full(),
            ),
            _ => {}
        }
    }
    if let Some(a) = &w.access {
        rows.push(balance(a, w, k));
    }
    if w.access.is_some() || w.legacy_balance.is_some() || !w.history.is_empty() || w.history_failed
    {
        rows.push(history(w, k));
    }
    rows
}

fn purchase_note(o: &Offers, k: &Kit) -> El {
    if o.enabled {
        label(
            format!(
                "Review the total and any tax in your browser before paying with {}.",
                o.seller()
            ),
            k,
        )
    } else {
        muted("Purchases are currently unavailable.", k)
            .w_full()
            .role("status")
    }
}

fn upgrade(w: &Wallet, o: &Offers, k: &Kit) -> El {
    let mut details = row().w_full().center_y().gap(12.).child(
        col()
            .min_w(0.)
            .grow(1.)
            .gap(6.)
            .child(title(
                format!(
                    "Pro for ${}.{:02} USD per month",
                    o.pro_price_cents / 100,
                    o.pro_price_cents % 100
                ),
                k,
            ))
            .child(
                muted(
                    format!(
                        "{} credits each month for Emotion AI.",
                        credits(o.pro_credits)
                    ),
                    k,
                )
                .w_full(),
            ),
    );
    if o.enabled {
        details = details.child(primary(
            "wallet-checkout",
            "Upgrade to Pro",
            k,
            |s| s.wallet_action(Action::Pro),
            w.busy(),
        ));
    }
    let terms = format!(
        "Monthly credits expire at the end of each period. Extra credits start at ${} USD and carry over.",
        credits(o.min_top_up_usd)
    );
    panel(k)
        .key("wallet-billing")
        .child(details)
        .child(label(terms, k))
        .child(purchase_note(o, k))
}

fn top_up(w: &Wallet, o: &Offers, k: &Kit) -> El {
    let mut pane = panel(k)
        .key("wallet-billing")
        .child(title("Add credits", k))
        .child(
            muted(
                format!(
                    "{} credits per US dollar. Purchased credits carry over.",
                    credits(o.credits_per_usd)
                ),
                k,
            )
            .w_full(),
        );
    if o.enabled {
        let quote = w.top_up_quote();
        let amount = TextInput::new(&w.top_up_usd)
            .width(Some(110.))
            .large()
            .label("Amount in US dollars")
            .placeholder("USD")
            .on_edit(|s: &mut Studio| &mut s.account.wallet.top_up_usd)
            .build(k)
            .key("top-up-usd");
        let hint = match &quote {
            Ok((_, n)) => text(format!("{} credits", credits(*n)))
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
            Err(e) => small(e, k).color(k.c.danger.fg).role("alert"),
        };
        pane = pane
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(12.)
                    .child(heading("USD", k))
                    .child(amount)
                    .child(hint.min_w(0.).grow(1.).wrap())
                    .child(primary(
                        "wallet-checkout",
                        "Buy credits",
                        k,
                        |s| s.wallet_action(Action::TopUp),
                        w.busy() || quote.is_err(),
                    )),
            )
            .child(label(
                format!(
                    "Enter whole dollars from ${} to ${}.",
                    credits(o.min_top_up_usd),
                    credits(o.max_top_up_usd)
                ),
                k,
            ));
    }
    pane.child(purchase_note(o, k))
}

fn balance(a: &Access, w: &Wallet, k: &Kit) -> El {
    let mut pane = panel(k).key("wallet-details");
    let mut head = row()
        .w_full()
        .center_y()
        .child(heading("Credit balance", k).grow(1.));
    if (a.plan == "pro" || a.top_up_credits > 0) && a.has_polar_credits != Some(false) {
        head = head.child(
            btn("wallet-portal", "Manage subscription", k, |s, _| {
                s.wallet_action(Action::Portal)
            })
            .disabled(w.busy()),
        );
    }
    pane = pane.child(head);
    let period = if a.plan == "trial" {
        "Trial"
    } else {
        "This period"
    };
    for (name, n) in [
        (period, a.period_credits),
        ("Purchased", a.top_up_credits),
        ("Granted credits", a.manual_credits),
        ("Held", a.held_credits),
        ("Locked", a.locked_credits),
        ("Expired", a.expired_credits),
    ] {
        if n == 0 && matches!(name, "Granted credits" | "Expired" | "Held" | "Locked") {
            continue;
        }
        pane = pane.child(
            row()
                .w_full()
                .center_y()
                .child(muted(name, k).min_w(0.).grow(1.))
                .child(text(credits(n)).font(k.ty.ui_compact).color(k.c.text_base)),
        );
    }
    if let Some(end) = &a.period_end {
        let end = date(end, true);
        let message = if a.period_credits > 0 {
            format!("Unused monthly credits expire on {end} UTC.")
        } else {
            format!("Current period ends on {end} UTC.")
        };
        pane = pane.child(label(message, k));
    }
    if a.manual_credits > 0 {
        pane = pane.child(label(
            "Granted credits stay in your account and can be used without Pro.",
            k,
        ));
    }
    if !a.enabled || a.locked_credits > 0 {
        let note = if !a.enabled && a.manual_credits > 0 {
            "Emotion generation is unavailable. Refresh your account or contact support."
        } else if a.plan == "pro" {
            "Generation is restricted. Check your subscription or contact support."
        } else if a.top_up_credits > 0 {
            "You need Pro to spend purchased top-ups."
        } else {
            "Editing and personal connections remain available."
        };
        pane = pane.child(label(note, k));
    }
    for q in &a.quotas {
        let left = q.limit.saturating_sub(q.used.saturating_add(q.held));
        let reset = q.resets_at.as_ref().map_or(String::new(), |t| {
            format!(" Resets {} UTC.", date(t, false))
        });
        pane = pane.child(label(
            format!(
                "{left} of {} {} requests left. {} used, {} held.{reset}",
                q.limit,
                if q.kind == "chat" {
                    "Emotion messages"
                } else {
                    &q.kind
                },
                q.used,
                q.held
            ),
            k,
        ));
    }
    pane
}

fn history(w: &Wallet, k: &Kit) -> El {
    let mut history = panel(k)
        .key("wallet-history")
        .child(heading("Credit history", k));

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
                        format!("{}  {source} {reason}{job}", date(&entry.created_at, true)),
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
    history
}
