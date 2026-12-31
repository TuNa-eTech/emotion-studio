//! Signing in to Emotion Studio with the browser, by the device flow (RFC 8628).
//!
//! The app gets a code, opens the web page that approves it and asks the server until the code
//! is approved. The page then opens [`LINK`], which only brings the window back. It carries no
//! secret, as any app may claim the same scheme, and signing in works without it.
//!
//! The token never leaves this file and the encrypted store. It is not in preferences, logs or
//! anything an agent is given.
pub mod cloud;
#[cfg(test)]
mod joined;
#[cfg(all(test, unix))]
mod measure;
#[cfg(any(test, debug_assertions))]
mod simulator;
pub mod wallet;
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    time::{Duration, Instant},
};

use rune::{Tx, Waker};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;
use zeroize::Zeroizing;

use crate::{
    services::vault::{self, STUDIO},
    studio::Studio,
};

const SERVER: &str = "https://api.emotionstudio.dev";
/// Another server to sign in to, for development. Plain HTTP is only for this computer.
const SERVER_VAR: &str = "EMOTION_STUDIO_API";
pub(crate) fn polar_sandbox() -> bool {
    std::env::var("EMOTION_STUDIO_POLAR_SANDBOX").as_deref() == Ok("1")
}

fn device_page_allowed(origin: &str, page: &str, sandbox: bool) -> bool {
    if sandbox {
        return origin == "http://localhost:9087"
            && page.starts_with("http://localhost:4621/device?")
            && !page.contains(['\\', '\r', '\n']);
    }
    page.starts_with("https://") || (is_here(origin) && is_here(page))
}
/// Known to the server and to the page that approves the sign-in.
const CLIENT_ID: &str = "emotion-studio";
/// What the page opens when it is done. The scheme is declared in `Cargo.toml`.
const LINK: &str = "emotionstudio://auth/done";

/// How much longer to wait between two questions when the server says they come too fast.
const SLOWER: Duration = Duration::from_secs(5);
/// Seconds that good news stays on screen.
const SHOWN: f64 = 6.0;
const MAX_ANSWER: u64 = 64 * 1024;

const UNREACHABLE: &str = "Couldn’t reach Emotion Studio. Check your connection and try again.";
const UNEXPECTED: &str = "Emotion Studio gave an unexpected answer. Try again later.";
const EXPIRED: &str = "The sign-in page expired. Try again.";
const DENIED: &str = "The request was denied in the browser.";
const UNFINISHED: &str = "Sign-in didn’t finish. Try again.";
const NOT_SAVED: &str =
    "Couldn’t save your sign-in on this device. Check app storage and permissions.";
const NOT_REMOVED: &str =
    "Couldn’t remove your sign-in from this device. Check app storage and permissions.";

type Token = Zeroizing<String>;

#[derive(Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Out,
    /// Asking the server for a code.
    Starting,
    /// The person is in the browser.
    Waiting {
        code: String,
        url: String,
        /// The page has sent them back, so the answer is only seconds away.
        returned: bool,
    },
    /// The address is empty if the server did not tell it yet.
    In { email: String },
}

/// Something to tell after signing in or out.
#[derive(Debug, PartialEq)]
pub struct Notice {
    pub title: &'static str,
    pub detail: String,
    /// Stays until it is closed.
    pub failed: bool,
    until: Option<f64>,
}

#[derive(Default)]
pub struct Account {
    pub wallet: wallet::Wallet,
    pub state: State,
    pub notice: Option<Notice>,
    job: Option<Job>,
}

/// Work in the background. Dropping it cancels a sign-in.
struct Job {
    events: Receiver<Event>,
    _running: Sender<()>,
}

#[derive(Debug, PartialEq)]
enum Event {
    /// The page to approve the sign-in on.
    Page {
        code: String,
        url: String,
    },
    SignedIn {
        email: String,
    },
    Failed(&'static str),
    /// A sign-in saved earlier.
    Known {
        email: String,
    },
    /// The server no longer accepts the saved sign-in.
    Refused,
}

/// What the window has to do after an event.
#[derive(Debug, PartialEq)]
enum Next {
    OpenPage(String),
    ComeForward,
    Forget,
}

impl Account {
    fn notify(&mut self, title: &'static str, detail: impl Into<String>, failed: bool) {
        self.notice = Some(Notice {
            title,
            detail: detail.into(),
            failed,
            until: None,
        });
    }

