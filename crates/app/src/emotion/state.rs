use super::*;
use crate::{
    account::{cloud::credits, wallet},
    chat::Found,
    studio::Studio,
};
use emotion_agent::{Agent, Missing, Ready};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Charge {
    pub id: String,
    pub ceiling: u64,
    pub amount: Option<u64>,
    pub estimated: bool,
    #[serde(skip)]
    pub confirming: bool,
}
impl State {
    pub fn recovery_pending(&self) -> bool {
        self.recovery.pending
    }
}
impl Charge {
    pub fn label(&self) -> String {
        match self.amount {
            None if self.confirming => "Finishing the charge…".into(),
            None => "Charge not confirmed yet. See Plans & credits.".into(),
            Some(0) => "No credits used".into(),
            Some(n) => format!(
                "{}{} credits",
                if self.estimated { "about " } else { "" },
                credits(n)
            ),
        }
    }
}
#[derive(Default)]
pub struct State {
    pub(super) recovery: super::journal::Recovery,
    pub models: Option<Models>,
    pub button: &'static str,
    pub stopping: bool,
    pub requested: bool,
    pub result: Option<mpsc::Receiver<Client>>,
    pub pending: Vec<(String, mpsc::Receiver<Turn>)>,
    known: Option<(String, Instant)>,
    checked: Option<(String, String, u64, Instant)>,
    loading: Option<mpsc::Receiver<Result<Models, Trouble>>>,
}
fn low(required: u64, available: u64) -> String {
    format!(
        "A message needs at least {} credits available. You have {}.",
        credits(required),
        credits(available)
    )
}
fn exhausted(limit: u64, date: Option<&str>) -> String {
    let reset = date
        .map(|s| format!(" More on {}.", wallet::date(s, false)))
        .unwrap_or_default();
    format!("You've used all {limit} Emotion messages this month.{reset}")
}
pub fn refusal(r: &Reason) -> Option<String> {
    let n = |key: &str| r.details.get(key)?.as_u64();
    match r.code {
        Code::InsufficientCredit => Some(low(n("requiredCredits")?, n("availableCredits")?)),
        Code::TrialQuotaExhausted => Some(exhausted(
            n("limit")?,
            r.details.get("resetsAt").and_then(|v| v.as_str()),
        )),
        _ => None,
    }
}
impl Studio {
    pub fn emotion_consent(&self) -> Option<PathBuf> {
        let api = self.account.wallet.session.as_ref()?;
        Some(wallet::storage(api).ok()?.join("emotion-consent.json"))
    }
    pub fn needs_consent(&self) -> bool {
        self.chat.choice.agent == Agent::Emotion && !self.project_trusted() && self.first_emotion()
    }
    pub fn first_emotion(&self) -> bool {
        !self
            .emotion_consent()
            .is_some_and(|p| std::fs::read(p).is_ok_and(|v| v == b"true"))
    }
    pub fn emotion_entry(&self) -> Option<&Entry> {
        let model = self.chat.model().0?.id.as_deref()?;
        self.chat
            .emotion
            .models
            .as_ref()?
            .models
            .iter()
            .find(|m| m.id == model)
    }
    pub fn emotion_action(&mut self, tx: &mut rune::Tx) {
        match self.chat.emotion.button {
            "Sign in" => self.sign_in(),
            "Add credits" | "See plans" => self.open_billing("emotion", tx),
            _ => {
                self.chat.emotion.recovery.last = None;
                self.chat.emotion.checked = None;
                self.chat.emotion.requested = true;
            }
        }
    }
    pub fn refresh_emotion(&mut self) {
        self.chat.emotion.checked = None;
        self.chat.emotion.requested = true;
        self.account.wallet.refresh();
    }
    /// Takes in what the turns of this project cost.
    pub(crate) fn settle_bills(&mut self) -> bool {
        let mut bills = Vec::new();
        self.chat.emotion.pending.retain(|(id, rx)| {
            match rx.try_recv() {
                Ok(bill) => bills.push((id.clone(), Some(bill))),
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(_) => bills.push((id.clone(), None)),
            }
            false
        });
        if !bills.is_empty() {
            self.chat.emotion.recovery.last = None;
            for (id, bill) in bills {
                self.chat.chats.settle(&id, bill.as_ref());
                self.settle_writing(&id, bill.as_ref());
            }
            self.save_chats();
            self.refresh_emotion();
            return true;
        }
        false
    }

