//! The library workspace is separate from editor history. Only a reviewed
//! project fix crosses into the editor, through Studio::edit.
pub mod references;
mod review;
#[cfg(test)]
mod tests;
pub mod video;

use crate::{pages::Page, studio::Studio};
use emotion_library::dna::{Condition, Context, Group, Pin, Profile, Rule, Store, Summary, uid};
use rune::{Key, KeyEvent, TextEdit, Tx};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Rules,
    Chat,
    Try,
    References,
    History,
    Review,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Proposal {
    pub before: Profile,
    pub after: Profile,
    pub reason: String,
    pub variant: bool,
}

#[derive(Default)]
pub struct Workspace {
    search_job: Option<Search>,
    pub profiles: Vec<Summary>,
    pub published: Vec<Summary>,
    pub current: Option<Profile>,
    pub selected: Option<String>,
    pub context: Context,
    pub sources: Vec<String>,
    pub error: Option<String>,
    pub proposal: Option<Proposal>,
    pub tab: Tab,
    pub excluded: BTreeSet<String>,
    pub search: TextEdit,
    pub archived: bool,
    pub results: Option<Vec<Summary>>,
    query: String,
    pub form: Option<Form>,
    pub fields: Vec<TextEdit>,
    pub trial: TextEdit,
    pub last_trial: String,
    pub trials: Vec<Context>,
    pub comparisons: Vec<Profile>,
    pub collapsed: BTreeSet<String>,
    pub skip_learning: Option<String>,
    pub confirm: Option<String>,
    pub affected: Vec<String>,
    pub preview: Option<Profile>,
    pub refs: references::References,
    pub job: Option<video::Job>,
    pub notice: Option<String>,
}

struct Search {
    query: String,
    result: std::sync::mpsc::Receiver<Result<Vec<Summary>, String>>,
}

#[derive(Clone)]
pub enum Form {
    Create { chat: bool, seed: Box<Profile> },
    Case(usize),
    RemoveCase(usize),
    Source(Option<String>),
    RemoveSource(String),
    Details,
    Group(Option<usize>),
    Rule(usize, Option<usize>),
}
pub fn context(text: &str) -> Result<Context, String> {
    let mut out = Context::new();
    for pair in text.split(',').filter(|s| !s.trim().is_empty()) {
        let (k, v) = pair
            .split_once('=')
            .ok_or("Provide context as key=value, separated by commas.")?;
        if k.trim().is_empty()
            || v.trim().is_empty()
            || out.insert(k.trim().into(), v.trim().into()).is_some()
        {
            return Err("Use one non-empty value per key.".into());
        }
    }
    Ok(out)
}
pub fn conditions(text: &str) -> Result<Vec<Condition>, String> {
    text.lines()
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            let (key, value) = s
                .split_once('=')
                .ok_or("Write one condition per line as key=value.")?;
            let (op, value) = if let Some(v) = value.strip_prefix("in:") {
                ("in", v)
            } else if let Some(v) = value.strip_prefix("range:") {
                ("range", v)
            } else {
                ("eq", value)
            };
            Ok(Condition {
                key: key.trim().into(),
                value: value.trim().into(),
                op: op.into(),
            })
        })
        .collect()
}
pub fn condition_text(c: &Condition) -> String {
    let op = match c.op.as_str() {
        "range" => "range:",
        "in" => "in:",
        _ => "",
    };
    format!("{}={op}{}", c.key, c.value)
}