    fn fail(&mut self, why: &'static str) {
        self.state = State::Out;
        self.job = None;
        self.notify("Couldn’t sign in", why, true);
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.state, State::Starting | State::Waiting { .. })
    }

    fn run(
        &mut self,
        waker: Option<Waker>,
        work: impl FnOnce(&Receiver<()>, &dyn Fn(Event) -> bool) + Send + 'static,
    ) {
        let (send, events) = mpsc::channel();
        let (running, cancelled) = mpsc::channel();
        self.job = Some(Job {
            events,
            _running: running,
        });
        std::thread::spawn(move || {
            work(&cancelled, &|event| {
                let heard = send.send(event).is_ok();
                if let Some(wake) = &waker {
                    wake();
                }
                heard
            });
            // The end of the thread is news too.
            drop(send);
            if let Some(wake) = &waker {
                wake();
            }
        });
    }

    fn next(&mut self) -> Option<Event> {
        match self.job.as_ref()?.events.try_recv() {
            Ok(event) => Some(event),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.job = None;
                self.is_busy().then_some(Event::Failed(UNFINISHED))
            }
        }
    }

    fn take(&mut self, event: Event) -> Option<Next> {
        match event {
            Event::Page { code, url } => {
                self.state = State::Waiting {
                    code,
                    url: url.clone(),
                    returned: false,
                };
                Some(Next::OpenPage(url))
            }
            Event::SignedIn { email } => {
                self.notify("You’re signed in", email.clone(), false);
                self.state = State::In { email };
                Some(Next::ComeForward)
            }
            Event::Failed(why) => {
                tracing::warn!(reason = why, "sign-in failed");
                self.fail(why);
                Some(Next::ComeForward)
            }
            Event::Known { email } => {
                self.state = State::In { email };
                None
            }
            Event::Refused => {
                self.wallet.clear();
                self.state = State::Out;
                self.notify("You’ve been signed out", "Sign in again to continue.", true);
                Some(Next::Forget)
            }
        }
    }

    /// The page opened [`LINK`]. Anything can open a link, so it changes nothing but words.
    fn come_back(&mut self, url: &str) -> bool {
        let ours = url.trim_end_matches('/').eq_ignore_ascii_case(LINK);
        if ours && let State::Waiting { returned, .. } = &mut self.state {
            *returned = true;
        }
        ours
    }
}

impl Studio {
    pub fn sign_in(&mut self) {
        if !online() || self.account.is_busy() || matches!(self.account.state, State::In { .. }) {
            return;
        }
        self.account.notice = None;
        self.account.state = State::Starting;
        self.account.run(self.chat.waker(), |cancelled, tell| {
            sign_in(&Server::chosen(), cancelled, tell);
        });
    }

    pub fn cancel_sign_in(&mut self, tx: &mut Tx) {
        // It may be over already, with a token that must not be left behind.
        self.take_account_news(tx);
        if self.account.is_busy() {
            self.account.job = None;
            self.account.state = State::Out;
        }
    }

    pub fn open_sign_in_page(&mut self, tx: &mut Tx) {
        let State::Waiting { url, .. } = &self.account.state else {
            return;
        };
        if tx.open_url_redacted(url).is_err() {
            tracing::warn!("could not open the sign-in page");
            self.account.fail(UNEXPECTED);
        }
    }

    /// Signs this device out even if the server cannot be told.
    pub fn sign_out(&mut self) {
        #[cfg(debug_assertions)]
        if rune::is_headless() && self.account.wallet.session.is_some() {
            self.account.wallet.clear();
            self.ai.managed = Default::default();
            self.account = Account::default();
            return;
        }
        self.account.job = None;
        let server = Server::chosen();
        let saved = Saved::read(&server);
        if vault::delete_account(STUDIO).is_err() {
            self.account.notify("Couldn’t sign out", NOT_REMOVED, true);
            return;
        }
        self.account.wallet.clear();
        self.ai.managed = Default::default();
        self.account.state = State::Out;
        self.account.notify(
            "You’re signed out",
            "Your projects stay on this device.",
            false,
        );
        if let Some(saved) = saved {
            std::thread::spawn(move || server.revoke(&Zeroizing::new(saved.token)));
        }
    }

    /// Shows who was signed in last, and asks the server whether they still are.
    pub fn restore_account(&mut self, waker: Waker) {
        #[cfg(debug_assertions)]
        if rune::is_headless()
            && let Some(account) = simulator::preview()
        {
            self.account = account;
            return;
        }
        if online() {
            self.account.run(Some(waker), |_, tell| {
                restore(&Server::chosen(), tell);
            });
        }
    }

