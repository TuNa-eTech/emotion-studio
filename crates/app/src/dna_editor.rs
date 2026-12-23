//! Project-side Creative DNA. Resolve on Send. A saved version, a draft selection
//! and a request already waiting for approval intentionally have separate lifetimes.
use crate::{
    layout::Panel,
    pages::Page,
    request::{Attachment, Message, Request},
    studio::Studio,
};
use emotion_library::dna::{Context, Pin, Profile, Resolution, Rule, Selection, Store, resolve};
use emotion_project::Project;
use rune::{TextEdit, Tx};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

/// No files, source locations or unmatched rules are put on a request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Brief {
    pin: Pin,
    pub name: String,
    pub language: String,
    rule_ids: Vec<String>,
    pub rules: Vec<String>,
}
const MAX_CONTEXT: usize = 16_384;
fn label(p: &Profile) -> String {
    format!("{} · v{}", p.name, p.revision)
}
fn pin(p: &Profile) -> Pin {
    Pin {
        id: p.id.clone(),
        revision: p.revision,
    }
}
pub fn rule_text(r: &Rule) -> String {
    let mut text = format!("[{}] {}", r.priority, r.instruction);
    if !r.key.is_empty() {
        text.push_str(&format!(" ({}={})", r.key, r.value));
    }
    if !r.example.is_empty() {
        text.push_str(&format!(" · Example: {}", r.example));
    }
    text
}
impl Brief {
    pub fn display(&self) -> String {
        if self.language.is_empty() {
            self.name.clone()
        } else {
            format!("{} · Output language: {}", self.name, self.language)
        }
    }
    fn verify(&self, store: &Store) -> bool {
        let Ok(p) = store.version(&self.pin) else {
            return false;
        };
        if label(&p) != self.name
            || (self.rules.is_empty() && self.language.is_empty())
            || self.language.len() > 128
            || self.rules.len() != self.rule_ids.len()
            || self.rules.iter().map(String::len).sum::<usize>() > MAX_CONTEXT
        {
            return false;
        }
        let valid = p
            .groups
            .iter()
            .flat_map(|g| &g.rules)
            .filter(|r| r.enabled)
            .map(|r| (&r.id, r))
            .collect::<std::collections::HashMap<_, _>>();
        self.rule_ids
            .iter()
            .zip(&self.rules)
            .all(|(id, text)| valid.get(id).is_some_and(|r| rule_text(r) == *text))
    }
}

#[derive(Default)]
pub struct Editor {
    pub home: Option<(Pin, String)>,
    pub reviewing: bool,
    pub skip: bool,
    pub selected: Option<Profile>,
    pub unavailable: Option<String>,
    pub labels: TextEdit,
    pub excluded: BTreeSet<String>,
    pub pinned: Option<Pin>,
}

