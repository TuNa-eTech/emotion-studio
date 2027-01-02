//! A video on its way to become a template: what each part is for, the check beside the window
//! and the save, which only the person starts.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use emotion_ai_core::Answer;
use emotion_library::templates::New;
use emotion_project::Project;
use emotion_project::template::{
    Choice, Follow, Item, Kind, Length, Plan, Report, Role, Seen, Template, What, items,
};
use rune::TextEdit;
use rune::image::Pixels;

use super::agent::same_video;
use super::{News, View, draft, made_with, picture};
use crate::pages::Page;
use crate::studio::Studio;

pub const CHANGED: &str = "The video changed since it was checked. Check it again before saving.";

/// A part of the video and what the person or the agent wants with it.
pub struct Row {
    pub item: Item,
    pub role: Role,
    /// The slot it becomes. Parts with the same one are filled together.
    pub slot: String,
    pub name: TextEdit,
    pub hint: TextEdit,
    pub follow: Follow,
    pub optional: bool,
}

impl Row {
    fn new(item: Item, choice: Option<&Choice>) -> Self {
        let words = |text: Option<&String>| TextEdit::new(text.cloned().unwrap_or_default());
        Self {
            role: choice.map_or(item.role, |c| c.role),
            slot: choice
                .and_then(|c| c.slot.clone())
                .unwrap_or_else(|| format!("part-{}", item.id.to_lowercase())),
            name: words(choice.and_then(|c| c.name.as_ref())),
            hint: words(choice.and_then(|c| c.hint.as_ref())),
            follow: choice.and_then(|c| c.follow).unwrap_or(item.follow),
            optional: choice.is_some_and(|c| c.optional),
            item,
        }
    }

    /// What a slot for this part takes. `None` for parts that cannot be replaced.
    pub fn takes(&self) -> Option<Kind> {
        match self.item.what {
            What::Video | What::Image => Some(Kind::Picture),
            What::Audio => Some(Kind::Sound),
            What::Text => Some(Kind::Words),
            What::Captions | What::Shape | What::Scene => None,
        }
    }
}

/// What a check found, and the choices it was for.
struct Checked {
    plan: Plan,
    template: Option<Template>,
    report: Report,
}

pub struct Review {
    /// Tells its background work from that of another one.
    pub(super) round: u64,
    pub project: String,
    pub(super) doc: Arc<Project>,
    pub rows: Vec<Row>,
    pub name: TextEdit,
    pub about: TextEdit,
    pub length: Length,
    /// The template to make a new version of, with the version that was seen.
    pub update: Option<(String, u64)>,
    /// An agent made the choices.
    pub agent: bool,
    /// The person has looked at it. From then on it is theirs.
    pub opened: bool,
    /// The parts are still being looked for in other projects.
    pub reading: bool,
    checking: bool,
    checked: Option<Checked>,
    pub saving: bool,
    /// Frames of the old video, by their number.
    pub pictures: BTreeMap<u32, (PathBuf, Pixels)>,
    /// Where those are until the template is saved.
    pub(super) folder: Option<tempfile::TempDir>,
}

impl Review {
    fn new(round: u64, project: &str, doc: Arc<Project>) -> Self {
        Self {
            round,
            project: project.into(),
            name: TextEdit::new(doc.title.clone()),
            about: TextEdit::default(),
            doc,
            rows: Vec::new(),
            length: Length::Fixed,
            update: None,
            agent: false,
            opened: false,
            reading: false,
            checking: false,
            checked: None,
            saving: false,
            pictures: BTreeMap::new(),
            folder: tempfile::tempdir().ok(),
        }
    }

    pub fn size(&self) -> [u32; 2] {
        self.doc.size.pixels()
    }

    pub fn fps(&self) -> u32 {
        self.doc.fps
    }

    fn take(&mut self, items: Vec<Item>, plan: &Plan) {
        let row = |item: Item| {
            let choice = plan.items.get(&item.id);
            Row::new(item, choice)
        };
        self.rows = items.into_iter().map(row).collect();
        self.length.clone_from(&plan.length);
        self.reading = false;
    }