    /// Takes a link the system opened with the app.
    pub fn open_link(&mut self, url: &str, tx: &mut Tx) {
        if self.account.come_back(url) {
            tx.focus_window(WINDOW);
        }
    }

    fn take_account_news(&mut self, tx: &mut Tx) -> bool {
        let mut news = false;
        while let Some(event) = self.account.next() {
            news = true;
            match self.account.take(event) {
                Some(Next::OpenPage(_)) => self.open_sign_in_page(tx),
                Some(Next::ComeForward) => tx.focus_window(WINDOW),
                Some(Next::Forget) => {
                    self.ai.managed = Default::default();
                    if let Err(error) = vault::delete_account(STUDIO) {
                        tracing::warn!(error, "a refused sign-in is still saved");
                    }
                }
                None => {}
            }
        }
        news
    }

    pub fn poll_account(&mut self, now: f64, tx: &mut Tx) -> bool {
        let news = self.take_account_news(tx) | self.poll_wallet(now, tx);
        if let Some(notice) = self.account.notice.as_mut().filter(|n| !n.failed) {
            let until = *notice.until.get_or_insert(now + SHOWN);
            if now >= until {
                self.account.notice = None;
                return true;
            }
            tx.wake_at(until);
        }
        news
    }
}

/// Rune's name for the only window.
const WINDOW: &str = "main";

/// Snapshots and UI checks reach no server, unless they name one.
fn online() -> bool {
    !rune::is_headless() || std::env::var_os(SERVER_VAR).is_some()
}

// In the background

fn sign_in(server: &Server, cancelled: &Receiver<()>, tell: &dyn Fn(Event) -> bool) {
    let signed_in = || -> Result<Option<(Token, String)>, &'static str> {
        tracing::info!(default_api = server.origin == SERVER, "starting sign-in");
        let grant = server.begin()?;
        tell(Event::Page {
            code: grant.user_code,
            url: grant.verification_uri_complete,
        });
        let every = Duration::from_secs(grant.interval.max(1));
        let until = Instant::now() + Duration::from_secs(grant.expires_in);
        let device_code = Zeroizing::new(grant.device_code);
        let Some(token) = wait(every, until, cancelled, || server.ask(&device_code))? else {
            return Ok(None);
        };
        let email = match server.person(&token) {
            Person::Is(email) => email,
            // The sign-in is good. The next start asks again.
            Person::Refused | Person::Unknown => String::new(),
        };
        let saved = Saved {
            server: server.origin.clone(),
            token: token.to_string(),
            email: email.clone(),
        };
        if saved.write().is_err() {
            server.revoke(&token);
            return Err(NOT_SAVED);
        }
        Ok(Some((token, email)))
    }();
    match signed_in {
        Ok(Some((token, email))) => {
            // Cancelled at the last moment: nobody would know they are signed in.
            if !tell(Event::SignedIn { email }) {
                let _ = vault::delete_account(STUDIO);
                server.revoke(&token);
            }
        }
        Ok(None) => {}
        Err(why) => {
            tell(Event::Failed(why));
        }
    }
}

/// Asks until there is a token. `None` if the person gave up.
fn wait(
    mut every: Duration,
    until: Instant,
    cancelled: &Receiver<()>,
    mut ask: impl FnMut() -> Answer,
) -> Result<Option<Token>, &'static str> {
    loop {
        if cancelled.recv_timeout(every) != Err(RecvTimeoutError::Timeout) {
            return Ok(None);
        }
        match ask() {
            Answer::Token(token) => return Ok(Some(token)),
            Answer::NotYet => {}
            Answer::TooFast => every += SLOWER,
            Answer::Over(why) => return Err(why),
        }
        if Instant::now() >= until {
            return Err(EXPIRED);
        }
    }
}

fn restore(server: &Server, tell: &dyn Fn(Event) -> bool) {
    let Some(saved) = Saved::read(server) else {
        return;
    };
    let token = Zeroizing::new(saved.token);
    tell(Event::Known { email: saved.email });
    match server.person(&token) {
        Person::Is(email) => tell(Event::Known { email }),
        Person::Refused => tell(Event::Refused),
        // Offline is no reason to sign anybody out.
        Person::Unknown => true,
    };
}

