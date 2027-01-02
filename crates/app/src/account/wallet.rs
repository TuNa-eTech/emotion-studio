//! Account-scoped snapshots. Only an authenticated refresh grants access.
//! The pending browser action survives restart without saving a checkout URL.
use super::{
    State, Studio, Tx, UNEXPECTED,
    cloud::{SIGN_IN, Session, checked, credits, key},
    online, vault,
};
use emotion_ai_core::{Answer, visual::Catalog};
use rune::TextEdit;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::Duration,
};

pub fn date(value: &str, year: bool) -> String {
    let Some([y, m, d]): Option<[&str; 3]> = value
        .get(..10)
        .and_then(|v| v.split('-').collect::<Vec<_>>().try_into().ok())
    else {
        return "—".into();
    };
    let months = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let Some(month) = m
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| months.get(i))
    else {
        return "—".into();
    };
    let day = d.trim_start_matches('0');
    if year {
        format!("{day} {month} {y}")
    } else {
        format!("{day} {month}")
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    pub plan: String,
    pub enabled: bool,
    pub available_credits: u64,
    pub period_credits: u64,
    pub top_up_credits: u64,
    pub held_credits: u64,
    pub locked_credits: u64,
    #[serde(default)]
    pub expired_credits: u64,
    #[serde(default)]
    pub manual_credits: u64,
    pub has_polar_credits: Option<bool>,
    pub period_end: Option<String>,
    pub quotas: Vec<Quota>,
}
impl Access {
    pub fn can_generate(&self) -> bool {
        self.enabled
            && match self.plan.as_str() {
                "pro" | "trial" => true,
                "free" => self.manual_credits > 0 && self.available_credits > 0,
                _ => false,
            }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quota {
    pub kind: String,
    pub limit: u64,
    pub used: u64,
    pub held: u64,
    pub resets_at: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub kind: String,
    pub source: Option<String>,
    pub amount: i64,
    pub created_at: String,
    pub job_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Offers {
    pub enabled: bool,
    /// Who sells new purchases. Absent on servers that only sold through Polar.
    provider_name: Option<String>,
    currency: String,
    pub pro_price_cents: u64,
    pub pro_credits: u64,
    pub min_top_up_usd: u64,
    pub max_top_up_usd: u64,
    pub credits_per_usd: u64,
}
impl Offers {
    pub fn seller(&self) -> &str {
        self.provider_name.as_deref().unwrap_or("Polar")
    }
}

/// Payment pages this version can open. Servers hide purchases from versions
/// that don't list the provider in use.
const PROVIDERS: &str = "?providers=polar,dodo";

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Provider {
    #[default]
    Polar,
    Dodo,
}

#[derive(Deserialize)]
struct Browser {
    url: String,
    #[serde(default)]
    provider: Provider,
    id: Option<String>,
}
#[derive(Deserialize)]
struct Status {
    id: String,
    status: Payment,
}

/// Only the server can report payment outcomes. Skipped variants are local.
#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Payment {
    #[serde(skip)]
    #[default]
    Idle,
    #[serde(skip)]
    Opening,
    #[serde(skip)]
    Unanswered,
    #[serde(skip)]
    Unknown,
    #[serde(skip)]
    Rejected,
    #[serde(alias = "pending")]
    Open,
    Processing,
    Review,
    Paid,
    #[serde(alias = "expired", rename = "failed")]
    Closed,
}
impl Payment {
    pub(super) fn pending(self) -> bool {
        !matches!(
            self,
            Self::Idle | Self::Paid | Self::Closed | Self::Rejected
        )
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pending {
    request_key: String,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    units: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
}

#[derive(Default)]
pub struct Wallet {
    pub session: Option<Arc<Session>>,
    pub access: Option<Access>,
    pub offers: Option<Offers>,
    pub offers_failed: bool,
    pub top_up_usd: TextEdit,
    initialized_amount: bool,
    pub catalog: Catalog,
    pub history: Vec<Entry>,
    pub more: bool,
    pub legacy_balance: Option<u64>,
    pub history_failed: bool,
    pub error: Option<String>,
    payment: Payment,
    busy: Option<mpsc::Receiver<Answer<News>>>,
    refresh_at: Option<f64>,
    catalog_at: Option<f64>,
    pub(super) email: Option<String>,
}
pub(super) enum News {
    Snapshot {
        session: Arc<Session>,
        legacy_balance: Option<u64>,
        access: Box<Answer<Access>>,
        offers: Box<Option<Offers>>,
        catalog: Answer<Catalog>,
        history: Answer<Vec<Entry>>,
        payment: Answer<Payment>,
    },
    Catalog(Box<(Answer<Access>, Answer<Catalog>)>),
    Older(Vec<Entry>),
    Browser(String, bool),
    PurchaseRejected(String),
}
pub enum Action {
    Refresh,
    Catalog,
    Older,
    Pro,
    TopUp,
    Portal,
    Resume,
}

const STORAGE: &str = "Couldn’t update local storage. Check disk space and permissions.";
pub fn atomic(path: &Path, data: &impl Serialize) -> Answer<()> {
    let dir = path.parent().ok_or(STORAGE)?;
    std::fs::create_dir_all(dir).map_err(|_| STORAGE)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| STORAGE)?;
    serde_json::to_writer(&mut tmp, data).map_err(|_| STORAGE)?;
    tmp.as_file().sync_all().map_err(|_| STORAGE)?;
    tmp.persist(path).map_err(|_| STORAGE)?;
    Ok(())
}
// Allow a debug Rune test to restore its real device session only in the
// disposable home used by the loopback Worker integration harness.
fn joined_test() -> bool {
    #[cfg(debug_assertions)]
    if let Some(home) = std::env::var_os("EMOTION_STUDIO_JOINED_TEST").map(PathBuf::from) {
        return home.is_absolute()
            && !home.is_symlink()
            && home.join("isolated-worker-test").is_file()
            && vault::app_dir().is_ok_and(|p| p.starts_with(&home))
            && std::env::var_os("RUNE_PREFS_DIR").as_deref()
                == Some(home.join("prefs").as_os_str())
            && std::env::var_os("EMOTION_STUDIO_LIBRARY").as_deref()
                == Some(home.join("projects").as_os_str())
            && std::env::var(super::SERVER_VAR).as_deref() == Ok("http://localhost:9487");
    }
    false
}
pub fn storage(session: &Session) -> Answer<PathBuf> {
    #[cfg(any(test, debug_assertions))]
    if let Some(dir) = &session.sandbox {
        return Ok(dir.path().join(&session.scope));
    }
    if rune::is_headless() && !joined_test() {
        return Err(STORAGE.into());
    }
    Ok(vault::app_dir()
        .map_err(|_| STORAGE)?
        .join("managed")
        .join(&session.scope))
}
fn browser(page: Browser) -> Answer<String> {
    validate_browser(page.url, page.provider, super::polar_sandbox())
}

fn validate_browser(url: String, provider: Provider, sandbox: bool) -> Answer<String> {
    let uri = url.parse::<ureq::http::Uri>().map_err(|_| UNEXPECTED)?;
    let host = uri.host().unwrap_or_default();
    let within = |domain: &str| {
        host.strip_suffix(domain)
            .is_some_and(|sub| sub.is_empty() || sub.ends_with('.'))
    };
    let expected = match provider {
        Provider::Polar if sandbox => within("sandbox.polar.sh"),
        Provider::Polar => within("polar.sh"),
        // Test pages carry a `test` label, such as test.checkout.dodopayments.com.
        Provider::Dodo => {
            within("dodopayments.com") && (!sandbox || host.split('.').any(|label| label == "test"))
        }
    };
    if uri.scheme_str() != Some("https")
        || !expected
        || uri.authority().is_none_or(|a| a.as_str() != host)
        || url.contains(['\\', '\r', '\n'])
    {
        return Err("The payment page has an unexpected address. Check your account.".into());
    }
    Ok(url)
}
fn pending(path: &Path) -> Answer<Option<Pending>> {
    match std::fs::read(path) {
        Ok(b) => serde_json::from_slice(&b)
            .map(Some)
            .map_err(|_| STORAGE.into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(STORAGE.into()),
    }
}
pub(super) fn payment(api: &Session, path: &Path) -> Answer<Payment> {
    let Some(p) = pending(path)? else {
        return Ok(Payment::Idle);
    };
    let Some(id) = p.id else {
        return Ok(Payment::Unanswered);
    };
    let status: Status = api.get(&format!("billing/checkouts/{}", checked(&id)?))?;
    if status.id != id {
        return Err(UNEXPECTED.into());
    }
    if !status.status.pending() {
        std::fs::remove_file(path).map_err(|_| STORAGE)?;
    }
    Ok(status.status)
}

pub(super) fn checkout(api: &Session, path: &Path, action: Action, units: u64) -> Answer<News> {
    if matches!(action, Action::Portal) {
        let b: Browser = api.post(&format!("billing/portal{PROVIDERS}"), &json!({}))?;
        return Ok(News::Browser(browser(b)?, false));
    }
    let mut p = match (pending(path)?, action) {
        (Some(p), Action::Resume) => p,
        (None, Action::TopUp) => Pending {
            request_key: key(),
            kind: "topup".into(),
            units: Some(units),
            id: None,
        },
        (None, Action::Pro) => Pending {
            request_key: key(),
            kind: "pro".into(),
            units: None,
            id: None,
        },
        _ => return Err("Refresh the payment status first.".into()),
    };
    atomic(path, &p)?;
    let mut payload = json!({"requestKey":checked(&p.request_key)?,"kind":p.kind});
    if let Some(units) = p.units {
        payload["units"] = units.into();
    }
    let b: Browser = match api.submit_once(&format!("billing/checkouts{PROVIDERS}"), &payload) {
        Ok(b) => b,
        Err((uncertain, message)) => {
            if !uncertain && p.id.is_none() {
                std::fs::remove_file(path).map_err(|_| STORAGE)?;
            }
            return Err(message);
        }
    };
    let id = b.id.clone().ok_or(UNEXPECTED)?;
    checked(&id)?;
    if p.id.as_ref().is_some_and(|old| old != &id) {
        return Err(UNEXPECTED.into());
    }
    p.id = Some(id);
    atomic(path, &p)?;
    Ok(News::Browser(browser(b)?, true))
}

impl Wallet {
    pub fn pending(&self) -> bool {
        self.payment.pending()
    }

    pub fn can_resume(&self) -> bool {
        matches!(self.payment, Payment::Open | Payment::Unanswered)
    }

    pub fn status(&self) -> &'static str {
        match self.payment {
            Payment::Idle => "",
            Payment::Opening => "Opening checkout…",
            Payment::Unanswered => "Checkout didn’t respond. Reopen the same checkout.",
            Payment::Unknown => "Couldn’t check your payment. Refresh before buying again.",
            Payment::Rejected => {
                "Checkout couldn’t start. Check your plan and the current price before trying again."
            }
            Payment::Open => "Waiting for payment confirmation.",
            Payment::Processing => "Your payment is being confirmed.",
            Payment::Review => "Payment under review. Don’t pay again.",
            Payment::Paid => "Payment confirmed.",
            Payment::Closed => "Checkout closed without payment.",
        }
    }

    fn update_payment(&mut self, snapshot: Answer<Payment>) {
        match snapshot {
            // The refresh following a refusal sees no saved checkout. Keep the explanation
            // until the user starts another purchase or switches accounts.
            Ok(Payment::Idle) | Err(_) if self.payment == Payment::Rejected => {}
            // A delayed open state must never offer another payment after submission.
            Ok(Payment::Open | Payment::Unanswered) if self.payment == Payment::Processing => {}
            Ok(next) if self.payment == Payment::Review && next.pending() => {}
            Ok(next) => self.payment = next,
            // Preserve the last verified action on a failed refresh. On startup the pending
            // file may exist even if we could not verify the status yet.
            Err(_) if !self.pending() => self.payment = Payment::Unknown,
            Err(_) => {}
        }
    }

    fn purchase_rejected(&mut self, reason: String) {
        // A missing checkout file may also mean we failed to save it locally.
        // Never surface a generation-specific HTTP error as checkout advice.
        self.payment = Payment::Rejected;
        self.error = (reason == STORAGE).then_some(reason);
        self.refresh();
    }

    pub(super) fn set_offers(&mut self, offers: Option<Offers>) {
        let offers = offers.filter(|o| {
            o.currency == "usd"
                && (1..=1_000_000).contains(&o.pro_price_cents)
                && (1..=1_000_000_000).contains(&o.pro_credits)
                && o.min_top_up_usd > 0
                && o.min_top_up_usd <= o.max_top_up_usd
                && o.max_top_up_usd <= 1_000_000
                && (1..=1_000_000_000).contains(&o.credits_per_usd)
        });
        // A refresh may change the rate or range. Do not silently change an amount the user typed.
        if !self.initialized_amount
            && let Some(o) = &offers
        {
            self.top_up_usd = TextEdit::new(o.min_top_up_usd.to_string());
            self.initialized_amount = true;
        }
        self.offers_failed = offers.is_none();
        self.offers = offers;
    }

    /// Preview only. The checkout request contains dollars, never a client-computed grant.
    pub fn top_up_quote(&self) -> Answer<(u64, u64)> {
        let Some(o) = &self.offers else {
            return Err("Refresh to load credit pricing.".into());
        };
        let amount = self.top_up_usd.text.trim();
        let Some(usd) = amount
            .parse::<u64>()
            .ok()
            .filter(|_| amount.bytes().all(|b| b.is_ascii_digit()))
        else {
            return Err("Enter a whole USD amount.".into());
        };
        if !(o.min_top_up_usd..=o.max_top_up_usd).contains(&usd) {
            let min = credits(o.min_top_up_usd);
            if o.min_top_up_usd == o.max_top_up_usd {
                return Err(format!("Enter ${min}."));
            }
            return Err(format!("Enter ${min} to ${}.", credits(o.max_top_up_usd)));
        }
        Ok((usd, usd.checked_mul(o.credits_per_usd).ok_or(UNEXPECTED)?))
    }

    // A background refresh must honor a revocation even if the other endpoint
    // is offline. Never replace a checkout message with a transient network error.
    pub(super) fn update_catalog(&mut self, access: Answer<Access>, catalog: Answer<Catalog>) {
        if access.as_ref().is_err_and(|e| e == SIGN_IN)
            || catalog.as_ref().is_err_and(|e| e == SIGN_IN)
        {
            self.error = Some(SIGN_IN.into());
            return;
        }
        if let Ok(access) = access {
            self.access = Some(access);
        }
        if let Ok(catalog) = catalog {
            self.catalog = catalog;
        }
    }

    pub fn speech_enabled(&self) -> bool {
        self.session.is_some()
            && self.access.as_ref().is_some_and(Access::can_generate)
            && self.catalog.speech().is_some()
    }
    pub fn busy(&self) -> bool {
        self.busy.is_some()
    }
    pub fn refresh(&mut self) {
        self.refresh_at = Some(0.);
    }
    pub fn clear(&mut self) {
        if let Some(s) = self.session.take() {
            s.cancel();
        }
        *self = Self::default();
    }
    fn begin(&mut self, action: Action) {
        if self.busy() || (matches!(action, Action::Resume) && !self.can_resume()) {
            return;
        }
        let Some(email) = self.email.clone() else {
            return;
        };
        let session = self.session.clone();
        let checkout_request = matches!(action, Action::Resume | Action::Pro | Action::TopUp);
        let before = self.history.last().map(|e| e.id.clone());
        // Resume must use the persisted key and amount, even if the draft or offer changed.
        let units = if matches!(action, Action::TopUp | Action::Pro) {
            if self.pending() || self.offers.as_ref().is_none_or(|o| !o.enabled) {
                return;
            }
            match (&action, self.access.as_ref().map(|a| a.plan.as_str())) {
                (Action::TopUp, Some("pro")) => {
                    let Ok((usd, _)) = self.top_up_quote() else {
                        return;
                    };
                    usd
                }
                (Action::Pro, Some("free" | "trial")) => 0,
                _ => return,
            }
        } else {
            0
        };
        let (tx, rx) = mpsc::channel();
        self.busy = Some(rx);
        if matches!(action, Action::TopUp | Action::Pro) {
            self.payment = Payment::Opening;
        }
        if !matches!(action, Action::Catalog) {
            self.error = None;
        }
        self.refresh_at = None;
        std::thread::spawn(move || {
            let result = (|| {
                let api = match session {
                    Some(a) => a,
                    None => Session::connect(&email)?,
                };
                match action {
                    Action::Catalog => Ok(News::Catalog(Box::new((
                        api.get("ai/access"),
                        api.get("ai/catalog"),
                    )))),
                    Action::Refresh => {
                        let payment =
                            storage(&api).and_then(|dir| payment(&api, &dir.join("checkout.json")));
                        let access = Box::new(api.get("ai/access"));
                        // Older servers still offer history and an unclassified balance.
                        let legacy_balance = if access
                            .as_ref()
                            .as_ref()
                            .err()
                            .is_some_and(|e| e == super::cloud::LEGACY)
                        {
                            api.get::<serde_json::Value>("credits")
                                .ok()
                                .and_then(|v| v["balance"].as_u64())
                        } else {
                            None
                        };
                        let catalog = api.get("ai/catalog");
                        let offers = api.get(&format!("billing/offers{PROVIDERS}")).ok();
                        let history = api.get("credits/entries?limit=20");
                        Ok(News::Snapshot {
                            session: api,
                            access,
                            legacy_balance,
                            offers: Box::new(offers),
                            catalog,
                            history,
                            payment,
                        })
                    }
                    Action::Older => Ok(News::Older(api.get(&format!(
                        "credits/entries?limit=20&before={}",
                        checked(&before.ok_or(UNEXPECTED)?)?
                    ))?)),
                    _ => {
                        let path = storage(&api)?.join("checkout.json");
                        match checkout(&api, &path, action, units) {
                            Err(e)
                                if checkout_request && matches!(path.try_exists(), Ok(false)) =>
                            {
                                Ok(News::PurchaseRejected(e))
                            }
                            other => other,
                        }
                    }
                }
            })();
            let _ = tx.send(result);
        });
    }
    fn poll(&mut self, email: &str, now: f64, tx: &mut Tx) -> bool {
        if self.email.as_deref() != Some(email) {
            self.clear();
            self.email = Some(email.to_owned());
            self.refresh();
        }
        if let Some(at) = self.refresh_at
            && !self.busy()
        {
            if now >= at {
                self.begin(Action::Refresh);
            } else {
                tx.wake_at(at);
            }
        }
        // Pick up CMS model switches even when the billing page stays closed.
        // Do not disturb active purchases or replace the paged transaction history.
        if !self.busy()
            && self.refresh_at.is_none()
            && let Some(at) = self.catalog_at
        {
            if now >= at {
                self.begin(Action::Catalog);
            } else {
                tx.wake_at(at);
            }
        }
        let Some(rx) = &self.busy else {
            return false;
        };
        let news = match rx.try_recv() {
            Ok(n) => n,
            Err(mpsc::TryRecvError::Empty) => {
                tx.wake_after(Duration::from_millis(120));
                return false;
            }
            Err(_) => Err(UNEXPECTED.into()),
        };
        self.busy = None;
        match news {
            Err(e) => {
                if self.payment == Payment::Opening {
                    self.payment = Payment::Unanswered;
                }
                self.error = Some(e);
            }
            Ok(News::PurchaseRejected(reason)) => self.purchase_rejected(reason),
            Ok(News::Browser(url, pay)) => {
                if pay {
                    self.payment = Payment::Open;
                }
                if tx.open_url_redacted(&url).is_err() {
                    self.error = Some("Couldn’t open your browser.".into());
                }
            }
            Ok(News::Catalog(snapshot)) => {
                let (access, catalog) = *snapshot;
                self.update_catalog(access, catalog);
            }
            Ok(News::Older(rows)) => {
                self.more = rows.len() == 20;
                self.history.extend(rows);
            }
            Ok(News::Snapshot {
                session,
                access,
                legacy_balance,
                catalog,
                history,
                offers,
                payment,
            }) => {
                self.session = Some(session);
                self.error = (*access)
                    .as_ref()
                    .err()
                    .or_else(|| catalog.as_ref().err())
                    .or_else(|| history.as_ref().err())
                    .or_else(|| payment.as_ref().err())
                    .cloned();
                self.access = (*access).ok();
                self.catalog = catalog.unwrap_or_default();
                self.legacy_balance = legacy_balance;
                self.history_failed = history.is_err();
                self.set_offers(*offers);
                self.history = history.unwrap_or_default();
                self.more = self.history.len() == 20;
                self.update_payment(payment);
            }
        }
        if self.error.as_deref() == Some(SIGN_IN) {
            let email = self.email.clone();
            self.clear();
            self.email = email;
            self.error = Some(SIGN_IN.into());
        } else if self.pending() && self.refresh_at.is_none() {
            self.refresh_at = Some(now + 5.);
        }
        if !rune::is_headless() && self.session.is_some() {
            self.catalog_at = Some(now + 60.);
        }
        if let Some(t) = self.refresh_at.or(self.catalog_at) {
            tx.wake_at(t);
        }
        true
    }
}
impl Studio {
    pub fn wallet_action(&mut self, action: Action) {
        if !rune::is_headless() {
            self.account.wallet.begin(action);
        }
    }
    pub(super) fn poll_wallet(&mut self, now: f64, tx: &mut Tx) -> bool {
        let allowed = online() && (!rune::is_headless() || joined_test());
        #[cfg(debug_assertions)]
        let allowed = allowed
            || self
                .account
                .wallet
                .session
                .as_ref()
                .is_some_and(|s| s.simulator.is_some());
        if let State::In { email } = &self.account.state
            && allowed
        {
            self.account.wallet.poll(email, now, tx)
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_browser_rejects_production_checkout_and_portal() {
        for host in ["sandbox.polar.sh", "checkout.sandbox.polar.sh"] {
            assert!(
                validate_browser(format!("https://{host}/test"), Provider::Polar, true).is_ok()
            );
        }
        for host in [
            "polar.sh",
            "checkout.polar.sh",
            "sandbox.polar.sh@polar.sh",
            "notsandbox.polar.sh",
        ] {
            assert!(
                validate_browser(format!("https://{host}/test"), Provider::Polar, true).is_err()
            );
        }
        assert!(validate_browser("https://polar.sh/test".into(), Provider::Polar, false).is_ok());
        let dodo = |url: &str, sandbox| validate_browser(url.into(), Provider::Dodo, sandbox);
        assert!(dodo("https://test.checkout.dodopayments.com/session/x", true).is_ok());
        assert!(dodo("https://checkout.dodopayments.com/session/x", true).is_err());
    }

    #[test]
    fn browser_only_opens_pages_of_the_provider_the_server_names() {
        let open = |body| browser(serde_json::from_value::<Browser>(body).unwrap());
        let dodo = "https://checkout.dodopayments.com/session/x";
        assert!(open(json!({"url":dodo,"provider":"dodo"})).is_ok());
        // Servers before the provider field only sold through Polar.
        assert!(open(json!({"url":"https://polar.sh/x"})).is_ok());
        assert!(open(json!({"url":dodo})).is_err());
        assert!(open(json!({"url":"https://polar.sh/x","provider":"dodo"})).is_err());
        for url in [
            "http://checkout.dodopayments.com/x",
            "https://checkout.dodopayments.com:8443/x",
            "https://a@checkout.dodopayments.com/x",
            "https://evildodopayments.com/x",
            "https://dodopayments.com.example.invalid/x",
        ] {
            assert!(open(json!({"url":url,"provider":"dodo"})).is_err());
        }
        let unknown = json!({"url":dodo,"provider":"other"});
        assert!(serde_json::from_value::<Browser>(unknown).is_err());
    }

    fn offer() -> Offers {
        serde_json::from_value(json!({
            "enabled": true, "currency": "usd", "proPriceCents": 999, "proCredits": 2_800_000,
            "minTopUpUsd": 7, "maxTopUpUsd": 40, "creditsPerUsd": 150_000,
        }))
        .unwrap()
    }

    #[test]
    fn top_up_previews_the_selected_whole_dollars_within_published_limits() {
        let mut w = Wallet::default();
        assert!(w.top_up_quote().is_err());
        w.set_offers(Some(offer()));
        assert_eq!(w.top_up_usd.text, "7");
        assert_eq!(w.top_up_quote(), Ok((7, 1_050_000)));
        for invalid in [
            "",
            " ",
            "0",
            "-7",
            "+7",
            "6",
            "7.00",
            "7,5",
            "7e0",
            "41",
            "18446744073709551616",
        ] {
            w.top_up_usd = TextEdit::new(invalid);
            assert!(w.top_up_quote().is_err(), "{invalid:?}");
        }
        w.top_up_usd = TextEdit::new("40");
        assert_eq!(w.top_up_quote(), Ok((40, 6_000_000)));
    }

    #[test]
    fn top_up_refresh_preserves_the_draft_but_rechecks_the_offer() {
        let mut w = Wallet::default();
        w.set_offers(Some(offer()));
        w.top_up_usd = TextEdit::new("12");
        w.set_offers(None);
        assert!(w.offers_failed && w.top_up_quote().is_err());
        let mut revised = offer();
        revised.credits_per_usd = 75_000;
        w.set_offers(Some(revised));
        assert!(!w.offers_failed);
        assert_eq!(w.top_up_quote(), Ok((12, 900_000)));
        let mut reduced = offer();
        reduced.max_top_up_usd = 10;
        w.set_offers(Some(reduced));
        assert_eq!(w.top_up_usd.text, "12");
        assert!(w.top_up_quote().is_err());
        w.top_up_usd = TextEdit::default();
        w.set_offers(None);
        w.set_offers(Some(offer()));
        assert!(w.top_up_quote().is_err());
        w.clear();
        w.set_offers(Some(offer()));
        assert_eq!(w.top_up_usd.text, "7");
    }

    #[test]
    fn malformed_top_up_terms_cannot_enable_checkout() {
        for o in [
            Offers {
                currency: "vnd".into(),
                ..offer()
            },
            Offers {
                pro_price_cents: 0,
                ..offer()
            },
            Offers {
                pro_credits: 0,
                ..offer()
            },
            Offers {
                min_top_up_usd: 0,
                ..offer()
            },
            Offers {
                max_top_up_usd: 6,
                ..offer()
            },
            Offers {
                credits_per_usd: 0,
                ..offer()
            },
            Offers {
                credits_per_usd: u64::MAX,
                ..offer()
            },
        ] {
            let mut w = Wallet::default();
            w.set_offers(Some(o));
            assert!(w.offers_failed && w.offers.is_none());
            assert!(w.top_up_quote().is_err());
        }
    }

    // Wait for the local simulator without opening a browser or granting access.
    fn checkout_ready(wallet: &mut Wallet) {
        let response = wallet
            .busy
            .take()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert!(matches!(response, News::Browser(_, true)));
        wallet.update_payment(Ok(Payment::Open));
        assert!(wallet.pending() && wallet.can_resume());
    }

    #[test]
    fn top_up_submits_the_previewed_units_and_resumes_only_the_saved_amount() {
        let (account, sent) = crate::account::simulator::billing_fixture();
        let mut w = account.wallet;
        w.top_up_usd = TextEdit::new("12");
        w.begin(Action::TopUp);
        checkout_ready(&mut w);
        let first = sent();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0]["kind"], "topup");
        assert_eq!(first[0]["units"], 12);
        assert_eq!(first[0].as_object().unwrap().len(), 3);
        w.top_up_usd = TextEdit::new("19");
        w.begin(Action::TopUp);
        assert!(!w.busy());
        w.set_offers(None);
        w.begin(Action::Resume);
        checkout_ready(&mut w);
        let both = sent();
        assert_eq!(both.len(), 2);
        assert_eq!(both[1], first[0]);
    }

    #[test]
    fn checkout_requires_current_plan_live_sales_and_valid_units() {
        let (account, sent) = crate::account::simulator::billing_fixture();
        let mut w = account.wallet;
        w.begin(Action::Pro);
        assert!(!w.busy());
        w.top_up_usd = TextEdit::new("5.50");
        w.begin(Action::TopUp);
        assert!(!w.busy());
        w.top_up_usd = TextEdit::new("11");
        w.offers.as_mut().unwrap().enabled = false;
        w.begin(Action::TopUp);
        assert!(!w.busy());
        w.access.as_mut().unwrap().plan = "free".into();
        w.begin(Action::Pro);
        assert!(!w.busy());
        w.offers.as_mut().unwrap().enabled = true;
        w.begin(Action::TopUp);
        assert!(!w.busy() && !w.pending() && sent().is_empty());
        w.begin(Action::Pro);
        checkout_ready(&mut w);
        let requests = sent();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["kind"], "pro");
        assert!(requests[0].get("units").is_none());
    }

    #[test]
    fn stale_payment_refresh_never_reopens_a_review_or_loses_an_unanswered_checkout() {
        let (account, sent) = crate::account::simulator::billing_fixture();
        let mut w = account.wallet;
        w.update_payment(Err(UNEXPECTED.into()));
        assert!(w.pending() && !w.can_resume());
        for status in [Payment::Unanswered, Payment::Open] {
            w.update_payment(Ok(status));
            w.update_payment(Err(UNEXPECTED.into()));
            assert!(w.pending() && w.can_resume());
        }
        for status in [
            Payment::Processing,
            Payment::Open,
            Payment::Unanswered,
            Payment::Review,
            Payment::Open,
        ] {
            w.update_payment(Ok(status));
            w.update_payment(Err(UNEXPECTED.into()));
            assert!(w.pending() && !w.can_resume());
            w.begin(Action::Resume);
            w.begin(Action::TopUp);
            assert!(!w.busy() && sent().is_empty());
        }
        assert!(w.payment == Payment::Review);
        w.update_payment(Ok(Payment::Paid));
        assert!(!w.pending() && !w.can_resume());
        assert_eq!(w.status(), "Payment confirmed.");
    }

    #[test]
    fn processing_checkout_accepts_terminal_results_after_stale_open() {
        for result in [Payment::Paid, Payment::Closed] {
            let mut w = Wallet::default();
            w.update_payment(Ok(Payment::Processing));
            w.update_payment(Ok(Payment::Open));
            assert!(!w.can_resume() && w.pending());
            w.update_payment(Ok(result));
            assert!(w.payment == result && !w.pending());
        }
    }

    #[test]
    fn purchase_refusal_survives_the_offer_refresh_and_allows_a_new_checkout() {
        let (account, sent) = crate::account::simulator::billing_fixture();
        let mut w = account.wallet;
        w.purchase_rejected(super::super::cloud::problem(
            422,
            br#"{"error":{"code":"invalid_state"}}"#,
        ));
        assert_eq!(w.refresh_at, Some(0.));
        w.begin(Action::Refresh);
        let News::Snapshot {
            payment, offers, ..
        } = w
            .busy
            .take()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap()
        else {
            panic!("expected a wallet refresh")
        };
        w.set_offers(*offers);
        w.update_payment(payment);
        assert!(w.status().contains("Checkout couldn’t start") && w.error.is_none());
        assert!(!w.pending() && !w.can_resume() && sent().is_empty());
        w.begin(Action::TopUp);
        checkout_ready(&mut w);
        assert_eq!(sent().len(), 1);
    }
}
