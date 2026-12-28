//! Public service contract. Keep assistant messages opaque, including extensions.
use crate::Stop;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::Read,
    sync::mpsc,
    time::{Duration, Instant},
};

/// Whether the signed-in person can start a turn.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Ready,
    PlanRequired,
    TrialDisabled,
    Paused,
}

/// A reasoning level offered by the selected model.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    Low,
    Medium,
    High,
}

/// Which part of Studio initiated the conversation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    Chat,
    Dna,
    Brand,
}

/// A turn may still be closing while its last call settles.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Open,
    Closing,
    Settled,
}

/// Why the model stopped writing this answer.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Finish {
    Stop,
    ToolCalls,
    Length,
    Filtered,
}

/// How Studio ended the whole turn, sent when closing it.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Completed,
    Stopped,
    Failed,
}

/// The service's record of one call whose stream was lost.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Running,
    Done,
    Failed,
}

/// Whether the model may choose a tool for this call.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Auto,
    None,
}

/// Service refusals and stream errors. New codes must not hide the billed flag.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    BadRequest,
    Unauthorized,
    TurnBudgetExhausted,
    NotFound,
    RequestKeyConflict,
    Conflict,
    TurnClosed,
    RateLimited,
    ServicePaused,
    InsufficientCredit,
    PlanRequired,
    TrialDisabled,
    UnsupportedOptions,
    TrialQuotaExhausted,
    ProviderBusy,
    ProviderFailed,
    ProviderTimeout,
    ContextTooLong,
    Filtered,
    Closed,
    #[serde(other)]
    Unknown,
}

/// The current account's available models and any trial allowance.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Models {
    pub status: Availability,
    pub models: Vec<Entry>,
    pub quota: Option<Quota>,
}

/// Trial messages used and held, with a reset date when known.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quota {
    pub kind: String,
    pub limit: u64,
    pub used: u64,
    pub held: u64,
    pub resets_at: Option<String>,
}

/// A public model choice and the limits displayed in Studio.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub vision: bool,
    pub context_tokens: u64,
    pub max_output_tokens: u64,
    pub efforts: Vec<Effort>,
    pub default_effort: Option<Effort>,
    pub ceiling_credits: u64,
}

/// Opens a turn. The request key identifies this exact message and selection.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Open {
    pub request_key: String,
    pub model: String,
    pub effort: Option<Effort>,
    pub feature: Feature,
}

/// The service's view of the turn, including the hold and any settled charge.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub id: String,
    pub status: Status,
    pub model: String,
    pub effort: Option<Effort>,
    pub feature: Feature,
    pub ceiling_credits: u64,
    pub held_credits: u64,
    pub used_credits: u64,
    pub charged_credits: Option<u64>,
    pub calls: u64,
    pub estimated: bool,
    pub created_at: String,
    pub expires_at: String,
}

/// A single submission, with all prior messages and the tools on offer.
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Call {
    pub messages: Vec<Value>,
    pub tools: Vec<Value>,
    pub tool_choice: Choice,
}

/// Token counts for one call. Cached input is included in the input total.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub output_tokens: u64,
    pub estimated: bool,
}

/// The terminal done event. Return the message unchanged on later calls.
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub message: Value,
    pub finish: Finish,
    pub usage: Usage,
    pub turn: Turn,
}

/// A lost call's status. Billing is final only after it stops running.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fate {
    pub key: String,
    pub status: State,
    pub billed: bool,
    pub turn: Turn,
}

/// Requests settlement of a turn, including one stopped by the person.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Close {
    pub outcome: Outcome,
}

/// The JSON envelope returned when the service refuses to start a stream.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Refusal {
    pub error: Reason,
}

/// The service's explanation and extra fields such as credit amounts or dates.
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reason {
    pub code: Code,
    pub message: String,
    pub retry_after_ms: Option<u64>,
    #[serde(flatten)]
    pub details: serde_json::Map<String, Value>,
}

/// The terminal error event, including the cost status of this call.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamError {
    pub error: Reason,
    pub billed: bool,
    pub turn: Turn,
}

/// What the connection knows about a failed request.
#[derive(Debug)]
pub enum Trouble {
    /// The service rejected it before the stream started. No charge.
    Refused(Reason),
    /// The service explicitly reported whether the call cost anything.
    Stream(Box<StreamError>),
    /// Delivery or billing is uncertain. Look up the call before any retry.
    Lost,
    /// Persistence failed before submission.
    Record,
    /// The user stopped the run or the active time expired.
    Stopped,
}

impl Trouble {
    /// Only a refusal or an explicit unbilled error rules out a charge.
    pub fn may_be_billed(&self) -> bool {
        match self {
            Self::Record | Self::Refused(_) => false,
            Self::Stream(error) => error.billed,
            Self::Lost | Self::Stopped => true,
        }
    }
}