    pub fn plan(&self) -> Plan {
        let mut named = HashMap::<&str, &Row>::new();
        for row in self.rows.iter().filter(|r| r.role == Role::Replace) {
            named.entry(&row.slot).or_insert(row);
        }
        let choice = |row: &Row| {
            let first = named
                .get(row.slot.as_str())
                .filter(|_| row.role == Role::Replace);
            let text = |of: fn(&Row) -> &TextEdit| {
                let text = first.map(|r| of(r).text.trim().to_owned());
                text.filter(|t| !t.is_empty())
            };
            Choice {
                role: row.role,
                slot: first.map(|_| row.slot.clone()),
                name: text(|r| &r.name),
                hint: text(|r| &r.hint),
                follow: (row.role != Role::Remake).then_some(row.follow),
                optional: first.is_some_and(|r| r.optional),
            }
        };
        Plan {
            name: self.name.text.trim().into(),
            about: self.about.text.trim().into(),
            length: self.length.clone(),
            items: self
                .rows
                .iter()
                .map(|r| (r.item.id.clone(), choice(r)))
                .collect(),
        }
    }

    /// The parts that begin a slot, by index. Others of the same slot only share it.
    pub fn slots(&self) -> Vec<usize> {
        let mut seen = std::collections::HashSet::new();
        let rows = self.rows.iter().enumerate();
        rows.filter(|(_, r)| r.role == Role::Replace && seen.insert(r.slot.as_str()))
            .map(|(i, _)| i)
            .collect()
    }

    pub fn is_checked(&self) -> bool {
        !self.checking && self.checked.as_ref().is_some_and(|c| c.plan == self.plan())
    }

    /// What the last check found.
    pub fn report(&self) -> Option<&Report> {
        self.checked.as_ref().map(|c| &c.report)
    }

    pub fn template(&self) -> Option<&Template> {
        self.checked.as_ref()?.template.as_ref()
    }

    pub fn can_save(&self) -> bool {
        self.is_checked() && self.template().is_some() && !self.saving && !self.reading
    }

    /// The old video at a slot.
    pub fn picture(&self, row: &Row) -> Option<&Pixels> {
        let frame = match self.template().and_then(|t| t.slot(&row.slot)) {
            Some(slot) => slot.sample,
            None => row.item.start + row.item.duration / 2,
        };
        self.pictures.get(&frame).map(|(_, pixels)| pixels)
    }

    pub fn set_role(&mut self, index: usize, role: Role) {
        let Some(row) = self.rows.get_mut(index) else {
            return;
        };
        if role == Role::Replace && row.takes().is_none() {
            return;
        }
        row.role = role;
        if role == Role::Replace {
            // It may have shared a slot that others still fill.
            let own = format!("part-{}", row.item.id.to_lowercase());
            let slot = std::mem::replace(&mut row.slot, own.clone());
            let shared = |r: &Row| r.role == Role::Replace && r.slot == slot;
            if !self.rows.iter().any(shared) {
                self.rows[index].slot = slot;
            }
        }
        self.settle();
    }

    /// Fills a part together with another one.
    pub fn share(&mut self, index: usize, with: usize) {
        let Some(slot) = self.rows.get(with).map(|r| r.slot.clone()) else {
            return;
        };
        if let Some(row) = self.rows.get_mut(index) {
            (row.role, row.slot) = (Role::Replace, slot);
        }
        self.settle();
    }

    /// The length cannot follow what is not a slot any more.
    fn settle(&mut self) {
        if let Length::Follows(id) = &self.length
            && !self
                .rows
                .iter()
                .any(|r| r.role == Role::Replace && &r.slot == id)
        {
            self.length = Length::Fixed;
        }
    }
}

/// What the check hands back.
pub struct Found {
    plan: Plan,
    template: Option<Template>,
    report: Report,
    pictures: Vec<(u32, PathBuf, Pixels)>,
}

impl Studio {
    /// The open video, to be made a template of.
    pub fn template_from_project(&mut self) {
        if self.locked() {
            return;
        }
        self.finish_writing();
        if self.templates.review.as_ref().is_some_and(|r| r.saving) {
            return self.show_review();
        }
        self.go(Page::Templates);
        self.read_parts(None);
    }