/// The sign-in as it is kept, encrypted. A token only goes to the server that gave it.
#[derive(Serialize, Deserialize)]
struct Saved {
    server: String,
    token: String,
    email: String,
}

impl Saved {
    fn read(server: &Server) -> Option<Self> {
        let text = vault::read_account(STUDIO).ok()?;
        Self::parse(&text, server)
    }

    fn parse(text: &str, server: &Server) -> Option<Self> {
        serde_json::from_str(text)
            .ok()
            .filter(|saved: &Self| saved.server == server.origin)
    }

    fn write(&self) -> Result<(), String> {
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        vault::save_account(STUDIO, &Zeroizing::new(text))
    }
}

// The server

#[derive(Debug, Deserialize)]
struct Grant {
    device_code: String,
    user_code: String,
    verification_uri_complete: String,
    expires_in: u64,
    interval: u64,
}

#[derive(Debug, PartialEq)]
enum Answer {
    Token(Token),
    NotYet,
    TooFast,
    Over(&'static str),
}

#[derive(Debug, PartialEq)]
enum Person {
    Is(String),
    Refused,
    Unknown,
}

struct Server {
    origin: String,
    agent: ureq::Agent,
}

impl Server {
    fn chosen() -> Self {
        if polar_sandbox() {
            return Self::new("http://localhost:9087");
        }
        let named = std::env::var(SERVER_VAR).ok();
        Self::new(named.as_deref().unwrap_or(SERVER))
    }

    fn new(origin: &str) -> Self {
        let origin = origin.trim_end_matches('/').to_owned();
        let agent = ureq::Agent::config_builder()
            .https_only(!is_here(&origin))
            .proxy(None)
            .max_redirects(0)
            // The server explains itself in the body of an error.
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        Self { origin, agent }
    }

    fn begin(&self) -> Result<Grant, &'static str> {
        let (status, body) = self
            .post("/auth/device/code", None, &json!({"client_id": CLIENT_ID}))
            .ok_or(UNREACHABLE)?;
        let grant = parse::<Grant>(&body)
            .filter(|_| status == 200)
            .ok_or(UNEXPECTED)
            .inspect_err(|_| {
                tracing::warn!(
                    endpoint = "/auth/device/code",
                    status,
                    "sign-in grant missing or invalid"
                )
            })?;
        // It is about to be opened, so it must be a web page.
        let page = &grant.verification_uri_complete;
        match device_page_allowed(&self.origin, page, polar_sandbox()) {
            true => Ok(grant),
            false => {
                tracing::warn!("sign-in verification URL rejected");
                Err(UNEXPECTED)
            }
        }
    }

    fn ask(&self, device_code: &str) -> Answer {
        let question = json!({
            "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
            "device_code": device_code,
            "client_id": CLIENT_ID,
        });
        match self.post("/auth/device/token", None, &question) {
            Some((status, body)) => {
                let result = answer(status, &body);
                match &result {
                    Answer::Over(reason) => tracing::warn!(
                        endpoint = "/auth/device/token",
                        status,
                        reason,
                        "sign-in token request failed"
                    ),
                    Answer::TooFast => tracing::warn!(
                        endpoint = "/auth/device/token",
                        status,
                        "sign-in polling slowed down"
                    ),
                    Answer::NotYet if status >= 500 => tracing::warn!(
                        endpoint = "/auth/device/token",
                        status,
                        "sign-in polling will retry"
                    ),
                    _ => {}
                }
                result
            }
            // A lost connection says nothing about the sign-in.
            None => Answer::NotYet,
        }
    }

    fn person(&self, token: &str) -> Person {
        #[derive(Deserialize)]
        struct User {
            email: String,
        }
        let request = self
            .agent
            .get(format!("{}/v1/me", self.origin))
            .header("Authorization", format!("Bearer {token}"));
        match read("/v1/me", request.call()) {
            Some((200, body)) => parse::<User>(&body).map_or_else(
                || {
                    tracing::warn!(
                        endpoint = "/v1/me",
                        status = 200,
                        "invalid account response"
                    );
                    Person::Unknown
                },
                |u| Person::Is(u.email),
            ),
            Some((status, _)) => {
                tracing::warn!(endpoint = "/v1/me", status, "account lookup failed");
                if status == 401 {
                    Person::Refused
                } else {
                    Person::Unknown
                }
            }
            None => Person::Unknown,
        }
    }

