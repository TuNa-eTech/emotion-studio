//! The saved templates: names, versions and the trash.

use emotion_library::templates::{Summary, Version};
use rune::TextEdit;

use super::{News, Sample, View, picture};
use crate::pages::Page;
use crate::studio::Studio;

/// One template, looked at closely.
pub struct Details {
    pub summary: Summary,
    pub version: Version,
    pub name: TextEdit,
    pub about: TextEdit,
}

impl Details {
    pub fn is_renamed(&self) -> bool {
        self.name.text.trim() != self.summary.name || self.about.text.trim() != self.summary.about
    }
}

impl Studio {
    pub fn refresh_templates(&mut self) {
        match self.projects.library().templates().list() {
            Ok(catalog) => self.templates.catalog = catalog,
            Err(error) => self.templates.error = Some(error),
        }
        self.load_template_pictures();
    }

    /// What the page needs when somebody comes to it.
    pub(crate) fn open_templates(&mut self) {
        self.templates.error = None;
        let kept = match self.templates.view {
            View::Review => self.templates.review.is_some(),
            View::Form => self.templates.form.is_some(),
            View::Details => self.templates.details.is_some(),
            View::List | View::Trash => true,
        };
        if !kept {
            self.templates.view = View::List;
        }
        if let Some(review) = &mut self.templates.review
            && self.templates.view == View::Review
        {
            review.opened = true;
        }
        self.refresh_templates();
    }

    /// The first sample of each template, and all of the one in use.
    pub(super) fn load_template_pictures(&mut self) {
        let templates = &self.templates;
        let store = self.projects.library().templates();
        let firsts = templates.catalog.templates.iter();
        let firsts: Vec<(String, u64)> = firsts.map(|t| (t.id.clone(), t.revision)).collect();
        let form = templates.form.as_ref().map(|f| (f.id.clone(), &f.version));
        let details = templates.details.as_ref();
        let details = details.map(|d| (d.summary.id.clone(), &d.version));
        let whole = form.into_iter().chain(details);
        let mut wanted: Vec<Sample> = whole
            .flat_map(|(id, version)| {
                let slots = version.template.slots.iter();
                slots.map(move |s| (id.clone(), version.revision, s.id.clone()))
            })
            .collect();
        wanted.retain(|sample| !templates.pictures.contains_key(sample));
        let there: std::collections::HashSet<(String, u64)> = templates
            .pictures
            .keys()
            .map(|(id, revision, _)| (id.clone(), *revision))
            .collect();
        self.aside(move |tell| {
            for (id, revision) in firsts.into_iter().filter(|key| !there.contains(key)) {
                if let Ok(version) = store.version(&id, revision) {
                    let mut slots = version.template.slots.iter();
                    let first = slots.find(|s| store.sample(&id, revision, &s.id).is_some());
                    wanted.extend(first.map(|s| (id.clone(), revision, s.id.clone())));
                }
            }
            let read = |sample: Sample| {
                let path = store.sample(&sample.0, sample.1, &sample.2)?;
                Some((sample, picture(&path)?))
            };
            let pictures: Vec<_> = wanted.into_iter().filter_map(read).collect();
            if !pictures.is_empty() {
                tell(News::Pictures(pictures));
            }
        });
    }

    pub fn open_template(&mut self, id: &str) {
        let store = self.projects.library().templates();
        let found = store.summary(id).and_then(|s| Ok((store.load(id)?, s)));
        self.go(Page::Templates);
        match found {
            Ok((version, summary)) => {
                self.templates.details = Some(Details {
                    name: TextEdit::new(summary.name.clone()),
                    about: TextEdit::new(summary.about.clone()),
                    summary,
                    version,
                });
                self.templates.view = View::Details;
                self.templates.error = None;
                self.load_template_pictures();
            }
            Err(error) => self.templates.error = Some(error),
        }
    }

    pub fn rename_template(&mut self) {
        let Some(details) = &self.templates.details else {
            return;
        };
        let (id, name) = (details.summary.id.clone(), &details.name.text);
        let store = self.projects.library().templates();
        match store.rename(&id, name, &details.about.text) {
            Ok(_) => {
                self.refresh_templates();
                self.open_template(&id);
            }
            Err(error) => self.templates.error = Some(error),
        }
    }

    /// Makes an older version the last one again.
    pub fn restore_template(&mut self, revision: u64) {
        let Some(id) = self
            .templates
            .details
            .as_ref()
            .map(|d| d.summary.id.clone())
        else {
            return;
        };
        match self.projects.library().templates().restore(&id, revision) {
            Ok(summary) => {
                self.refresh_templates();
                self.open_template(&id);
                self.templates.notice = Some(format!(
                    "Version {revision} is in use again, as version {}.",
                    summary.revision
                ));
            }
            Err(error) => self.templates.error = Some(error),
        }
    }

    pub fn trash_template(&mut self, id: &str, trashed: bool) {
        match self.projects.library().templates().trash(id, trashed) {
            Ok(summary) => {
                self.templates.details = None;
                if self.templates.form.as_ref().is_some_and(|f| f.id == id) {
                    self.templates.form = None;
                }
                self.templates.view = match trashed {
                    true => View::List,
                    false => self.templates.view,
                };
                self.refresh_templates();
                self.templates.notice = Some(match trashed {
                    true => format!("“{}” is in the trash. Your videos stay.", summary.name),
                    false => format!("“{}” is back.", summary.name),
                });
            }
            Err(error) => self.templates.error = Some(error),
        }
    }

    /// One step back on the page. Returns whether there was one.
    pub fn templates_back(&mut self) -> bool {
        self.templates.error = None;
        match self.templates.view {
            View::List => return false,
            View::Review => {
                // The choices stay until they are saved or discarded.
                self.templates.view = View::List;
            }
            View::Form => {
                if self.templates.form.as_ref().is_some_and(|f| f.making) {
                    return true;
                }
                self.templates.form = None;
                self.templates.view = View::List;
            }
            View::Details | View::Trash => {
                self.templates.details = None;
                self.templates.view = View::List;
            }
        }
        true
    }
}
