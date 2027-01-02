//! Extract only observable, local properties. Never copy script, paths or media
//! into the chat. Selected observations can become rules after review.
use super::*;
use emotion_library::dna::resolve;
use emotion_project::{Clip, Content, Edit, Project};
use std::{ops::Range, sync::Arc};

#[derive(Default)]
pub struct References {
    pub items: Vec<Rule>,
    pub checked: BTreeSet<String>,
    pub review: Option<Report>,
}
pub struct Report {
    pub project: Arc<Project>,
    pub project_id: String,
    pub draft: u64,
    pub range: Range<u32>,
    pub rows: Vec<Check>,
    pub skipped: Vec<String>,
    pub selected: BTreeSet<usize>,
}
pub struct Check {
    pub description: String,
    pub edits: Vec<Edit>,
}

pub(super) fn same_observation(a: &Rule, b: &Rule) -> bool {
    a.key == b.key && a.value == b.value && (!a.key.is_empty() || a.instruction == b.instruction)
}

pub(super) fn observation_text(r: &Rule) -> String {
    if r.key.is_empty() {
        format!("{} · {}", r.source, r.instruction)
    } else {
        format!("{}={} · {} · {}", r.key, r.value, r.source, r.instruction)
    }
}

pub fn observation(key: &str, value: &str, instruction: &str, source: &str) -> Rule {
    Rule {
        id: uid(),
        key: key.into(),
        value: value.into(),
        instruction: instruction.into(),
        source: source.into(),
        ..Rule::default()
    }
}

fn properties(c: &Clip) -> Vec<(&'static str, String)> {
    let mut fields = Vec::new();
    if let Some(n) = c.content.font_size() {
        fields.push(("font_size", n.to_string()))
    }
    if let Some(color) = c.content.color() {
        fields.push(("color", color.to_owned()))
    }
    if let Some(n) = c.content.volume() {
        fields.push(("volume", n.to_string()))
    }
    fields
}

pub fn timeline(p: &Project, range: Range<u32>) -> Vec<Rule> {
    let fps = p.fps as f64;
    let source = format!(
        "Project · frames {}–{} at {} fps",
        range.start,
        range.end.saturating_sub(1),
        p.fps
    );
    let mut out = vec![observation(
        "aspect",
        p.size.name(),
        &format!("Compose for {}.", p.size.name()),
        &source,
    )];
    let mut lengths = Vec::new();
    let mut unique = BTreeSet::new();
    for c in p
        .clips
        .iter()
        .filter(|c| c.start < range.end && c.end() > range.start)
    {
        if p.tracks.iter().any(|t| t.id == c.track && t.hidden) {
            continue;
        }
        if c.content.is_drawn() {
            lengths.push(c.end().min(range.end) - c.start.max(range.start))
        }
        for (key, value) in properties(c) {
            if unique.insert((key, value.clone())) {
                let evidence = format!("{source} · {:.2}s", c.start.max(range.start) as f64 / fps);
                out.push(observation(
                    key,
                    &value,
                    &format!("Use {} {value}.", key.replace('_', " ")),
                    &evidence,
                ));
            }
        }
    }
    if !lengths.is_empty() {
        lengths.sort_unstable();
        let median = format!("{:.2}", lengths[lengths.len() / 2] as f64 / fps);
        out.push(observation(
            "clip_seconds",
            &median,
            &format!("Aim for {median}s per visual clip."),
            &format!(
                "{source} · median of {} visible layers, including overlays",
                lengths.len()
            ),
        ));
    }
    out
}

/// Diff only explicit user edits. No background inference or automatic promotion.
pub fn observations(before: &Project, after: &Project) -> Vec<Rule> {
    let mut suggestions = Vec::new();
    for c in &after.clips {
        let Some(previous) = before.clip(&c.id) else {
            continue;
        };
        if c == previous {
            continue;
        }
        let old = properties(previous);
        for (key, value) in properties(c) {
            if let Some((_, was)) = old.iter().find(|(k, v)| *k == key && *v != value) {
                suggestions.push(observation(
                    key,
                    &value,
                    &format!("Prefer {} {value}.", key.replace('_', " ")),
                    &format!("Lesson · changed {was} → {value} at frame {}", c.start),
                ));
            }
        }
    }
    if before.size != after.size {
        suggestions.push(observation(
            "aspect",
            after.size.name(),
            &format!("Compose for {}.", after.size.name()),
            "Lesson · changed the frame shape",
        ));
    }
    suggestions
}