    pub fn poll_emotion(&mut self) -> bool {
        let mut news = self.default_writing_agent() | self.settle_bills();
        let a = Agent::Emotion;
        let wanted = self.chat.choice.agent == a
            || self.dna_chat.choice.agent == a
            || self.brand.chat.choice.agent == a
            || self.chat.emotion.requested;
        let Some(api) = self.account.wallet.session.clone() else {
            self.chat.emotion.recovery.last = None;
            if self.chat.emotion.checked.take().is_some()
                || self.chat.emotion.button != "Sign in"
                || self.chat.found(a).is_none()
            {
                self.chat.emotion.known = None;
                self.chat.emotion.models = None;
                self.chat.emotion.loading = None;
                self.unavailable("Sign in to use Emotion.".into(), "Sign in");
                return true;
            }
            return news;
        };
        news |= self.recover_messages(&api);
        let access = self.account.wallet.access.as_ref();
        let plan = access.map_or("", |v| v.plan.as_str());
        let balance = access.map_or(u64::MAX, |v| v.available_credits);
        let state = &mut self.chat.emotion;
        let stale = state.checked.as_ref().is_none_or(|(scope, p, b, t)| {
            scope != &api.scope
                || p != plan
                || *b != balance
                || t.elapsed() >= Duration::from_secs(300)
        });
        if stale && (wanted || state.loading.is_some()) {
            state.checked = Some((api.scope.clone(), plan.into(), balance, Instant::now()));
            let first = state
                .known
                .as_ref()
                .is_none_or(|(scope, _)| scope != &api.scope);
            if first {
                state.models = None;
                state.known = None;
            }
            let (tx, rx) = mpsc::channel();
            state.loading = Some(rx);
            if first {
                self.chat.set_found(a, Found::Looking);
            }
            let wake = self.chat.waker();
            std::thread::spawn(move || {
                let _ = tx.send(api.agent_models());
                if let Some(w) = wake {
                    w()
                }
            });
            return true;
        }
        let Some(result) = state.loading.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return news;
        };
        state.loading = None;
        if matches!(&result,Err(Trouble::Refused(r)) if r.code==Code::Unauthorized) {
            state.known = None;
            state.models = None;
            self.unavailable("Sign in to use Emotion.".into(), "Sign in");
            return true;
        }
        let Ok(mut list) = result else {
            if state.known.as_ref().is_some_and(|(scope, time)| {
                scope == &api.scope && time.elapsed() < Duration::from_secs(3600)
            }) {
                return news;
            }
            state.models = None;
            state.known = None;
            self.unavailable(
                "Couldn’t reach Emotion. Check your connection.".into(),
                "Check again",
            );
            return true;
        };
        list.models.sort_by_key(|m| !m.is_default);
        let status = list.status;
        let quota = list.quota.clone();
        let models = list
            .models
            .iter()
            .map(|m| emotion_agent::Model {
                id: Some(m.id.clone()),
                name: m.name.clone(),
                efforts: m
                    .efforts
                    .iter()
                    .map(|e| format!("{e:?}").to_lowercase())
                    .collect(),
            })
            .collect::<Vec<_>>();
        state.known = Some((api.scope.clone(), Instant::now()));
        state.models = Some(list);
        match status {
            Availability::PlanRequired => self.unavailable(
                "Use granted credits or upgrade to Pro to chat with Emotion.".into(),
                "See plans",
            ),
            Availability::TrialDisabled => self.unavailable(
                "Emotion isn’t available on Trial right now.".into(),
                "See plans",
            ),
            Availability::Ready if !models.is_empty() => {
                self.chat.emotion.button = "Check again";
                self.chat.set_found(a, Found::Ready(Ready { models }));
                let min = self
                    .chat
                    .emotion
                    .models
                    .as_ref()
                    .unwrap()
                    .models
                    .iter()
                    .map(|m| m.ceiling_credits.div_ceil(5))
                    .min()
                    .unwrap();
                if let Some(q) = quota.filter(|q| q.used.saturating_add(q.held) >= q.limit) {
                    self.unavailable(exhausted(q.limit, q.resets_at.as_deref()), "See plans");
                } else if balance < min {
                    self.unavailable(low(min, balance), "Add credits");
                }
            }
            _ => self.unavailable(
                "Emotion is unavailable right now. Try again later.".into(),
                "Check again",
            ),
        }
        self.default_writing_agent();
        true
    }
    fn unavailable(&mut self, words: String, button: &'static str) {
        self.chat.emotion.button = button;
        self.chat
            .set_found(Agent::Emotion, Found::Missing(Missing::Broken(words)));
    }
}
