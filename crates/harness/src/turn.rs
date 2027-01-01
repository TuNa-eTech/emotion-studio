//! One person's message, from the first snapshot to settlement.
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::Duration;

use emotion_agent::{Event, Failure, Link, Step, StepKind};
use serde_json::{Value, json};

use crate::preview::Previews;
use crate::recovery::{Budget, explain, failure};
use crate::session::{Pressure, Session};
use crate::tools::{self, Context, Output, Tool, bound};
use crate::wire::{Answer, Call, Choice, Code, Finish, Outcome, Piece, Turn};
use crate::work::Work;
use crate::{Host, Limits, Model, Request, Stop, history, key, pictures, system};

/// Runs one message on the native worker. A missing session or stale project
/// fails before opening a paid turn. Once open, every exit attempts settlement.
pub fn run(
    link: &Link,
    model: &mut dyn Model,
    host: &mut dyn Host,
    request: Request,
) -> Result<(), Failure> {
    let instructions = if request.tools {
        system(true)
    } else {
        request
            .instructions
            .map(str::to_owned)
            .unwrap_or_else(|| system(false))
    };
    let mut messages = vec![json!({"role":"system", "content":instructions})];
    let folder = &request.folder;
    let work = Work::open(request.tools.then_some(folder.as_path()), request.base)
        .map_err(|reason| Failure::Other(reason.into()))?;
    let previous = request
        .session
        .as_deref()
        .map(|id| {
            if request.resume {
                history::read(&request.folder, id, true)
            } else {
                history::load(&request.folder, id)
            }
        })
        .transpose()?;
    let id = request.session.unwrap_or_else(key);
    if link.stopped() {
        return Err(Failure::Stopped);
    }
    work.verify_folder(folder)
        .map_err(|reason| Failure::Other(reason.into()))?;
    model.prepare(&id).map_err(Failure::Other)?;
    let terms = model.open().map_err(failure)?;
    let result = catch_unwind(AssertUnwindSafe(|| {
        let limits = &request.limits;
        let mut text = request.prompt;
        let editor_changes = previous
            .as_ref()
            .filter(|_| request.tools)
            .map(|session| crate::changes::summary(&session.project, &work.good))
            .unwrap_or_default();
        let mut session = if request.resume && let Some(mut session) = previous {
            session.resume();
            session.project.clone_from(&work.good);
            session.scenes.clone_from(&work.good.scenes);
            session
        } else {
            Session::begin(previous, &text, &work.good)
        };
        session.prefix(terms.context_tokens, &mut messages);
        if request.resume {
            messages.extend(session.last.iter().cloned());
            text.push_str("\nThe previous message was interrupted. Continue from the checked project below. Only changes present there survived. Unpublished drafts were discarded. Never repeat uncertain generation or review requests.");
        }
        let tools = if request.tools {
            if !editor_changes.is_empty() {
                text.push_str("\n\nChanged in the editor since the last answer:\n");
                text.push_str(&editor_changes);
            }
            let outline = tools::read(&work.good, &Value::Null).map_err(Failure::Other)?;
            text.push_str("\n\nCurrent project data:\n");
            text.push_str(&bound(outline, limits.result_bytes));
            let mut catalog = tools::catalog(terms.vision);
            if let Some(editor) = host.editor() {
                crate::editor::extend(&mut catalog, editor, terms.turn.held_credits);
            }
            catalog
        } else {
            Vec::new()
        };
        let content = pictures::user(text, &request.pictures, terms.vision, limits.pictures)
            .map_err(Failure::Other)?;
        let message = json!({"role":"user", "content":content});
        session.record(&message);
        messages.push(message);

        let mut conversation = Conversation {
            call: Call {
                messages,
                tools: tools.iter().map(|tool| tool.definition.clone()).collect(),
                tool_choice: if tools.is_empty() {
                    Choice::None
                } else {
                    Choice::Auto
                },
            },
            session,
            pressure: Pressure::default(),
            previews: Previews::new(terms.vision, limits.pictures),
            steps: Steps {
                link,
                tools,
                preparing: BTreeMap::new(),
            },
            stop: Stop {
                link,
                now: limits.now,
                deadline: (limits.now)() + limits.duration,
            },
            limits,
            budget: Budget::new(limits),
            turn: terms.turn,
            context_tokens: terms.context_tokens,
            folder,
            work,
            nudges: 0,
            warned: false,
            repeat: Repeat::default(),
        };
        conversation.save(&id)?;
        link.tell(Event::Session(id.clone()));
        let result = conversation.run(model, host, &id);
        conversation.session.saved(&conversation.work.base, &conversation.work.good);
        if conversation.save(&id).is_err() {
            tracing::warn!("Could not save final conversation history");
        }
        result
    }))
    .unwrap_or_else(|_| {
        Err(Failure::Other(
            "The assistant stopped unexpectedly. I kept the last saved version.".into(),
        ))
    });
    settle(model, link, &result);
    result
}

