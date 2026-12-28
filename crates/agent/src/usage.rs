//! Optional counters for a CLI turn. Only aggregate numbers cross the reader boundary.
use super::*;
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

#[derive(Clone, Copy, Default)]
pub struct Usage {
    pub calls: Option<usize>,
    pub tokens: Option<u64>,
}
struct Meter {
    inner: Box<dyn Reader>,
    ids: HashSet<String>,
    counts: Arc<Mutex<Usage>>,
}
impl Reader for Meter {
    fn read(&mut self, line: &Value) -> Vec<Event> {
        let events = self.inner.read(line);
        let mut counts = self.counts.lock().unwrap();
        match text(line, "/type") {
            "assistant" => {
                if let Some(id) = line["message"]["id"].as_str() {
                    self.ids.insert(id.to_owned());
                    counts.calls = Some(self.ids.len())
                }
            }
            "result" | "turn.completed" => {
                let u = &line["usage"];
                counts.tokens = u["input_tokens"]
                    .as_u64()
                    .zip(u["output_tokens"].as_u64())
                    .map(|(i, o)| {
                        i + o
                            + number(u, "/cache_read_input_tokens")
                            + number(u, "/cache_creation_input_tokens")
                    });
            }
            _ => {}
        }
        events
    }
}
impl Run {
    /// Start a personal agent with the normal Chat command and permissions.
    pub fn measured(turn: &Turn, tools: &Tools) -> (Self, Arc<Mutex<Usage>>) {
        let counts = Arc::default();
        let mut spec = start(turn);
        spec.reader = Box::new(Meter {
            inner: spec.reader,
            ids: HashSet::new(),
            counts: Arc::clone(&counts),
        });
        (
            Self::launch(
                turn.agent,
                &turn.folder,
                Some(&turn.command.1),
                spec,
                tools,
                || {},
            ),
            counts,
        )
    }
}