pub struct Preview {
    pin: Pin,
    name: String,
    pub language: String,
    pub rules: Vec<Rule>,
    pub missing: Vec<String>,
    pub skipped: Vec<String>,
    pub conflicts: Vec<String>,
    pub omitted: Vec<Rule>,
}
impl Preview {
    pub fn snapshot(&self) -> Result<Brief, String> {
        if !self.conflicts.is_empty() {
            return Err("Choose which conflicting rules to use before sending.".into());
        }
        if self.language.len() > 128 {
            return Err("Shorten the output language label.".into());
        }
        if self.rules.is_empty() && self.language.is_empty() {
            return Err(
                "No matching rules. Add context or remove Creative DNA for this message.".into(),
            );
        }
        let rules: Vec<_> = self.rules.iter().map(rule_text).collect();
        if rules.iter().map(String::len).sum::<usize>() > MAX_CONTEXT {
            return Err("Too much context. Exclude some rules for this message.".into());
        }
        Ok(Brief {
            pin: self.pin.clone(),
            name: self.name.clone(),
            language: self.language.clone(),
            rule_ids: self.rules.iter().map(|r| r.id.clone()).collect(),
            rules,
        })
    }
}
pub(crate) fn preview(
    p: &Profile,
    project: &Project,
    labels: &str,
    excluded: &BTreeSet<String>,
) -> Result<Preview, String> {
    let mut context = Context::from([("aspect".into(), project.size.name().into())]);
    if !p.language.trim().is_empty() {
        context.insert("language".into(), p.language.trim().into());
    }
    if project.duration > 0 {
        context.insert(
            "duration".into(),
            (f64::from(project.duration) / f64::from(project.fps.max(1))).to_string(),
        );
    }
    for (key, value) in crate::dna::context(labels)? {
        context.insert(key.to_lowercase(), value);
    }
    let mut filtered = p.clone();
    let mut omitted = Vec::new();
    for group in &mut filtered.groups {
        group.rules.retain(|r| {
            if !excluded.contains(&r.id) {
                return true;
            }
            omitted.push(r.clone());
            false
        });
    }
    let Resolution {
        matched,
        missing,
        skipped,
        conflicts,
    } = resolve(&filtered, &context);
    Ok(Preview {
        pin: pin(p),
        name: label(p),
        language: context.get("language").cloned().unwrap_or_default(),
        rules: matched,
        missing,
        skipped,
        conflicts,
        omitted,
    })
}

impl Request {
    pub fn dna(&self) -> Option<&Brief> {
        self.attachments.iter().find_map(|pin| match pin {
            Attachment::Dna(brief) => Some(brief.as_ref()),
            _ => None,
        })
    }
}
impl Message {
    pub fn dna(&self) -> Option<&Brief> {
        self.0.iter().find_map(Request::dna)
    }
    pub fn first_scope_len(&self) -> usize {
        let first = self.0.first().and_then(Request::dna);
        self.0.iter().take_while(|r| r.dna() == first).count()
    }
    pub fn dna_available(&self, store: &Store) -> bool {
        self.first_scope_len() == self.0.len()
            && self.0.iter().all(|r| {
                r.attachments
                    .iter()
                    .filter(|a| matches!(a, Attachment::Dna(_)))
                    .count()
                    <= 1
            })
            && self.dna().is_none_or(|d| d.verify(store))
    }
}

impl Editor {
    /// Only intentional manual edits made with project defaults can teach this style.
    pub fn may_learn(&self, page: Page, one_off: bool) -> bool {
        page == Page::Editor && !one_off && !self.skip && !self.reviewing && self.is_pinned()
    }
    pub fn is_pinned(&self) -> bool {
        self.selected
            .as_ref()
            .is_some_and(|p| Some(pin(p)) == self.pinned)
    }
    pub fn selection(&self) -> Option<Selection> {
        Some(Selection {
            pin: pin(self.selected.as_ref()?),
            labels: self.labels.text.clone(),
            excluded: self.excluded.clone(),
        })
    }
    fn reset(&mut self, store: &Store, choice: Option<&Selection>) {
        self.reviewing = false;
        self.skip = false;
        self.unavailable = None;
        self.labels = TextEdit::new(choice.map_or_else(String::new, |s| s.labels.clone()));
        self.excluded = choice.map(|s| s.excluded.clone()).unwrap_or_default();
        self.selected = choice
            .map(|s| &s.pin)
            .or(self.pinned.as_ref())
            .and_then(|pin| match store.version(pin) {
                Ok(profile) => Some(profile),
                Err(_) => {
                    self.unavailable = Some(
                        "This DNA version is unavailable. Change or remove it before sending."
                            .into(),
                    );
                    None
                }
            });
    }
}
impl Studio {
    pub fn dna_pin(&self) -> Option<Pin> {
        self.dna_editor.pinned.clone()
    }
    pub fn refresh_editor_dna(&mut self) {
        let store = self.dna_store();
        let pin = store.selection(&self.projects.open);
        let project = pin.as_ref().ok().and_then(|v| v.as_ref());
        self.dna_editor.pinned = project.map(|s| s.pin.clone());
        let chat = self.chat.chats.now();
        let choice = chat.dna_draft.as_ref().or(project);
        self.dna_editor.reset(&store, choice);
        self.dna_editor.skip = chat.skip_dna;
        if pin.is_err() && choice.is_none() {
            self.dna_editor.unavailable = Some(
                "Can't read the project's Creative DNA. Check its files or clear the pin.".into(),
            );
        }
    }
    /// Invoked on the explicit action in a DNA workspace.
    pub fn use_dna_in_editor(&mut self, pin: Pin) {
        self.go(Page::Editor);
        self.set_open(Panel::Chat, true);
        self.choose_dna(pin);
    }

