//! Account-scoped snapshots. Only an authenticated refresh grants access.
//! The pending browser action survives restart without saving a checkout URL.
use super::{
    State, Studio, Tx, UNEXPECTED,
    cloud::{SIGN_IN, Session, checked, key},
    online, vault,
};
use emotion_ai_core::{Answer, visual::Catalog};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::Duration,
};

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
    pub period_end: Option<String>,
    pub quotas: Vec<Quota>,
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
    pub pro_price_cents: u64,
    pub pro_credits: u64,
    pub min_top_up_usd: u64,
    pub credits_per_usd: u64,
}
#[derive(Deserialize)]
struct Browser {
    url: String,
    id: Option<String>,
}
#[derive(Deserialize)]
struct Status {
    id: String,
    status: String,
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
    pub catalog: Catalog,
    pub history: Vec<Entry>,
    pub more: bool,
    pub legacy_balance: Option<u64>,
    pub history_failed: bool,
    pub error: Option<String>,
    pub pending: bool,
    pub status: String,
    busy: Option<mpsc::Receiver<Answer<News>>>,
    refresh_at: Option<f64>,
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
        payment: Answer<(String, bool)>,
    },
    Older(Vec<Entry>),
    Browser(String, bool),
    PurchaseRejected(String),
}
pub enum Action {
    Refresh,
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
pub(super) fn browser(url: String) -> Answer<String> {
    let uri = url.parse::<ureq::http::Uri>().map_err(|_| UNEXPECTED)?;
    let host = uri.host().unwrap_or_default();
    if uri.scheme_str() != Some("https")
        || !(host == "polar.sh" || host.ends_with(".polar.sh"))
        || uri.authority().is_none_or(|a| a.as_str() != host)
        || url.contains(['\\', '\r', '\n'])
    {
        return Err("Polar sent an unexpected address. Check your account.".into());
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
pub(super) fn payment(api: &Session, path: &Path) -> Answer<(String, bool)> {
    let Some(p) = pending(path)? else {
        return Ok((String::new(), false));
    };
    let Some(id) = p.id else {
        return Ok((
            "Checkout didn’t respond. Reopen the same checkout.".into(),
            true,
        ));
    };
    let status: Status = api.get(&format!("billing/checkouts/{}", checked(&id)?))?;
    if status.id != id {
        return Err(UNEXPECTED.into());
    }
    let message = match status.status.as_str() {
        "paid" => "Payment confirmed.",
        "failed" | "expired" => "Checkout closed without payment.",
        "review" => return Ok(("Payment under review. Don’t pay again.".into(), true)),
        "pending" | "open" | "processing" => {
            return Ok(("Waiting for Polar to confirm payment.".into(), true));
        }
        _ => return Err(UNEXPECTED.into()),
    };
    std::fs::remove_file(path).map_err(|_| STORAGE)?;
    Ok((message.into(), false))
}

pub(super) fn checkout(api: &Session, path: &Path, action: Action, units: u64) -> Answer<News> {
    if matches!(action, Action::Portal) {
        let b: Browser = api.post("billing/portal", &json!({}))?;
        return Ok(News::Browser(browser(b.url)?, false));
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
    let b: Browser = match api.submit_once("billing/checkouts", &payload) {
        Ok(b) => b,
        Err((uncertain, message)) => {
            if !uncertain && p.id.is_none() {
                std::fs::remove_file(path).map_err(|_| STORAGE)?;
            }
            return Err(message);
        }
    };
    let id = b.id.ok_or(UNEXPECTED)?;
    checked(&id)?;
    if p.id.as_ref().is_some_and(|old| old != &id) {
        return Err(UNEXPECTED.into());
    }
    p.id = Some(id);
    atomic(path, &p)?;
    Ok(News::Browser(browser(b.url)?, true))
}

impl Wallet {
    pub fn speech_enabled(&self) -> bool {
        self.session.is_some()
            && self
                .access
                .as_ref()
                .is_some_and(|a| a.enabled && matches!(a.plan.as_str(), "pro" | "trial"))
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
        if self.busy() {
            return;
        }
        let Some(email) = self.email.clone() else {
            return;
        };
        let session = self.session.clone();
        let checkout_request = matches!(action, Action::Resume | Action::Pro | Action::TopUp);
        let before = self.history.last().map(|e| e.id.clone());
        let units = self.offers.as_ref().map_or(0, |o| o.min_top_up_usd);
        let pro = self.access.as_ref().is_some_and(|a| a.plan == "pro");
        if matches!(action, Action::TopUp | Action::Pro)
            && (self.offers.as_ref().is_none_or(|o| !o.enabled)
                || matches!(action, Action::TopUp) != pro)
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.busy = Some(rx);
        if checkout_request {
            self.pending = true;
        }
        self.error = None;
        self.refresh_at = None;
        std::thread::spawn(move || {
            let result = (|| {
                let api = match session {
                    Some(a) => a,
                    None => Session::connect(&email)?,
                };
                match action {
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
                        let offers = api.get("billing/offers").ok();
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
                self.error = Some(e);
            }
            Ok(News::PurchaseRejected(reason)) => {
                self.pending = false;
                self.status.clear();
                self.error = Some(reason);
                self.refresh();
            }
            Ok(News::Browser(url, pay)) => {
                if pay {
                    self.pending = true;
                    self.status = "Waiting for payment confirmation.".into();
                }
                if tx.open_url_redacted(&url).is_err() {
                    self.error = Some("Couldn’t open your browser.".into());
                }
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
                self.offers = *offers;
                self.history = history.unwrap_or_default();
                self.more = self.history.len() == 20;
                if let Ok((status, pending)) = payment {
                    self.pending = pending;
                    self.status = status;
                }
            }
        }
        if self.error.as_deref() == Some(SIGN_IN) {
            let email = self.email.clone();
            self.clear();
            self.email = email;
            self.error = Some(SIGN_IN.into());
        } else if self.pending && self.refresh_at.is_none() {
            self.refresh_at = Some(now + 5.);
        }
        if let Some(t) = self.refresh_at {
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