// The app can reconcile a pending bill. Reporting the conversation as failed
// here would invite the person to resubmit an already completed, paid turn.
fn settle(model: &mut dyn Model, link: &Link, result: &Result<(), Failure>) {
    let outcome = if link.stopped() || matches!(result, Err(Failure::Stopped)) {
        Outcome::Stopped
    } else if result.is_ok() {
        Outcome::Completed
    } else {
        Outcome::Failed
    };
    if model.finish(outcome).is_err() {
        tracing::warn!("Emotion could not confirm turn settlement");
    }
}

struct Conversation<'a> {
    call: Call,
    session: Session,
    pressure: Pressure,
    previews: Previews,
    steps: Steps<'a>,
    stop: Stop<'a>,
    limits: &'a Limits,
    budget: Budget<'a>,
    turn: Turn,
    context_tokens: u64,
    folder: &'a Path,
    work: Work,
    nudges: usize,
    warned: bool,
    repeat: Repeat,
}

impl Conversation<'_> {
    fn verify_folder(&self) -> Result<(), Failure> {
        self.work
            .verify_folder(self.folder)
            .map_err(|reason| Failure::Other(reason.into()))
    }

    fn save(&self, id: &str) -> Result<(), Failure> {
        // The final history snapshot runs even after Stop.
        self.verify_folder()?;
        // Recreate the fixed system message from the installed rules.
        history::save(self.folder, id, &self.session)
            .map_err(|_| Failure::Other("I couldn't save the conversation.".into()))
    }

    fn run(&mut self, model: &mut dyn Model, host: &mut dyn Host, id: &str) -> Result<(), Failure> {
        while self.can_continue()? {
            let Some(answer) = self.answer(model)? else {
                break;
            };
            let calls = answer.message["tool_calls"]
                .as_array()
                .map_or(&[][..], Vec::as_slice);
            if self.call.tools.is_empty() && (!calls.is_empty() || answer.finish != Finish::Stop) {
                return Err(Failure::Other(
                    "Incomplete answer or unexpected tool request. Your draft was kept.".into(),
                ));
            }
            self.append(answer.message.clone());
            if !calls.is_empty() {
                self.save(id)?;
            }
            let results = self.run_tools(host, calls, answer.finish);
            self.verify_folder()?;
            model.checkpoint(&self.work.good);
            if self.work.good != self.session.project {
                self.session.saved(&self.work.base, &self.work.good);
            }
            let repeated = self.tell_results(calls, results)?;
            if !calls.is_empty() {
                self.save(id)?;
            }
            if repeated {
                break;
            }
            if self.finished(answer.finish, calls.is_empty())? {
                if self.work.errors.is_empty() {
                    self.session
                        .answered(answer.message["content"].as_str().unwrap_or_default());
                }
                return Ok(());
            }
            let tokens = answer
                .usage
                .input_tokens
                .saturating_add(answer.usage.output_tokens);
            self.pressure
                .relieve(&mut self.call.messages, tokens, self.context_tokens);
        }
        model.interrupted();
        self.conclude("I reached the limit for this message and kept the last saved version.");
        Ok(())
    }

    fn can_continue(&mut self) -> Result<bool, Failure> {
        if self.steps.link.stopped() {
            return Err(Failure::Stopped);
        }
        if self.stop.stopped()
            || self.budget.left == 0
            || self.turn.used_credits >= self.turn.held_credits
        {
            return Ok(false);
        }
        let remaining = self
            .stop
            .deadline
            .saturating_duration_since((self.limits.now)());
        if !self.warned
            && (self.budget.left <= 3
                || remaining <= Duration::from_secs(120)
                || self.turn.used_credits.saturating_mul(5)
                    >= self.turn.held_credits.saturating_mul(4))
        {
            self.warned = true;
            self.prompt("The budget is nearly used. Finish the current change and answer now.");
        }
        Ok(true)
    }

    fn answer(&mut self, model: &mut dyn Model) -> Result<Option<Answer>, Failure> {
        fit(&mut self.call)?;
        // While a draft is broken, a claim that the work is done would be
        // misleading. Hold text until we know the model is still taking steps.
        let mut pending = Vec::new();
        let response = self
            .budget
            .answer(model, &mut self.call, &self.stop, &mut |piece| {
                if !self.work.errors.is_empty() && matches!(piece, Piece::Text { .. }) {
                    pending.push(piece);
                } else {
                    self.steps.piece(piece);
                }
            });
        self.steps.close();
        let answer = match response {
            Err(Failure::Stopped) if !self.steps.link.stopped() => return Ok(None),
            Ok(Some(answer)) => answer,
            other => return other,
        };
        self.turn = answer.turn.clone();
        self.steps.link.tell(Event::Context {
            tokens: answer
                .usage
                .input_tokens
                .saturating_add(answer.usage.output_tokens),
            of: Some(self.context_tokens),
        });
        if answer.message["tool_calls"]
            .as_array()
            .is_some_and(|calls| !calls.is_empty())
        {
            for piece in pending {
                self.steps.piece(piece);
            }
        }
        Ok(Some(answer))
    }

    fn run_tools(&mut self, host: &mut dyn Host, calls: &[Value], finish: Finish) -> Results {
        let mut results = Results::default();
        let mut looked = false;
        for call in calls {
            if call["function"]["name"] == "look"
                && self.steps.tools.iter().any(|tool| tool.name == "look")
            {
                // A requested frame must show preceding edits, even when the
                // model issued both tools in the same answer.
                looked = true;
                self.publish(host, &mut results);
            }
            let output = if results.failure.is_some() {
                Err("The project could not be saved. Tool not run.".into())
            } else if self.stop.stopped() {
                Err("Stopped.".into())
            } else if matches!(finish, Finish::Length | Finish::Filtered) {
                Err("Incomplete answer. Tool not run.".into())
            } else {
                if host.editor().is_some()
                    && let Err(e) = self.work.refresh(self.folder)
                {
                    results.push(Err(e.into()));
                    continue;
                }
                let vision = self.steps.tools.iter().any(|tool| tool.name == "look");
                let mut context = Context {
                    vision,
                    draft: &mut self.work.draft,
                    good: &self.work.good,
                    host,
                    stop: &self.stop,
                    pictures: &mut results.pictures,
                    waited: Duration::ZERO,
                    limit: self.limits.pictures,
                };
                let output = self.steps.execute(&mut context, &call["function"]);
                self.stop.deadline += context.waited;
                match &output {
                    Ok(Output::Filled(_)) => self.work.allow(),
                    Ok(Output::Released(_, texts)) => self.work.release_fonts(texts),
                    _ => {}
                }
                output
            };
            results.push(output);
        }
        let before = (!looked && !results.pending.is_empty() && self.previews.available())
            .then(|| self.work.good.clone());
        self.publish(host, &mut results);
        if let Some(before) = before
            && before != self.work.good
        {
            results.pictures.extend(
                self.previews
                    .draw(&before, &self.work.good, host, &self.stop),
            );
        }
        results
    }

    // Except at an explicit look, dependent edits get one review, build and
    // save. Keep each result paired with the version it actually produced.
    fn publish(&mut self, host: &mut dyn Host, results: &mut Results) {
        if results.pending.is_empty() {
            return;
        }
        let status = self.work.check(self.folder, host, &self.stop);
        let mut notes = String::new();
        let summary = match &status {
            Ok(text) => text.as_str(),
            Err(error) => {
                results.failure = Some(*error);
                error
            }
        };
        if status.is_ok()
            && self.work.errors.is_empty()
            && let Some(editor) = host.editor()
        {
            editor.published(&self.work.good, &self.stop);
            let lines = editor.notes(&self.work.good).into_iter();
            notes = lines.map(|line| line + "\n").collect();
        }
        for index in results.pending.drain(..) {
            results.text[index].insert_str(0, &format!("{summary}\n{notes}"));
        }
    }

    /// Returns true when the model has repeated an identical action four times.
    fn tell_results(&mut self, calls: &[Value], results: Results) -> Result<bool, Failure> {
        let mut repeated = false;
        for (call, mut text) in calls.iter().zip(results.text) {
            let count = self.repeat.see(&call["function"], &text);
            if count == 3 {
                text.insert_str(0, "Repeated three times. Change the input or finish.\n");
            }
            repeated |= count >= 4;
            self.append(json!({
                "role":"tool",
                "tool_call_id":call["id"],
                "content":bound(text, self.limits.result_bytes)
            }));
        }
        if let Some(reason) = results.failure {
            return Err(Failure::Other(reason.into()));
        }
        // The service requires one text result for every call before another
        // user message. Only user messages can carry the pictures from look.
        if !results.pictures.is_empty() {
            self.call
                .messages
                .push(json!({"role":"user", "content":results.pictures}));
        }
        Ok(repeated)
    }

    fn finished(&mut self, finish: Finish, no_tools: bool) -> Result<bool, Failure> {
        match finish {
            Finish::Length => {
                self.prompt("Continue where cut off. Reissue incomplete tools in full.");
                return Ok(false);
            }
            Finish::Filtered => return Err(explain(Code::Filtered)),
            _ => {}
        }
        if !no_tools {
            return Ok(false);
        }
        if self.work.errors.is_empty() {
            return Ok(true);
        }
        if self.nudges >= self.limits.nudges {
            self.conclude(
                "I couldn't apply the unfinished edits, so I kept the last saved version.",
            );
            return Ok(true);
        }
        self.nudges += 1;
        let repair = format!(
            "Repair the unsaved draft before finishing. {}",
            self.work.errors
        );
        self.prompt(&bound(repair, self.limits.result_bytes));
        Ok(false)
    }

    fn prompt(&mut self, text: &str) {
        self.append(json!({"role":"user","content":text}));
    }

    fn append(&mut self, message: Value) {
        self.session.record(&message);
        self.call.messages.push(message);
    }

    fn conclude(&mut self, text: &str) {
        self.session.answered(text);
        self.steps.link.tell(Event::Text(format!("\n\n{text}")));
    }
}

