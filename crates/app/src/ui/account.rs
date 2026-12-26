//! Signing in: what the sidebar and its menu offer, and what a sign-in tells meanwhile.

use rune::{El, PopupItem, PopupMenu, Tx};
use rune_kit::{Kit, Toast, ToastRegion};

use super::icons;
use crate::account::State;
use crate::pages::Page;
use crate::settings::Section;
use crate::studio::Studio;

/// The name of the account's place in the sidebar and in Settings.
pub fn name(s: &Studio) -> String {
    match &s.account.state {
        State::Out => "Sign in".into(),
        State::Starting | State::Waiting { .. } => "Signing in…".into(),
        State::In { email } if email.is_empty() => "Signed in".into(),
        State::In { email } => email.clone(),
    }
}

/// What can be done about the account now: an id for [`choose`] and its words.
pub fn action(s: &Studio) -> (&'static str, &'static str) {
    match s.account.state {
        State::Out => ("sign-in", "Sign in…"),
        State::Starting | State::Waiting { .. } => ("cancel-sign-in", "Cancel sign-in"),
        State::In { .. } => ("sign-out", "Sign out"),
    }
}

/// Does what [`action`] named. The state may have moved on while a menu was open, so the id
/// decides, and one that no longer fits does nothing.
pub fn choose(s: &mut Studio, id: &str, tx: &mut Tx) {
    match id {
        "sign-in" => s.sign_in(),
        "cancel-sign-in" => s.cancel_sign_in(tx),
        "sign-out" if matches!(s.account.state, State::In { .. }) => s.sign_out(),
        _ => {}
    }
}

/// Signs in at once. Otherwise it offers what can be done, as leaving should take two steps.
pub fn press(s: &mut Studio, tx: &mut Tx) {
    if s.account.state == State::Out {
        s.sign_in();
        return;
    }
    let (id, words) = action(s);
    let menu = PopupMenu::new()
        .item(PopupItem::new("billing", "Plans & credits…"))
        .item(PopupItem::new("settings", "Account settings…"))
        .separator()
        .item(PopupItem::new(id, words));
    tx.popup_menu(menu, "account", |s: &mut Studio, picked, tx| match picked {
        Some("billing") => s.open_billing("account", tx),
        Some("settings") => {
            s.go(Page::Settings);
            s.settings.focus = Some("account".into());
            s.visit_settings(Section::General, Some("Account"), tx);
        }
        Some(id) => choose(s, id, tx),
        None => {}
    });
}

/// Over every page, as the answer comes from the browser at any time.
pub fn view(s: &Studio, k: &Kit, over: &mut Vec<El>) {
    let toast = match (&s.account.state, &s.account.notice) {
        (State::Starting, _) => Toast::new("account-toast", "Opening your browser…")
            .icon(k, &icons::GLOBE)
            .action(k, "Cancel", false, Studio::cancel_sign_in),
        (State::Waiting { returned: true, .. }, _) => {
            Toast::new("account-toast", "Finishing sign-in…")
                .icon(k, &icons::ACCOUNT)
                .description("This takes a few seconds.")
                .action(k, "Cancel", false, Studio::cancel_sign_in)
        }
        (State::Waiting { code, .. }, _) => Toast::new("account-toast", "Continue in your browser")
            .icon(k, &icons::GLOBE)
            .description(format!("Approve only if the page shows the code {code}."))
            .action(k, "Open page again", true, Studio::open_sign_in_page)
            .action(k, "Cancel", false, Studio::cancel_sign_in),
        (_, Some(notice)) => {
            let toast = Toast::new("account-toast", notice.title)
                .description(notice.detail.clone())
                .on_close(|s: &mut Studio| s.account.notice = None);
            let toast = match notice.failed {
                true => toast.icon(k, &icons::FAILED).role("alert"),
                false => toast.icon(k, &icons::CHECK),
            };
            match notice.failed && s.account.state == State::Out {
                true => toast.action(k, "Sign in", true, |s: &mut Studio, _| s.sign_in()),
                false => toast,
            }
        }
        _ => return,
    };
    over.push(ToastRegion::new().toast(toast.build(k)).build(k));
}