/// An in-progress update for Chat. Only the final answer authorizes tools.
#[derive(Deserialize, PartialEq)]
#[serde(tag = "event", content = "data", rename_all = "snake_case")]
pub enum Piece {
    Text {
        text: String,
    },
    Thinking {
        text: String,
    },
    Tool {
        index: usize,
        name: String,
        chars: usize,
    },
}

pub(crate) fn valid_message(m: &Value) -> bool {
    m["role"] == "assistant"
        && (m["content"].is_string() || m["tool_calls"].is_array())
        && (m["tool_calls"].is_null()
            || m["tool_calls"].as_array().is_some_and(|a| {
                a.iter().all(|c| {
                    c["id"].is_string()
                        && c["function"]["name"].is_string()
                        && c["function"]["arguments"].is_string()
                })
            }))
}

/// Stops waiting even when the underlying read is blocked. The transport must
/// also bound its own reads so its reader thread can eventually be reclaimed.
pub fn listen(
    reader: impl Read + Send + 'static,
    stop: &Stop<'_>,
    silence: Duration,
    tell: impl FnMut(Piece),
) -> Result<Answer, Trouble> {
    connect(move || Ok(reader), stop, silence, tell)
}

/// Send and read on one thread. The stream silence clock starts after headers.
/// Dropping the listener while connecting prevents a subsequent blocking read.
pub fn connect<R: Read>(
    send: impl FnOnce() -> Result<R, Trouble> + Send + 'static,
    stop: &Stop<'_>,
    silence: Duration,
    mut tell: impl FnMut(Piece),
) -> Result<Answer, Trouble> {
    if stop.stopped() {
        return Err(Trouble::Stopped);
    }
    let (ready, headers) = mpsc::sync_channel(0);
    let (tx, rx) = mpsc::sync_channel(4);
    std::thread::spawn(move || {
        let mut reader = match send() {
            Ok(r) => r,
            Err(e) => {
                let _ = ready.send(Err(e));
                return;
            }
        };
        if ready.send(Ok(())).is_err() {
            return;
        }
        let mut buf = [0; 8192];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    loop {
        if stop.stopped() {
            return Err(Trouble::Stopped);
        }
        match headers.recv_timeout(Duration::from_millis(10)) {
            Ok(result) => {
                result?;
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => return Err(Trouble::Lost),
        }
    }
    let mut last = Instant::now();
    let mut line = Vec::new();
    let mut event = String::new();
    let mut data = String::new();
    loop {
        if stop.stopped() {
            return Err(Trouble::Stopped);
        }
        let left = silence.checked_sub(last.elapsed()).ok_or(Trouble::Lost)?;
        let bytes = match rx.recv_timeout(left.min(Duration::from_millis(10))) {
            Ok(bytes) => bytes,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            _ => return Err(Trouble::Lost),
        };
        last = Instant::now();
        for b in bytes {
            if line.len() + data.len() > 8 * 1024 * 1024 {
                return Err(Trouble::Lost);
            }
            if b != b'\n' {
                line.push(b);
                continue;
            }
            let s = std::str::from_utf8(&line)
                .map_err(|_| Trouble::Lost)?
                .trim_end_matches('\r');
            if s.is_empty() {
                match event.as_str() {
                    "done" => {
                        let answer: Answer =
                            serde_json::from_str(&data).map_err(|_| Trouble::Lost)?;
                        if !valid_message(&answer.message) {
                            return Err(Trouble::Lost);
                        }
                        return Ok(answer);
                    }
                    "error" => {
                        return Err(Trouble::Stream(
                            serde_json::from_str(&data).map_err(|_| Trouble::Lost)?,
                        ));
                    }
                    "text" | "thinking" | "tool" => {
                        let value: Value =
                            serde_json::from_str(&data).map_err(|_| Trouble::Lost)?;
                        tell(
                            serde_json::from_value(serde_json::json!({"event":event,"data":value}))
                                .map_err(|_| Trouble::Lost)?,
                        )
                    }
                    _ => {}
                }
                event.clear();
                data.clear();
            } else if let Some((key, value)) = s.split_once(':') {
                let value = value.strip_prefix(' ').unwrap_or(value);
                match key {
                    "event" => event = value.into(),
                    "data" => {
                        data.push_str(value);
                        data.push('\n')
                    }
                    _ => {}
                }
            }
            line.clear();
        }
    }
}

// Even formatting a failed Result on the desktop must not disclose the
// conversation, inline images, tool arguments or arbitrary provider errors.
macro_rules! private_payload {
    ($($ty:ty),+) => {$(
        impl std::fmt::Debug for $ty {
            fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
                f.debug_struct(stringify!($ty)).finish_non_exhaustive()
            }
        }
    )+};
}
private_payload!(Call, Answer, Reason, Piece);
