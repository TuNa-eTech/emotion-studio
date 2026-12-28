//! The UI also shows preparation and automatic previews as steps. Count the
//! actual tool calls from the answers instead.
use crate::emotion::Client;
use emotion_harness::{Model, Stop, Terms, wire::*};

pub struct Meter {
    pub client: Client,
    pub tokens: u64,
    pub tools: usize,
}
impl Model for Meter {
    fn prepare(&mut self, session: &str) -> Result<(), String> {
        self.client.prepare(session)
    }
    fn checkpoint(&mut self, project: &emotion_project::Project) {
        self.client.checkpoint(project)
    }
    fn interrupted(&mut self) {
        self.client.interrupted()
    }
    fn open(&mut self) -> Result<Terms, Trouble> {
        self.client.open()
    }
    fn call(
        &mut self,
        key: &str,
        call: &Call,
        stop: &Stop<'_>,
        tell: &mut dyn FnMut(Piece),
    ) -> Result<Answer, Trouble> {
        let answer = self.client.call(key, call, stop, tell)?;
        self.tokens += answer.usage.input_tokens + answer.usage.output_tokens;
        self.tools += answer.message["tool_calls"].as_array().map_or(0, Vec::len);
        Ok(answer)
    }
    fn look_up(&mut self, key: &str) -> Result<Fate, Trouble> {
        self.client.look_up(key)
    }
    fn finish(&mut self, how: Outcome) -> Result<Turn, Trouble> {
        self.client.finish(how)
    }
}