fn attribute(items: &mut [Rule], project: &str) {
    use sha2::{Digest, Sha256};
    let digest = format!("{:x}", Sha256::digest(project.as_bytes()));
    for r in items {
        r.source.push_str(&format!(" · Project {}", &digest[..10]));
    }
}
fn append(items: &mut Vec<Rule>, rules: Vec<Rule>) {
    for r in rules {
        if !items
            .iter()
            .any(|item| item.key == r.key && item.value == r.value && item.source == r.source)
        {
            items.push(r);
        }
    }
}

pub fn audit(p: &Project, range: Range<u32>, rule: &Rule) -> Check {
    let mut edits = Vec::new();
    let mut mismatches = Vec::new();
    let mut measured = 0;
    let key = rule.key.as_str();
    let target = rule.value.as_str();
    let mismatch = |value: &str| value.eq_ignore_ascii_case(target) == (rule.priority == "avoid");
    if key == "aspect" {
        measured = 1;
        if mismatch(p.size.name()) {
            mismatches.push(p.size.name().into())
        }
    }
    for c in p
        .clips
        .iter()
        .filter(|c| c.start < range.end && c.end() > range.start)
    {
        let Some(track) = p.tracks.iter().find(|t| t.id == c.track && !t.hidden) else {
            continue;
        };
        let mut content = c.content.clone();
        let value = match key {
            "clip_seconds" if c.content.is_drawn() => {
                format!("{:.2}", c.duration as f64 / p.fps as f64)
            }
            "text_lines" => {
                if let Content::Text { text, .. } = &content {
                    text.lines().count().to_string()
                } else {
                    continue;
                }
            }
            _ => match properties(c).into_iter().find(|(k, _)| *k == key) {
                Some((_, v)) => v,
                None => continue,
            },
        };
        measured += 1;
        if !mismatch(&value) {
            continue;
        }
        let outside = c.start < range.start || c.end() > range.end;
        let status = if track.locked {
            " (locked)"
        } else if outside {
            " (partial clip)"
        } else {
            ""
        };
        mismatches.push(format!(
            "{:.2}s · {value}{status}",
            c.start.max(range.start) as f64 / p.fps as f64
        ));
        if outside || track.locked || rule.priority == "avoid" {
            continue;
        }
        match key {
            "color"
                if target.len() == 7
                    && target.starts_with('#')
                    && target[1..].bytes().all(|c| c.is_ascii_hexdigit()) =>
            {
                content.set_color(target)
            }
            "volume" | "font_size" => {
                let Ok(x) = target.parse::<f32>() else {
                    continue;
                };
                if key == "font_size" && (1.0..=1000.0).contains(&x) {
                    content.set_font_size(x)
                } else if key == "volume" && (0.0..=1.0).contains(&x) {
                    content.set_volume(x)
                } else {
                    continue;
                }
            }
            _ => continue,
        }
        if c.content != content {
            edits.push(Edit::SetContent {
                clip: c.id.clone(),
                content,
            });
        }
    }
    let result = if measured == 0 {
        "Needs human review".into()
    } else if mismatches.is_empty() {
        format!("Checked · {measured} matched")
    } else {
        format!(
            "Review {} of {measured} · {}",
            mismatches.len(),
            mismatches.join(", ")
        )
    };
    Check {
        description: format!("{} · {result}", rule.instruction),
        edits,
    }
}

