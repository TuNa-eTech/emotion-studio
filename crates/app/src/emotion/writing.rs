//! One approved text payload, using either the existing isolated CLI or a tool-free native run.
use super::*;
use crate::{chat::Found, studio::Studio};
use emotion_agent::{Agent, Run, Writing};
use std::path::Path;

pub type Receipt = Option<mpsc::Receiver<Client>>;

impl Studio {
    pub fn wait_for_writing(&mut self) {
        let start = std::time::Instant::now();
        while rune::is_headless()
            && start.elapsed() < Duration::from_secs(5)
            && (self.dna_chat.job.is_some()
                || self.brand.chat.busy()
                || !self.chat.emotion.pending.is_empty())
        {
            std::thread::sleep(Duration::from_millis(5));
            self.poll_brand_chat();
            self.poll_dna_chat();
            self.poll_emotion();
        }
    }
    pub fn default_writing_agent(&mut self) -> bool {
        if !self.dna_chat.unpicked && !self.brand.chat.unpicked {
            return false;
        }
        if (!self.chat.selected_agent || !Writing::available(self.chat.choice.agent))
            && self.account.wallet.session.is_some()
        {
            self.chat.emotion.requested = true;
            match self.chat.writing_programs() {
                None => return false,
                Some(false) => match self.chat.found(Agent::Emotion) {
                    None | Some(Found::Looking) => return false,
                    Some(Found::Ready(_)) => {
                        if self.dna_chat.unpicked && !self.dna_chat.blocked() {
                            self.dna_chat.choice.agent = Agent::Emotion;
                        }
                        if self.brand.chat.unpicked && !self.brand.chat.busy() {
                            self.brand.chat.choice.agent = Agent::Emotion;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        self.dna_chat.unpicked = false;
        self.brand.chat.unpicked = false;
        true
    }
    pub fn approved_model(&self, choice: &crate::chat::Choice, id: Option<&str>) -> String {
        if choice.agent == Agent::Emotion
            && let Some(Found::Ready(ready)) = self.chat.found(Agent::Emotion)
            && let Some(m) = ready.models.iter().find(|m| m.id.as_deref() == id)
        {
            return choice
                .effort(m)
                .map_or_else(|| m.name.clone(), |e| format!("{} · {e}", m.name));
        }
        id.unwrap_or("Default model").into()
    }
    pub fn writing_notice(&self, model: Option<&str>) -> String {
        let Some(m) = self
            .chat
            .emotion
            .models
            .as_ref()
            .and_then(|v| v.models.iter().find(|m| Some(m.id.as_str()) == model))
        else {
            return "Check your Emotion account before sending.".into();
        };
        let first = if self.first_emotion() {
            "Our service forwards the approved text and instructions to our chosen AI provider and does not keep them. In project chat this can include pictures, project text, timing, scene code, frames and tool results. "
        } else {
            ""
        };
        format!(
            "{first}Text only. Uses up to {} credits.",
            crate::account::cloud::credits(m.ceiling_credits)
        )
    }
    pub fn run_writing_chat(
        &mut self,
        writing: Writing,
        feature: Feature,
        scratch: &Path,
    ) -> Result<(Run, Receipt), String> {
        let wake = self.chat.waker();
        let notify = move || {
            if let Some(w) = &wake {
                w()
            }
        };
        if writing.agent != Agent::Emotion {
            return writing
                .run(scratch, self.chat.tools(), notify)
                .map(|run| (run, None))
                .ok_or_else(|| "Choose a text-only agent.".into());
        }
        let api = self
            .account
            .wallet
            .session
            .clone()
            .ok_or("Sign in to use Emotion.")?;
        let entry = self
            .chat
            .emotion
            .models
            .as_ref()
            .and_then(|v| {
                v.models
                    .iter()
                    .find(|m| Some(&m.id) == writing.model.as_ref())
            })
            .ok_or("Check your Emotion account.")?
            .clone();
        let (choice, folder) = match feature {
            Feature::Dna => (&self.dna_chat.choice, ".creative-dna"),
            Feature::Brand => (&self.brand.chat.choice, ".brand-kits"),
            _ => return Err("Choose a text-only chat.".into()),
        };
        let Some(Found::Ready(ready)) = self.chat.found(Agent::Emotion) else {
            return Err("Check your Emotion account.".into());
        };
        let effort = choice
            .model(ready)
            .and_then(|m| choice.effort(m))
            .and_then(|v| serde_json::from_value(v.into()).ok());
        let mut client = Client::new(api, entry, effort);
        client.wake = self.chat.waker();
        client.track(&self.projects.library().root().join(folder), feature, 0, 0);
        if let Some(journal) = client.journal.as_mut() {
            match feature {
                Feature::Dna => journal.transcript(&self.dna_chat.id),
                Feature::Brand if !self.brand.chat.editor => {
                    journal.transcript(&self.brand.chat.id)
                }
                _ => {}
            }
        }
        if self.first_emotion() {
            crate::account::wallet::atomic(
                &self.emotion_consent().ok_or("Sign in to use Emotion.")?,
                &true,
            )
            .map_err(|_| "Couldn’t save your choice.")?;
        }
        self.chat.emotion.recovery.last = None;
        self.chat.emotion.recovery.pending = true;
        let mut request =
            emotion_harness::Request::new(scratch.into(), Project::new("Writing"), writing.prompt);
        request.tools = false;
        request.instructions = Some(writing.rules);
        let (tx, rx) = mpsc::channel();
        let run = Run::native(notify, move |link| {
            let mut host = Renderer::new(&request);
            let result = emotion_harness::run(link, &mut client, &mut host, request);
            let limited = client.limited;
            let _ = tx.send(client);
            if limited {
                Err(emotion_agent::Failure::Other(
                    "Incomplete answer. Your draft was kept.".into(),
                ))
            } else {
                result
            }
        });
        Ok((run, Some(rx)))
    }
    pub fn writing_receipt(&mut self, rx: Receipt) -> Result<Option<Charge>, String> {
        let Some(rx) = rx else { return Ok(None) };
        let client = rx
            .try_recv()
            .map_err(|_| "Emotion stopped. Your draft was kept.")?;
        self.refresh_emotion();
        self.chat.emotion.recovery.last = None;
        if let Some(r) = client.refusal {
            return Err(refusal(&r)
                .unwrap_or_else(|| "Emotion couldn’t start. Your draft was kept.".into()));
        }
        let Some(t) = client.turn else {
            return Ok(None);
        };
        let mut charge = Charge {
            id: t.id.clone(),
            ceiling: t.ceiling_credits,
            amount: None,
            estimated: false,
            confirming: false,
        };
        if let Some(rx) = client.bill {
            if let Ok(bill) = rx.try_recv() {
                charge.update(Some(&bill));
            } else {
                charge.confirming = true;
                self.chat.emotion.pending.push((t.id, rx));
            }
        }
        Ok(Some(charge))
    }
    // A different kit or profile may now be open. Patch only the matching receipt,
    // preserving any newer transcript fields and leaving the current draft alone.
    pub(crate) fn save_recovered_cost(&self, feature: Feature, id: &str, bill: &Turn) -> bool {
        use serde_json::Value;
        let (field, file) = match feature {
            Feature::Dna => ("exchanges", self.dna_store().read_chat::<Value>(id)),
            Feature::Brand => ("history", self.brand_store().read_chat::<Value>(id)),
            Feature::Chat => return false,
        };
        let Ok(mut file) = file else { return true };
        if file["id"] != id {
            return true;
        }
        let Some(items) = file[field].as_array_mut() else {
            return true;
        };
        for item in items {
            if item["charge"]["id"] == bill.id && item["charge"]["amount"].is_null() {
                item["charge"]["amount"] = bill.charged_credits.into();
                item["charge"]["estimated"] = bill.estimated.into();
                return match feature {
                    Feature::Dna => self.dna_store().write_chat(id, &file),
                    _ => self.brand_store().write_chat(id, &file),
                }
                .is_ok();
            }
        }
        true
    }
    pub(super) fn settle_writing(&mut self, id: &str, bill: Option<&Turn>) {
        self.settle_dna(id, bill);
        self.settle_brand(id, bill);
    }
}
impl Charge {
    pub fn update(&mut self, bill: Option<&Turn>) {
        self.confirming = false;
        if let Some(t) = bill {
            self.amount = t.charged_credits;
            self.estimated = t.estimated;
        }
    }
}