    /// Looks again at a video that changed. Choices for parts that are still there stay.
    pub fn check_again(&mut self) {
        let old = self.templates.review.take();
        if self.locked() {
            self.templates.review = old;
            return;
        }
        self.finish_writing();
        self.read_parts(old);
    }

    fn read_parts(&mut self, old: Option<Review>) {
        let doc = self.history.project().clone();
        if doc.clips.is_empty() {
            self.templates.view = View::List;
            self.templates.error =
                Some("Open a video with clips on its timeline, then save it as a template.".into());
            return;
        }
        let round = self.templates.next();
        let project = self.projects.open.clone();
        let mut review = Review::new(round, &project, doc.clone());
        review.opened = true;
        review.reading = true;
        let mut kept = Vec::new();
        if let Some(old) = old.filter(|o| o.project == project) {
            kept = old.rows;
            review.name = old.name;
            review.about = old.about;
            review.length = old.length;
            review.update = old.update;
        }
        self.templates.old_rows = kept;
        self.templates.review = Some(review);
        self.templates.view = View::Review;
        self.templates.error = None;
        let library = self.projects.library().clone();
        self.aside(move |tell| {
            let found = items(&doc, &library.seen(&project, &doc));
            let plan = Plan::suggested(&doc, &found);
            tell(News::Parts(round, found, plan));
        });
    }

    pub(super) fn parts_found(&mut self, round: u64, found: Vec<Item>, plan: &Plan) {
        let old = std::mem::take(&mut self.templates.old_rows);
        let Some(review) = self.templates.review.as_mut().filter(|r| r.round == round) else {
            return;
        };
        let length = review.length.clone();
        review.take(found, plan);
        if old.is_empty() {
            return;
        }
        for row in &mut review.rows {
            let same = |r: &&Row| r.item.clips.iter().any(|id| row.item.clips.contains(id));
            if let Some(old) = old.iter().find(same) {
                row.role = old.role;
                row.slot.clone_from(&old.slot);
                row.name.clone_from(&old.name);
                row.hint.clone_from(&old.hint);
                row.follow = old.follow;
                row.optional = old.optional;
            }
        }
        review.length = length;
        review.settle();
    }

    /// Keep the choices in memory until the originating turn succeeds.
    pub(super) fn review_proposal(&mut self, doc: Project, plan: &Plan) -> Answer<()> {
        if self.templates.review.is_some() {
            return Err("Studio is already checking a video template.".into());
        }
        let round = self.templates.next();
        let project = self.projects.open.clone();
        let found = items(&doc, &Seen::default());
        let mut review = Review::new(round, &project, Arc::new(doc));
        review.take(found, plan);
        review.name = TextEdit::new(plan.name.trim().to_owned());
        review.about = TextEdit::new(plan.about.trim().to_owned());
        review.agent = true;
        self.templates.review = Some(review);
        Ok(())
    }

    pub(crate) fn finish_template_proposal(&mut self, success: bool) {
        if !self.templates.review.as_ref().is_some_and(|r| {
            r.agent
                && !r.opened
                && !r.checking
                && r.checked.is_none()
                && r.project == self.projects.open
        }) {
            return;
        }
        if success && self.review_is_current() {
            self.check_review();
        } else {
            self.templates.review = None;
            if success {
                self.templates.error = Some(CHANGED.into());
            }
        }
    }

    pub fn show_review(&mut self) {
        if let Some(review) = &mut self.templates.review {
            review.opened = true;
            self.go(Page::Templates);
            self.templates.view = View::Review;
        }
    }

    pub fn drop_review(&mut self) {
        if self.templates.review.as_ref().is_some_and(|r| r.saving) {
            return;
        }
        self.templates.review = None;
        self.templates.error = None;
        if self.templates.view == View::Review {
            self.templates.view = View::List;
        }
    }