impl Studio {
    pub fn load_dna_sources(&mut self) {
        if let Some(p) = &self.dna.current {
            match self.dna_store().read_sources(&p.id) {
                Ok(items) => self.dna.refs.items = items,
                Err(e) => self.dna.error = Some(e),
            }
        }
    }
    pub fn dna_learn(&mut self, before: &Project) {
        if self.off_screen {
            return;
        }
        if !self
            .dna_editor
            .may_learn(self.pages.now, self.chat.chats.now().dna_draft.is_some())
        {
            return;
        }
        let Some(pin) = self.dna_pin() else { return };
        if self.dna.skip_learning.as_deref() == Some(&self.projects.open) {
            self.dna.skip_learning = None;
            return;
        }
        let store = self.dna_store();
        let Ok(profile) = store.load(&pin.id) else {
            return;
        };
        if !profile.learning || profile.archived {
            return;
        }
        let mut new = observations(before, self.history.project());
        attribute(&mut new, &self.projects.open);
        new.retain(|r| {
            !profile
                .groups
                .iter()
                .flat_map(|g| &g.rules)
                .any(|e| e.key == r.key && e.value == r.value)
        });
        if new.is_empty() {
            return;
        }
        let result = store.read_sources(&pin.id).and_then(|items| {
            let old: Vec<Rule> = items;
            let mut items = old.clone();
            append(&mut items, new);
            store.replace_sources(&pin.id, &old, &items)?;
            Ok(items)
        });
        match result {
            Ok(items) => {
                if self.dna.current.as_ref().is_some_and(|p| p.id == pin.id) {
                    self.dna.refs.items = items;
                }
                self.review.notice = Some("New style suggestion in Creative DNA → Sources.".into());
            }
            Err(e) => {
                self.review.notice = Some(format!("Couldn't save the style suggestion · {e}"))
            }
        }
    }
    fn commit_sources(&mut self, items: Vec<Rule>) -> Result<(), String> {
        let p = self.dna.current.as_ref().ok_or("Choose a style.")?;
        self.dna_store()
            .replace_sources(&p.id, &self.dna.refs.items, &items)?;
        self.dna
            .refs
            .checked
            .retain(|id| items.iter().any(|r| &r.id == id));
        self.dna.refs.items = items;
        self.source_selection();
        self.dna.error = None;
        Ok(())
    }
    pub(super) fn edit_observation(&mut self, form: &Form) -> Result<(), String> {
        let mut items = self.dna.refs.items.clone();
        let find = |id: &String| {
            items
                .iter()
                .position(|v| &v.id == id)
                .ok_or("Source changed. Reopen the style.")
        };
        match form {
            Form::RemoveSource(id) => {
                items.remove(find(id)?);
            }
            Form::Source(id) => {
                let index = id.as_ref().map(find).transpose()?;
                let field = |n: usize| self.dna.fields[n].text.trim().to_string();
                let mut item = index
                    .map(|i| items[i].clone())
                    .unwrap_or_else(|| observation("", "", "", ""));
                item.instruction = field(0);
                item.source = field(1);
                if item.source.is_empty() {
                    item.source = "Manual note".into()
                }
                item.key = field(2);
                item.value = field(3);
                if let Some(i) = index
                    && item != items[i]
                    && item.source == items[i].source
                    && item.source != "Manual note"
                    && !item.source.ends_with(" · Edited")
                {
                    item.source.push_str(" · Edited");
                }
                item.validate_fields()?;
                if let Some(i) = index {
                    items[i] = item
                } else {
                    items.push(item)
                }
            }
            _ => return Err("Open a source first.".into()),
        }
        self.commit_sources(items)
    }
    pub fn add_sources(&mut self, rules: Vec<Rule>) {
        let mut items = self.dna.refs.items.clone();
        append(&mut items, rules);
        if let Err(e) = self.commit_sources(items) {
            self.dna.error = Some(e)
        }
    }
    pub fn source_selection(&mut self) {
        let refs = &self.dna.refs;
        self.dna.sources = refs
            .items
            .iter()
            .filter(|r| refs.checked.contains(&r.id))
            .map(observation_text)
            .collect();
        let attached = self.dna_chat.sources.len();
        self.dna_chat
            .sources
            .retain(|r| self.dna.sources.contains(r));
        if attached != self.dna_chat.sources.len() && self.dna_chat.approval.take().is_some() {
            self.dna_chat.details = false;
            self.dna_chat.message =
                "A selected source changed. Check your attachments and review again.".into();
        }
    }
    pub fn capture_dna_project(&mut self, selection: bool) {
        if self.locked() {
            return;
        }
        let p = self.history.project();
        let range = if selection {
            let Some(r) = self.timeline.region.clone() else {
                return;
            };
            r
        } else {
            0..p.duration
        };
        if range.is_empty() {
            self.dna.error = Some("Add a clip to the project first.".into());
            return;
        }
        let mut rules = timeline(p, range);
        attribute(&mut rules, &self.projects.open);
        self.add_sources(rules);
    }
    pub fn propose_sources(&mut self) {
        let Some(before) = self.dna.current.clone() else {
            return;
        };
        let mut after = before.clone();
        let mut group = Group {
            id: uid(),
            name: "Selected references".into(),
            ..Default::default()
        };
        for r in &self.dna.refs.items {
            if self.dna.refs.checked.contains(&r.id)
                && !after
                    .groups
                    .iter()
                    .flat_map(|g| &g.rules)
                    .any(|i| same_observation(i, r))
                && !group.rules.iter().any(|i| same_observation(i, r))
            {
                group.rules.push(Rule {
                    id: uid(),
                    ..r.clone()
                });
            }
        }
        if group.rules.is_empty() {
            self.dna.error =
                Some("Choose new observations first. Existing values are skipped.".into());
            return;
        }
        after.groups.push(group);
        self.dna_propose(Proposal {
            before,
            after,
            variant: false,
            reason: "Suggested rules from selected sources. Review them before saving.".into(),
        })
    }
    pub fn check_dna(&mut self) {
        self.dna.refs.review = None;
        let Some(profile) = &self.dna.current else {
            return;
        };
        let p = self.history.project();
        let range = self.timeline.region.clone().unwrap_or(0..p.duration);
        let mut ctx = self.dna.context.clone();
        ctx.insert("aspect".into(), p.size.name().into());
        ctx.insert(
            "duration".into(),
            (p.duration as f64 / p.fps as f64).to_string(),
        );
        let result = resolve(profile, &ctx);
        if !result.conflicts.is_empty() {
            self.dna.error = Some(result.conflicts.join("\n"));
            return;
        }
        let rows = result
            .matched
            .iter()
            .map(|r| audit(p, range.clone(), r))
            .collect();
        self.dna.refs.review = Some(Report {
            project: p.clone(),
            project_id: self.projects.open.clone(),
            draft: profile.draft,
            range,
            rows,
            skipped: result.missing.into_iter().chain(result.skipped).collect(),
            selected: BTreeSet::new(),
        });
    }
    pub fn fix_dna(&mut self) {
        if self.locked() {
            return;
        }
        let Some(review) = &self.dna.refs.review else {
            return;
        };
        if self.projects.open != review.project_id
            || !Arc::ptr_eq(self.history.project(), &review.project)
            || self
                .dna
                .current
                .as_ref()
                .is_none_or(|p| p.draft != review.draft)
            || self
                .timeline
                .region
                .clone()
                .unwrap_or(0..review.project.duration)
                != review.range
        {
            self.dna.error =
                Some("The project, selection or draft changed. Run the check again.".into());
            return;
        }
        let mut seen = BTreeSet::new();
        let mut edits = Vec::new();
        for &n in &review.selected {
            for edit in &review.rows[n].edits {
                if let Edit::SetContent { clip, .. } = edit
                    && !seen.insert(clip)
                {
                    self.dna.error =
                        Some("Choose one correction per clip, then check again.".into());
                    return;
                }
                edits.push(edit.clone());
            }
        }
        self.edit("Creative DNA review", edits);
        self.dna.refs.review = None;
        self.go(Page::Editor);
    }
}
