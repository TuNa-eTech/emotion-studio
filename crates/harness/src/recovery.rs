//! Never replay a call until the service has ruled out a charge.
use std::time::Duration;

use emotion_agent::Failure;

use crate::wire::{Answer, Call, Code, Piece, State, Trouble};
use crate::{Limits, Model, Stop, history, key};

const LOOKUP_WINDOW: Duration = Duration::from_secs(40);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);

pub fn failure(trouble: Trouble) -> Failure {
    match trouble {
        Trouble::Record => Failure::Other("Couldn't save the message record. Check disk space and permissions.".into()),
        Trouble::Stopped => Failure::Stopped,
        Trouble::Lost => Failure::Other(
            "The connection was lost. I kept the last saved version. Check usage before trying again.".into(),
        ),
        Trouble::Stream(error) if error.billed => Failure::Other(
            "The answer was interrupted and may cost credits. I kept the last saved version.".into(),
        ),
        Trouble::Stream(error) => explain(error.error.code),
        Trouble::Refused(reason) => explain(reason.code),
    }
}

pub fn explain(code: Code) -> Failure {
    use Code::*;
    let words = match code {
        Unauthorized => return Failure::SignedOut,
        PlanRequired => "Upgrade your plan to use Emotion.",
        TrialDisabled => "Emotion is unavailable on this trial.",
        UnsupportedOptions => "Choose another model or effort level.",
        InsufficientCredit => "There are too few credits to start. Add credits and try again.",
        TrialQuotaExhausted => "You have used all chat messages for this trial period.",
        Filtered => "I couldn't complete this request. Try different wording.",
        ServicePaused => "Emotion is paused. Try again later.",
        RateLimited | ProviderBusy | Conflict => "Emotion is busy. Try again later.",
        ContextTooLong | BadRequest => {
            "This conversation is too large or unsupported. Try a shorter message in a new chat."
        }
        TurnBudgetExhausted => "This message reached its credit limit.",
        Closed | TurnClosed | NotFound | RequestKeyConflict => {
            "This request is no longer available. Start a new message."
        }
        ProviderFailed | ProviderTimeout | Unknown => {
            "Emotion couldn't finish the answer. I kept the last saved version."
        }
    };
    Failure::Other(words.into())
}

pub struct Budget<'a> {
    pub left: usize,
    limits: &'a Limits,
    shortened: bool,
}

impl<'a> Budget<'a> {
    pub fn new(limits: &'a Limits) -> Self {
        Self {
            left: limits.calls,
            limits,
            shortened: false,
        }
    }

    /// Returns the only key safe to send next. A failed lookup and a running
    /// call share a deadline. Neither tells us it is safe to submit anything.
    fn after_loss(
        &self,
        model: &mut dyn Model,
        lost: &str,
        stop: &Stop<'_>,
    ) -> Result<String, Trouble> {
        let now = self.limits.now;
        let deadline = now() + LOOKUP_WINDOW;
        for attempt in 0..=self.limits.polls {
            if stop.stopped() {
                return Err(Trouble::Stopped);
            }
            if now() > deadline {
                break;
            }
            match model.look_up(lost) {
                Err(Trouble::Refused(reason)) if reason.code == Code::NotFound => {
                    return Ok(lost.to_owned());
                }
                Ok(fate) if fate.key != lost => return Err(Trouble::Lost),
                Ok(fate) if fate.status == State::Failed && !fate.billed => {
                    return Ok(key());
                }
                Err(Trouble::Lost) => {}
                Ok(fate) if fate.status == State::Running => {}
                Err(Trouble::Stopped) => return Err(Trouble::Stopped),
                _ => return Err(Trouble::Lost),
            }
            let remaining = deadline.saturating_duration_since(now());
            if attempt == self.limits.polls || remaining.is_zero() {
                break;
            }
            if stop.wait(self.limits.poll.min(remaining)) {
                return Err(Trouble::Stopped);
            }
        }
        Err(Trouble::Lost)
    }

    /// None means the local limit or the service's hold ran out.
    pub fn answer(
        &mut self,
        model: &mut dyn Model,
        call: &mut Call,
        stop: &Stop<'_>,
        tell: &mut dyn FnMut(Piece),
    ) -> Result<Option<Answer>, Failure> {
        let mut call_key = key();
        let mut retries = self.limits.retries.iter();
        loop {
            if stop.stopped() {
                return Err(Failure::Stopped);
            }
            if self.left == 0 {
                return Ok(None);
            }
            self.left -= 1;
            let mut delay = None;
            match model.call(&call_key, call, stop, tell) {
                Ok(answer) => return Ok(Some(answer)),
                Err(Trouble::Refused(reason)) if reason.code == Code::TurnBudgetExhausted => {
                    return Ok(None);
                }
                Err(Trouble::Lost) => {
                    call_key = self.after_loss(model, &call_key, stop).map_err(failure)?;
                }
                Err(Trouble::Stream(error)) if !error.billed => {
                    delay = error.error.retry_after_ms.map(Duration::from_millis);
                    if delay.is_some_and(|wait| wait > MAX_RETRY_AFTER) {
                        return Err(explain(Code::ProviderBusy));
                    }
                    match error.error.code {
                        Code::Closed | Code::Filtered => return Err(explain(error.error.code)),
                        Code::ContextTooLong if self.shortened => {
                            return Err(explain(Code::ContextTooLong));
                        }
                        Code::ContextTooLong => {
                            history::shorten(&mut call.messages);
                            self.shortened = true;
                        }
                        _ => {}
                    }
                    call_key = key();
                }
                Err(trouble) => return Err(failure(trouble)),
            }
            let Some(default) = retries.next() else {
                return Err(failure(Trouble::Lost));
            };
            if stop.wait(delay.unwrap_or(*default)) {
                return Err(Failure::Stopped);
            }
        }
    }
}