    /// Checks the choices if they are not those of the last check.
    pub(super) fn check_review(&mut self) {
        let Some(review) = &mut self.templates.review else {
            return;
        };
        if (!review.opened && !review.agent) || review.reading || review.checking || review.saving {
            return;
        }
        let plan = review.plan();
        if review.checked.as_ref().is_some_and(|c| c.plan == plan) {
            return;
        }
        review.checking = true;
        let (round, doc) = (review.round, review.doc.clone());
        let files = Arc::new(self.projects.library().files(&review.project));
        let folder = review.folder.as_ref().map(|f| f.path().to_owned());
        let drawn: Vec<u32> = review.pictures.keys().copied().collect();
        self.aside(move |tell| {
            let (template, report) = draft(&files, &doc, &plan);
            let mut pictures = Vec::new();
            let slots = template.iter().flat_map(|t| &t.slots);
            let mut frames: Vec<u32> = slots.map(|s| s.sample).collect();
            frames.sort_unstable();
            frames.dedup();
            frames.retain(|f| !drawn.contains(f));
            for frame in frames {
                let Some(folder) = &folder else { break };
                let path = folder.join(format!("{frame}.png"));
                match crate::tools::draw(&doc, &files, frame, None, &path) {
                    Ok(()) => {
                        if let Some(pixels) = picture(&path) {
                            pictures.push((frame, path, pixels));
                        }
                    }
                    Err(error) => tracing::warn!(%error, frame, "no sample picture"),
                }
            }
            let found = Found {
                plan,
                template,
                report,
                pictures,
            };
            tell(News::Checked(round, Box::new(found)));
        });
    }

    pub(super) fn review_checked(&mut self, round: u64, found: Found) {
        let Some(review) = self.templates.review.as_mut().filter(|r| r.round == round) else {
            return;
        };
        review.checking = false;
        for (frame, path, pixels) in found.pictures {
            review.pictures.insert(frame, (path, pixels));
        }
        review.checked = Some(Checked {
            plan: found.plan,
            template: found.template,
            report: found.report,
        });
        if review.agent
            && !review.opened
            && review.update.is_none()
            && review.can_save()
            && self.projects.verify_trust_folder()
        {
            self.save_template();
        }
    }

    /// Whether the video is still the one that was checked.
    pub fn review_is_current(&self) -> bool {
        self.templates.review.as_ref().is_none_or(|r| {
            r.project == self.projects.open && same_video(self.history.project(), &r.doc)
        })
    }

    /// Save only the video that passed the check.
    pub fn save_template(&mut self) {
        if !self.review_is_current() {
            self.templates.error = Some(CHANGED.into());
            return;
        }
        let Some(review) = self.templates.review.as_mut().filter(|r| r.can_save()) else {
            return;
        };
        let Some(template) = review.template().cloned() else {
            return;
        };
        review.saving = true;
        self.templates.error = None;
        let samples: BTreeMap<_, _> = template
            .slots
            .iter()
            .filter_map(|s| Some((s.id.clone(), review.pictures.get(&s.sample)?.0.clone())))
            .collect();
        let (round, update) = (review.round, review.update.clone());
        let (library, project) = (self.projects.library().clone(), review.project.clone());
        self.aside(move |tell| {
            let new = New {
                template: &template,
                made_with: made_with(&library, &project),
                files: &library.files(&project),
                samples,
            };
            let old = update.as_ref().map(|(id, seen)| (id.as_str(), *seen));
            tell(News::Saved(round, library.templates().save(old, &new)));
        });
    }

    pub(super) fn template_saved(
        &mut self,
        round: u64,
        saved: Answer<emotion_library::templates::Summary>,
    ) {
        let ours = self
            .templates
            .review
            .as_ref()
            .is_some_and(|r| r.round == round);
        match saved {
            Ok(summary) => {
                self.refresh_templates();
                if ours {
                    self.templates.review = None;
                    self.templates.view = View::List;
                    self.templates.notice = Some(format!(
                        "Saved “{}”{}.",
                        summary.name,
                        match summary.revision {
                            1 => String::new(),
                            n => format!(" as version {n}"),
                        }
                    ));
                }
            }
            Err(error) => {
                if ours && let Some(review) = &mut self.templates.review {
                    review.saving = false;
                }
                self.templates.error = Some(error);
            }
        }
    }
}