impl Studio {
    pub fn dna_store(&self) -> Store {
        Store::new(self.projects.library().root())
    }
    pub fn refresh_dna(&mut self) {
        match self.dna_store().catalog() {
            Ok((items, saved)) => {
                self.dna.profiles = items;
                self.dna.published = saved;
            }
            Err(e) => self.dna.error = Some(e),
        }
        self.dna.search_job = None;
        self.dna.query.clear();
        self.dna.results = None;
    }
    pub fn poll_dna(&mut self, tx: &mut Tx) -> bool {
        let mut changed = self.poll_dna_video(tx);
        if self.pages.now != Page::CreativeDna || self.dna.current.is_some() {
            return changed;
        }
        if let Some(job) = self.dna.search_job.take() {
            match job.result.try_recv() {
                Ok(result) if job.query == self.dna.search.text => {
                    match result {
                        Ok(rows) => self.dna.results = Some(rows),
                        Err(e) => self.dna.error = Some(e),
                    }
                    changed = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.dna.search_job = Some(job);
                    tx.wake_after(std::time::Duration::from_millis(40));
                    return changed;
                }
                _ => {}
            }
        }
        if self.dna.search.text != self.dna.query && !self.dna.search.is_composing() {
            self.dna.query = self.dna.search.text.clone();
            if self.dna.query.trim().is_empty() {
                self.dna.results = None;
            } else {
                let (tx_search, result) = std::sync::mpsc::channel();
                let store = self.dna_store();
                let query = self.dna.query.clone();
                self.dna.search_job = Some(Search {
                    query: query.clone(),
                    result,
                });
                std::thread::spawn(move || {
                    let _ = tx_search.send(store.search(&query));
                });
                tx.wake_after(std::time::Duration::from_millis(40));
            }
            changed = true;
        }
        changed
    }
    pub fn dna_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if self.dna.form.is_none() && self.dna_chat_key(event, tx) {
            return true;
        }
        if event.key != Key::Escape {
            return false;
        }
        if self.dna.confirm.take().is_some()
            || self.dna.error.take().is_some()
            || self.dna.form.take().is_some()
        {
            return true;
        }
        if self.dna.current.is_none() {
            return false;
        }
        if self.dna.tab == Tab::Rules {
            self.dna_list()
        } else {
            self.dna.tab = Tab::Rules
        }
        true
    }
    pub fn dna_list(&mut self) {
        self.dna.current = None;
        self.reset_dna_chat();
        self.dna = Workspace::default();
        self.refresh_dna();
    }
    pub fn open_dna(&mut self, id: &str) {
        self.go(Page::CreativeDna);
        match self.dna_store().load(id) {
            Ok(profile) => self.show_dna(profile),
            Err(e) => self.dna.error = Some(e),
        }
    }
    fn show_dna(&mut self, profile: Profile) {
        self.dna = Workspace {
            profiles: std::mem::take(&mut self.dna.profiles),
            published: std::mem::take(&mut self.dna.published),
            current: Some(profile),
            ..Default::default()
        };
        self.reset_dna_chat();
        self.load_dna_sources();
    }
    pub fn begin_dna(&mut self, chat: bool, tx: &mut Tx) {
        self.dna_form(Form::Create {
            chat,
            seed: Box::new(Profile {
                id: uid(),
                ..Default::default()
            }),
        });
        tx.focus("dna-field-0", false);
    }
    fn create_dna(&mut self, mut profile: Profile, chat: bool) -> bool {
        if let Err(e) = self.dna_store().save(&mut profile) {
            self.dna.error = Some(e);
            return false;
        }
        self.refresh_dna();
        self.show_dna(profile);
        if chat {
            self.dna.tab = Tab::Chat
        }
        true
    }
    pub fn dna_from_project(&mut self) {
        if self.locked() {
            return;
        }
        self.go(Page::CreativeDna);
        let profile = Profile {
            id: uid(),
            name: self.history.project().title.clone(),
            ..Default::default()
        };
        if !self.create_dna(profile, false) {
            return;
        }
        self.dna.tab = Tab::References;
        self.capture_dna_project(self.timeline.region.is_some());
    }
    pub fn dna_update(&mut self, change: impl FnOnce(&mut Profile)) {
        let Some(mut next) = self.dna.current.clone() else {
            return;
        };
        change(&mut next);
        self.dna_write(next, false);
    }
    pub fn dna_write(&mut self, mut next: Profile, publish: bool) -> bool {
        let store = self.dna_store();
        let result = if publish {
            store.publish(&mut next)
        } else {
            store.save(&mut next)
        };
        if let Err(e) = result {
            self.dna.error = Some(e);
            return false;
        }
        self.dna.error = None;
        self.dna.preview = None;
        self.dna.notice = Some(if publish {
            format!("Saved version {}", next.revision)
        } else {
            "Draft saved on this device".into()
        });
        let summary = Summary::from(&next);
        if publish {
            self.dna.published.retain(|p| p.id != next.id);
            self.dna.published.push(summary.clone());
        } else if let Some(saved) = self.dna.published.iter_mut().find(|p| p.id == next.id) {
            saved.archived = next.archived;
        }
        if let Some(old) = self.dna.profiles.iter_mut().find(|p| p.id == summary.id) {
            *old = summary;
        }
        self.dna.refs.review = None;
        self.dna
            .selected
            .take_if(|id| !next.groups.iter().any(|g| g.id == *id));
        self.dna.confirm = None;
        self.dna.current = Some(next);
        true
    }
    pub fn dna_publish(&mut self) {
        if let Some(next) = self.dna.current.clone() {
            self.dna_write(next, true);
        }
    }
    pub fn dna_copy(&mut self, variant: bool) {
        let Some(p) = &self.dna.current else { return };
        match self.dna_store().prepare_copy(p, variant) {
            Ok(copy) => self.dna_form(Form::Create {
                chat: false,
                seed: Box::new(copy),
            }),
            Err(e) => self.dna.error = Some(e),
        }
    }
    pub fn dna_rebase(&mut self) {
        let Some(p) = &self.dna.current else { return };
        match self.dna_store().rebase(p) {
            Ok(after) => self.dna_propose(Proposal {
                before: p.clone(),
                after,
                variant: false,
                reason: "Review the changes from the latest base version.".into(),
            }),
            Err(e) => self.dna.error = Some(e),
        }
    }
    pub fn dna_version(&mut self, revision: u64) {
        let Some(p) = &self.dna.current else { return };
        match self.dna_store().version(&Pin {
            id: p.id.clone(),
            revision,
        }) {
            Ok(saved) => self.dna.preview = Some(saved),
            Err(e) => self.dna.error = Some(e),
        }
    }
    pub fn dna_restore(&mut self) {
        let (Some(mut p), Some(saved)) = (self.dna.current.clone(), &self.dna.preview) else {
            return;
        };
        match self.dna_store().restore(&mut p, saved.revision) {
            Ok(()) => {
                self.refresh_dna();
                self.show_dna(p);
            }
            Err(e) => self.dna.error = Some(e),
        }
    }
    pub fn dna_delete(&mut self) {
        let Some(p) = &self.dna.current else { return };
        match self
            .dna_store()
            .delete_reviewed(&p.id, &self.dna.affected, p.draft)
        {
            Err(e) => self.dna.error = Some(e),
            Ok(()) => {
                self.dna_list();
                self.refresh_editor_dna();
            }
        }
    }
    pub fn dna_form(&mut self, form: Form) {
        let p = match &form {
            Form::Create { seed, .. } => seed.as_ref(),
            _ => {
                let Some(p) = &self.dna.current else { return };
                p
            }
        };
        let fields = match form {
            Form::Case(i) | Form::RemoveCase(i) => vec![p.briefs[i].clone()],
            Form::Source(ref id) => {
                let r = id
                    .as_ref()
                    .and_then(|id| self.dna.refs.items.iter().find(|r| r.id == *id))
                    .cloned()
                    .unwrap_or_default();
                let origin = if r.source == "Manual note" {
                    String::new()
                } else {
                    r.source
                };
                vec![r.instruction, origin, r.key, r.value]
            }
            Form::RemoveSource(ref id) => {
                let Some(r) = self.dna.refs.items.iter().find(|r| r.id == *id) else {
                    return;
                };
                vec![r.instruction.clone()]
            }
            Form::Create { .. } | Form::Details => vec![
                p.name.clone(),
                p.description.clone(),
                p.language.clone(),
                p.tags.join(", "),
            ],
            Form::Group(i) => vec![i.map(|i| p.groups[i].name.clone()).unwrap_or_default()],
            Form::Rule(i, j) => {
                let r = j.map(|j| p.groups[i].rules[j].clone()).unwrap_or_default();
                vec![
                    r.instruction,
                    r.when
                        .iter()
                        .map(condition_text)
                        .collect::<Vec<_>>()
                        .join("\n"),
                    r.priority,
                    r.example,
                    r.key,
                    r.value,
                    r.source,
                ]
            }
        };
        self.dna.notice = None;
        self.dna.form = Some(form);
        self.dna.fields = fields.into_iter().map(TextEdit::new).collect();
        self.dna.fields[0].focused = true;
        self.dna.error = None;
    }
    pub fn dna_submit(&mut self) {
        let Some(form) = self.dna.form.clone() else {
            return;
        };
        let mut p = match &form {
            Form::Create { seed, .. } => seed.as_ref().clone(),
            _ => {
                let Some(p) = self.dna.current.clone() else {
                    return;
                };
                p
            }
        };
        let field = |n: usize| self.dna.fields[n].text.trim().to_owned();
        match form {
            Form::Source(_) | Form::RemoveSource(_) => {
                match self.edit_observation(&form) {
                    Ok(()) => {
                        self.dna.form = None;
                        self.dna.notice = Some("Sources updated on this device.".into());
                    }
                    Err(e) => self.dna.error = Some(e),
                }
                return;
            }
            Form::Case(i) => {
                if let Err(e) = replace_case(&mut p, i, &field(0)) {
                    self.dna.error = Some(e);
                    return;
                }
            }
            Form::RemoveCase(i) => {
                p.briefs.remove(i);
            }
            Form::Details | Form::Create { .. } => {
                p.name = field(0);
                p.description = field(1);
                p.language = field(2);
                p.tags = field(3)
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            Form::Group(i) => {
                if let Some(i) = i {
                    p.groups[i].name = field(0)
                } else {
                    p.groups.push(Group {
                        id: uid(),
                        name: field(0),
                        ..Default::default()
                    });
                }
            }
            Form::Rule(i, j) => {
                let rules = &mut p.groups[i].rules;
                let mut r = j.map(|j| rules[j].clone()).unwrap_or_else(|| Rule {
                    id: uid(),
                    ..Default::default()
                });
                r.instruction = field(0);
                r.when = match conditions(&field(1)) {
                    Ok(c) => c,
                    Err(e) => {
                        self.dna.error = Some(e);
                        return;
                    }
                };
                r.priority = field(2);
                r.example = field(3);
                r.key = field(4);
                r.value = field(5);
                r.source = field(6);
                if let Some(j) = j {
                    rules[j] = r
                } else {
                    rules.push(r)
                }
            }
        }
        if let Form::Create { chat, .. } = form {
            self.create_dna(p, chat);
            return;
        }
        // Only follow the edited case (or the full saved set). The user
        // may be trying a different, unsaved brief in the same tab.
        let updated_trial = match (&form, &self.dna.current) {
            (Form::Case(i) | Form::RemoveCase(i), Some(old)) => {
                let trial = &self.dna.trial.text;
                if trial == &old.briefs[*i] {
                    Some(if matches!(form, Form::Case(_)) {
                        p.briefs[*i].clone()
                    } else {
                        String::new()
                    })
                } else if trial == &old.briefs.join("\n") {
                    Some(p.briefs.join("\n"))
                } else {
                    None
                }
            }
            _ => None,
        };
        if self.dna_write(p, false) {
            if let Some(text) = updated_trial {
                self.dna.trial = TextEdit::new(text);
                self.dna.comparisons.clear();
                self.dna_try(false);
            }
            self.dna.form = None;
        }
    }
    pub fn compare_dna_variants(&mut self) {
        let Some(p) = &self.dna.current else { return };
        let store = self.dna_store();
        let rows = self
            .dna
            .profiles
            .iter()
            .filter(|v| !v.archived && v.base.as_ref().is_some_and(|b| b.id == p.id))
            .map(|v| store.load(&v.id))
            .collect::<Result<Vec<_>, _>>();
        match rows {
            Ok(rows) => {
                self.dna.comparisons = rows;
                self.dna_try(false);
            }
            Err(e) => self.dna.error = Some(e),
        }
    }
    pub fn dna_try(&mut self, save: bool) {
        let raw = self.dna.trial.text.trim();
        let mut cases = raw
            .lines()
            .filter(|v| !v.trim().is_empty())
            .map(trial_context)
            .collect::<Result<Vec<_>, _>>();
        if raw.is_empty() {
            cases = Ok(vec![Context::new()])
        }
        match cases {
            Ok(cases) => {
                self.dna.refs.review = None;
                self.dna.context = cases[0].clone();
                self.dna.trials = cases;
                self.dna.last_trial = raw.to_owned();
                self.dna.error = None;
                if save && !raw.is_empty() {
                    let lines = raw
                        .lines()
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .map(str::to_owned)
                        .collect::<Vec<_>>();
                    self.dna_update(|p| {
                        for line in lines {
                            if !p.briefs.contains(&line) {
                                p.briefs.push(line)
                            }
                        }
                    });
                }
            }
            Err(e) => self.dna.error = Some(e),
        }
    }
}

fn trial_context(value: &str) -> Result<Context, String> {
    let ctx = context(value)?;
    if ctx.is_empty() {
        return Err("Enter a case as key=value.".into());
    }
    Ok(ctx)
}

fn replace_case(profile: &mut Profile, index: usize, value: &str) -> Result<(), String> {
    if value.is_empty() || value.lines().count() != 1 {
        return Err("Enter one case per saved entry.".into());
    }
    trial_context(value)?;
    if profile
        .briefs
        .iter()
        .enumerate()
        .any(|(i, b)| i != index && b == value)
    {
        return Err("This case is already saved.".into());
    }
    profile.briefs[index] = value.to_owned();
    Ok(())
}