    /// Without the server the session ends by itself after some days.
    fn revoke(&self, token: &str) {
        let done = self.post("/auth/sign-out", Some(token), &json!({}));
        if !matches!(done, Some((200, _))) {
            tracing::warn!("the server was not told about the sign-out");
        }
    }

    fn post(
        &self,
        path: &'static str,
        token: Option<&str>,
        body: &serde_json::Value,
    ) -> Option<(u16, Zeroizing<Vec<u8>>)> {
        let mut request = self.agent.post(format!("{}{path}", self.origin));
        if let Some(token) = token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        read(path, request.send_json(body))
    }
}

type Reply = Result<ureq::http::Response<ureq::Body>, ureq::Error>;

// Use fixed paths only. URLs, transport error messages and bodies can contain credentials.
fn failure_kind(error: &ureq::Error) -> &'static str {
    use ureq::Error::*;
    match error {
        Timeout(_) => "timeout",
        HostNotFound => "dns",
        ConnectionFailed => "connection",
        Tls(_) | Rustls(_) => "tls",
        BadUri(_) | RequireHttpsOnly(_) => "invalid endpoint",
        BodyExceedsLimit(_) => "response too large",
        Io(_) => "io",
        _ => "other",
    }
}

fn read(endpoint: &'static str, reply: Reply) -> Option<(u16, Zeroizing<Vec<u8>>)> {
    let mut reply = reply
        .inspect_err(|error| {
            tracing::warn!(
                endpoint,
                kind = failure_kind(error),
                "account request failed"
            )
        })
        .ok()?;
    let status = reply.status().as_u16();
    tracing::info!(endpoint, status, "account API response");
    let body = reply
        .body_mut()
        .with_config()
        .limit(MAX_ANSWER)
        .read_to_vec()
        .inspect_err(|error| {
            tracing::warn!(
                endpoint,
                status,
                kind = failure_kind(error),
                "could not read account response"
            )
        })
        .ok()?;
    Some((status, Zeroizing::new(body)))
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Option<T> {
    serde_json::from_slice(body).ok()
}

fn answer(status: u16, body: &[u8]) -> Answer {
    #[derive(Deserialize)]
    struct Granted {
        access_token: String,
    }
    #[derive(Deserialize)]
    struct Refusal {
        error: String,
    }
    match status {
        200 => match parse::<Granted>(body) {
            Some(granted) => Answer::Token(Zeroizing::new(granted.access_token)),
            None => Answer::Over(UNEXPECTED),
        },
        429 => Answer::TooFast,
        500.. => Answer::NotYet,
        _ => match parse::<Refusal>(body).as_ref().map(|r| r.error.as_str()) {
            Some("authorization_pending") => Answer::NotYet,
            Some("slow_down") => Answer::TooFast,
            Some("expired_token") => Answer::Over(EXPIRED),
            Some("access_denied") => Answer::Over(DENIED),
            Some("invalid_grant") => Answer::Over(UNFINISHED),
            _ => Answer::Over(UNEXPECTED),
        },
    }
}

/// Plain HTTP on this computer.
fn is_here(url: &str) -> bool {
    url.strip_prefix("http://").is_some_and(|rest| {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let name = host
            .rsplit_once(':')
            .filter(|(_, port)| port.bytes().all(|c| c.is_ascii_digit()))
            .map_or(host, |(name, _)| name);
        matches!(name, "localhost" | "127.0.0.1" | "[::1]")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_millis(1);

    #[test]
    fn sign_in_logs_status_and_endpoint_without_response_data() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Server::new(&format!("http://{}", listener.local_addr().unwrap()));
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            assert!(stream.read(&mut request).unwrap() > 0);
            stream
                .write_all(b"HTTP/1.1 503 Unavailable\r\nContent-Length: 7\r\n\r\nprivate")
                .unwrap();
        });
        let output = tempfile::NamedTempFile::new().unwrap();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(output.reopen().unwrap())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            assert!(matches!(server.begin(), Err(UNEXPECTED)));
        });
        worker.join().unwrap();
        let log = std::fs::read_to_string(output.path()).unwrap();
        assert!(log.contains("/auth/device/code") && log.contains("503"));
        assert!(!log.contains("private"));
    }

    #[test]
    fn sandbox_sign_in_stays_on_its_local_device_page() {
        let api = "http://localhost:9087";
        let page = "http://localhost:4621/device?user_code=code";
        assert!(device_page_allowed(api, page, true));
        assert!(!device_page_allowed(SERVER, page, true));
        for bad in [
            "https://emotionstudio.dev/device?user_code=code",
            "http://localhost:4321/device?user_code=code",
            "http://localhost:4621@other.example/device?user_code=code",
        ] {
            assert!(!device_page_allowed(api, bad, true));
        }
    }

    fn later() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    #[test]
    fn sign_in_waits_for_the_browser_and_survives_a_lost_connection() {
        let (_running, cancelled) = mpsc::channel();
        let mut answers = [
            Answer::NotYet,
            answer(503, b"<html>"),
            answer(400, br#"{"error":"authorization_pending"}"#),
            answer(200, br#"{"access_token":"secret","token_type":"Bearer"}"#),
        ]
        .into_iter();
        let token = wait(SOON, later(), &cancelled, || answers.next().unwrap()).unwrap();
        assert_eq!(token.unwrap().as_str(), "secret");
        assert!(answers.next().is_none());
    }

    #[test]
    fn sign_in_ends_when_it_is_denied_expired_or_cancelled() {
        let (running, cancelled) = mpsc::channel();
        for (error, why) in [
            ("access_denied", DENIED),
            ("expired_token", EXPIRED),
            ("invalid_grant", UNFINISHED),
            ("invalid_client", UNEXPECTED),
        ] {
            let body = json!({"error": error}).to_string();
            let end = wait(SOON, later(), &cancelled, || answer(400, body.as_bytes()));
            assert_eq!(end, Err(why));
        }
        let end = wait(SOON, Instant::now(), &cancelled, || Answer::NotYet);
        assert_eq!(end, Err(EXPIRED));
        drop(running);
        let end = wait(later() - Instant::now(), later(), &cancelled, || {
            panic!("asked after it was cancelled")
        });
        assert_eq!(end, Ok(None));
    }

    #[test]
    fn asking_too_fast_slows_down() {
        assert_eq!(answer(400, br#"{"error":"slow_down"}"#), Answer::TooFast);
        assert_eq!(answer(429, b""), Answer::TooFast);
    }

    #[test]
    fn a_link_from_outside_never_signs_in() {
        let mut account = Account::default();
        assert!(account.come_back(LINK));
        assert_eq!(account.state, State::Out);
        let page = Event::Page {
            code: "ABCD".into(),
            url: "https://example.com".into(),
        };
        assert!(matches!(account.take(page), Some(Next::OpenPage(_))));
        assert!(!account.come_back("emotionstudio://auth/done?access_token=x"));
        assert!(!account.come_back("https://example.com/auth/done"));
        assert!(matches!(
            account.state,
            State::Waiting {
                returned: false,
                ..
            }
        ));
        assert!(account.come_back("emotionstudio://auth/done/"));
        assert!(matches!(
            account.state,
            State::Waiting { returned: true, .. }
        ));
    }

    #[test]
    fn the_scheme_of_the_link_is_declared_in_the_bundle() {
        let scheme = LINK.split_once("://").unwrap().0;
        assert!(include_str!("../Cargo.toml").contains(&format!("schemes = [\"{scheme}\"]")));
    }

    #[test]
    fn a_thread_that_dies_does_not_leave_the_app_waiting() {
        let mut account = Account {
            state: State::Starting,
            ..Default::default()
        };
        account.run(None, |_, _| {});
        let event = loop {
            if let Some(event) = account.next() {
                break event;
            }
            std::thread::yield_now();
        };
        assert_eq!(account.take(event), Some(Next::ComeForward));
        assert_eq!(account.state, State::Out);
        assert!(account.notice.is_some_and(|n| n.failed));
    }

    #[test]
    fn a_token_only_goes_to_the_server_that_gave_it() {
        let saved = r#"{"server":"http://localhost:8787","token":"t","email":"a@b.c"}"#;
        assert!(Saved::parse(saved, &Server::new("http://localhost:8787/")).is_some());
        assert!(Saved::parse(saved, &Server::new(SERVER)).is_none());
    }

    #[test]
    fn plain_http_is_only_for_this_computer() {
        for here in [
            "http://localhost:8787",
            "http://127.0.0.1/x",
            "http://[::1]:1/",
        ] {
            assert!(is_here(here), "{here}");
        }
        for away in [
            "https://localhost",
            "http://localhost.example.com",
            "http://localhost:1@example.com",
            "http://example.com/localhost",
        ] {
            assert!(!is_here(away), "{away}");
        }
    }
}