    pub fn choose_dna(&mut self, pin: Pin) {
        let store = self.dna_store();
        self.dna_editor.reset(
            &store,
            Some(&Selection {
                pin,
                ..Default::default()
            }),
        );
        self.dna_editor.reviewing = true;
    }
    pub fn review_dna(&self) -> Result<Preview, String> {
        let e = &self.dna_editor;
        let p = e
            .selected
            .as_ref()
            .ok_or_else(|| e.unavailable.clone().unwrap_or_default())?;
        preview(p, self.history.project(), &e.labels.text, &e.excluded)
    }
    pub fn save_dna_pin(&mut self) -> bool {
        let selection = self.dna_editor.selection();
        if let Err(error) = self
            .dna_store()
            .set_selection(&self.projects.open, selection)
        {
            self.local_error(error);
            // A failed write must not silently apply an unapproved selection.
            self.refresh_editor_dna();
            return false;
        }
        self.chat.chats.now_mut().skip_dna = false;
        self.chat.chats.now_mut().dna_draft = None;
        self.refresh_editor_dna();
        self.save_chats();
        true
    }
    pub fn apply_home_dna(&mut self) -> bool {
        let Some((pin, _)) = self.dna_editor.home.take() else {
            return true;
        };
        self.choose_dna(pin);
        if self.dna_editor.selected.is_none() {
            self.save_chats();
            return false;
        }
        self.save_dna_pin()
    }
    pub fn clear_dna_pin(&mut self) {
        self.dna_editor.selected = None;
        self.save_dna_pin();
    }
    pub fn skip_dna_once(&mut self, tx: &mut Tx) {
        self.chat.chats.now_mut().skip_dna = true;
        self.discard_dna_draft(tx);
    }
    pub fn discard_dna_draft(&mut self, tx: &mut Tx) {
        self.chat.chats.now_mut().dna_draft = None;
        self.refresh_editor_dna();
        self.save_chats();
        tx.focus("composer", false);
    }
    pub fn confirm_dna_draft(&mut self, tx: &mut Tx) {
        self.chat.chats.now_mut().dna_draft = self.dna_editor.selection();
        self.chat.chats.now_mut().skip_dna = false;
        self.dna_editor.skip = false;
        self.dna_editor.reviewing = false;
        self.save_chats();
        tx.focus("composer", false);
    }

    /// Snapshot before deleting text or moving a request into the approval queue.
    pub fn capture_dna(&mut self, request: &mut Request) -> bool {
        if self.dna_editor.reviewing {
            return false;
        }
        if std::mem::take(&mut self.dna_editor.skip) {
            self.chat.chats.now_mut().skip_dna = false;
            return true;
        }
        if self.dna_editor.selected.is_none() && self.dna_editor.unavailable.is_none() {
            return true;
        }
        let Ok(brief) = self.review_dna().and_then(|p| p.snapshot()) else {
            self.dna_editor.reviewing = true;
            return false;
        };
        if !brief.verify(&self.dna_store()) {
            self.dna_editor.unavailable =
                Some("DNA changed or was removed. Select it again.".into());
            self.dna_editor.selected = None;
            self.dna_editor.reviewing = true;
            return false;
        }
        request.attachments.push(Attachment::Dna(Box::new(brief)));
        self.chat.chats.now_mut().dna_draft = None;
        self.refresh_editor_dna();
        true
    }
}