#[derive(Default)]
struct Results {
    text: Vec<String>,
    pictures: Vec<Value>,
    pending: Vec<usize>,
    failure: Option<&'static str>,
}

impl Results {
    fn push(&mut self, output: Result<Output, String>) {
        let text = match output {
            Ok(Output::Edited(text) | Output::Filled(text) | Output::Released(text, _)) => {
                self.pending.push(self.text.len());
                text
            }
            Ok(Output::Reply(text)) => text,
            Err(reason) => format!("Not applied. {reason}"),
        };
        self.text.push(text);
    }
}

#[derive(Default)]
struct Repeat {
    last: Option<(Value, String)>,
    count: usize,
}

impl Repeat {
    fn see(&mut self, function: &Value, text: &str) -> usize {
        let pair = (function.clone(), text.into());
        if self.last.as_ref() == Some(&pair) {
            self.count += 1;
        } else {
            self.last = Some(pair);
            self.count = 1;
        }
        self.count
    }
}

struct Steps<'a> {
    link: &'a Link,
    tools: Vec<Tool>,
    preparing: BTreeMap<usize, String>,
}

impl Steps<'_> {
    fn piece(&mut self, piece: Piece) {
        match piece {
            Piece::Text { text } => self.link.tell(Event::Text(text)),
            Piece::Thinking { text } => self.link.tell(Event::Thinking(text)),
            Piece::Tool { index, name, .. } => {
                if self.preparing.contains_key(&index) {
                    return;
                }
                let id = key();
                self.preparing.insert(index, id.clone());
                let label = self
                    .tools
                    .iter()
                    .find(|tool| tool.name == name)
                    .map_or("next step", |tool| tool.label);
                self.link.tell(Event::Started(Step {
                    id,
                    kind: StepKind::Other,
                    what: format!("Prepare {label}"),
                }));
            }
        }
    }

    fn close(&mut self) {
        for (_, id) in std::mem::take(&mut self.preparing) {
            self.link.tell(Event::Finished { id, error: None });
        }
    }

    fn execute(&self, context: &mut Context<'_, '_>, function: &Value) -> Result<Output, String> {
        let name = function["name"].as_str().unwrap_or_default();
        let tool = self
            .tools
            .iter()
            .find(|tool| tool.name == name)
            .ok_or_else(|| {
                let names = self.tools.iter().map(|tool| tool.name).collect::<Vec<_>>();
                format!("Unknown tool. Use {}.", names.join(", "))
            })?;
        let arguments = function["arguments"].as_str().unwrap_or_default();
        let args: Value = serde_json::from_str(arguments)
            .map_err(|error| format!("Expected a JSON object for {name}: {error}"))?;
        if !args.is_object() {
            return Err("Expected a JSON object.".into());
        }
        let id = key();
        self.link.tell(Event::Started(Step {
            id: id.clone(),
            kind: tool.kind,
            what: tools::label(context.draft, tool, &args),
        }));
        let result = (tool.run)(context, &args);
        self.link.tell(Event::Finished { id, error: None });
        result
    }
}

fn fit(call: &mut Call) -> Result<(), Failure> {
    while call.messages.len() > 600
        || call.messages.iter().map(pictures::count).sum::<usize>() > 24
        || serde_json::to_vec(call)
            .expect("calls contain only JSON values")
            .len()
            > 8 * 1024 * 1024
    {
        // Never discard the person's text or silently send the request without
        // its attachments. Older inspection pictures can be requested again.
        let Some(index) = call.messages.iter().position(pictures::look_only) else {
            return Err(explain(Code::ContextTooLong));
        };
        call.messages.remove(index);
    }
    Ok(())
}
