//! An isolated calculation over a copy of the draft. Only an explicit edit
//! list crosses back into the editor, through the regular atomic edit path.
use std::io::{self, Write};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

use emotion_project::Project;
use rquickjs::{CatchResultExt, CaughtError, Context as JsContext, Function, Runtime};
use serde::Deserialize;
use serde_json::Value;

use crate::{
    Stop, edit,
    tools::{Context, Output, string},
};

const TIME: Duration = Duration::from_millis(500);
const MAX_CODE: usize = 64 * 1024;
const MAX_PROJECT: usize = 4 * 1024 * 1024;
const MAX_OUTPUT: usize = 512 * 1024;
const MAX_LOG: usize = 4096;

#[derive(Deserialize)]
struct Response {
    value: Value,
    log: String,
    error: Option<ScriptError>,
}

#[derive(Deserialize)]
struct ScriptError {
    message: String,
    stack: String,
}

pub fn run(context: &mut Context<'_, '_>, args: &Value) -> Result<Output, String> {
    let code = string(args, "code")?;
    let response = evaluate(context.draft, code, context.stop);
    if context.stop.stopped() {
        return Err("Stopped.".into());
    }
    let response = response?;
    let mut log = response.log;
    log.truncate(log.floor_char_boundary(MAX_LOG));
    let mut result = if let Some(error) = response.error {
        Err(at_line(error.message, &error.stack))
    } else if response.value.get("edits").is_some() {
        edit::edit(context.draft, &response.value)
    } else {
        let value = match response.value {
            Value::String(text) => text,
            other => other.to_string(),
        };
        return Ok(Output::Reply(format!("{log}{value}")));
    };
    if !log.is_empty() {
        let text = match &mut result {
            Ok(
                Output::Reply(text)
                | Output::Edited(text)
                | Output::Filled(text)
                | Output::Released(text, _),
            )
            | Err(text) => text,
        };
        text.push('\n');
        text.push_str(&log);
    }
    result
}

// Stop serializing once the input cannot fit. Large projects should not need
// another complete copy just to discover that they exceed the script limit.
#[derive(Default)]
struct Input(Vec<u8>);

impl Write for Input {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_PROJECT - self.0.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn evaluate(project: &Project, code: &str, stop: &Stop<'_>) -> Result<Response, String> {
    if code.len() > MAX_CODE {
        return Err("Shorten the script to 64 KiB or less.".into());
    }
    let mut input = Input::default();
    serde_json::to_writer(&mut input, project)
        .map_err(|_| "Draft exceeds the 4 MiB script input limit. Use read_project by range.")?;
    // QuickJS owns its interrupt handler for the lifetime of the runtime. A
    // scoped watcher lets it see a borrowed Stop without exposing a JS API.
    std::thread::scope(|scope| {
        let (done, wait) = mpsc::channel::<()>();
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        scope.spawn(move || {
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                wait.recv_timeout(Duration::from_millis(5))
            {
                if stop.stopped() {
                    flag.store(true, Ordering::Release);
                    break;
                }
            }
        });
        let result = execute(input.0, code, cancelled);
        drop(done);
        result
    })
}

fn execute(input: Vec<u8>, code: &str, cancelled: Arc<AtomicBool>) -> Result<Response, String> {
    let runtime = Runtime::new().map_err(|_| "Cannot start JavaScript.")?;
    runtime.set_memory_limit(64 * 1024 * 1024);
    runtime.set_max_stack_size(128 * 1024);
    let start = Instant::now();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        cancelled.load(Ordering::Acquire) || start.elapsed() >= TIME
    })));
    let context = JsContext::full(&runtime).map_err(|_| "Cannot start JavaScript.")?;
    let response = context.with(|ctx| {
        let project = ctx.json_parse(input).catch(&ctx).map_err(diagnostic)?;
        let run: Function = ctx
            .eval(include_str!("script.js"))
            .catch(&ctx)
            .map_err(diagnostic)?;
        // Start the body on line one so QuickJS reports the model's line numbers.
        let body: Function = ctx
            .eval(format!("(function(project,console){{{code}\n}})"))
            .catch(&ctx)
            .map_err(diagnostic)?;
        let result: rquickjs::String = run.call((body, project)).catch(&ctx).map_err(diagnostic)?;
        let bytes = result.to_cstring().catch(&ctx).map_err(diagnostic)?;
        if bytes.len() > MAX_OUTPUT {
            return Err("Script result exceeds 512 KiB. Return fewer values or edits.".into());
        }
        serde_json::from_slice(bytes.as_bytes())
            .map_err(|_| "Return a JSON value or an edits list of modest depth.".into())
    });
    if start.elapsed() >= TIME {
        return Err("Script exceeded 500 ms. Reduce the work or check the loop.".into());
    }
    // No promise jobs are run. In particular a dynamic import cannot resolve.
    if runtime.is_job_pending() {
        return Err("Use synchronous JavaScript. Imports are unavailable.".into());
    }
    response
}

fn diagnostic(error: CaughtError<'_>) -> String {
    let (message, stack) = match error {
        CaughtError::Exception(ex) => (
            ex.message().unwrap_or_default(),
            ex.stack().unwrap_or_default(),
        ),
        other => (other.to_string(), String::new()),
    };
    at_line(message, &stack)
}

fn at_line(mut message: String, stack: &str) -> String {
    let line = stack
        .split_once("eval_script:")
        .and_then(|(_, location)| location.split(':').next())
        .and_then(|line| line.parse::<usize>().ok())
        .unwrap_or(1);
    message.truncate(message.floor_char_boundary(1024));
    format!("JavaScript line {line}: {message}")
}
