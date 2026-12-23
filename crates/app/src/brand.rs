//! Local workspace. Draft edits, project defaults and reviewed video edits have separate lifetimes.
use crate::{
    brand_edit::{self, Review, Scope},
    pages::Page,
    studio::Studio,
};
use emotion_library::brand::{Item, Kit, Pin, Store, uid};
use rune::{TextEdit, image::Pixels};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, String>;

#[derive(Default)]
pub struct Brand {
    pub manage: Option<Manage>,
    pub sources: crate::brand_sources::Sources,
    pub kits: Vec<Kit>,
    pub published: Vec<Kit>,
    pub pinned: Option<Pin>,
    pub pinned_name: Option<String>,
    pub kit: Option<Kit>,
    pub editor: bool,
    pub show_chat: bool,
    pub chat: crate::brand_chat::Chat,
    pub search: TextEdit,
    pub context: TextEdit,
    pub fields: Vec<TextEdit>,
    pub editing: Option<Item>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub scope: Scope,
    pub check: bool,
    pub excluded: BTreeSet<String>,
    pub options: Options,
    pub review: Option<Review>,
    pub frames: Option<(Pixels, Pixels)>,
    pub families: BTreeMap<String, String>,
    pub logos: BTreeMap<String, Pixels>,
    pub capturing: bool,
}
pub enum Manage {
    Trash(Vec<Kit>),
    Delete(usize),
    Remove(String),
    Publish,
    History(Vec<(String, Pin)>, u64),
    Compare(Box<Kit>),
    Fork(bool, Box<TextEdit>),
    Sources,
    Share,
    Sync(Box<emotion_library::brand::Sync>, BTreeSet<usize>),
}
#[derive(Clone, Copy)]
pub struct Options {
    pub font: bool,
    pub term: bool,
    pub color: bool,
    pub size: bool,
    pub position: bool,
    pub logo: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            font: true,
            term: true,
            color: true,
            size: true,
            position: false,
            logo: true,
        }
    }
}

fn percent(v: Option<f32>) -> String {
    v.map_or_else(String::new, |x| (100. * x).to_string())
}
fn fraction(v: &str) -> Result<Option<f32>> {
    if v.trim().is_empty() {
        return Ok(None);
    }
    v.trim()
        .parse::<f32>()
        .ok()
        .filter(|x| x.is_finite() && (0.0..=100.).contains(x))
        .map(|x| Some(x / 100.))
        .ok_or("Enter a percentage between 0 and 100.".into())
}
impl Brand {
    pub fn edit(&mut self, item: Option<Item>) {
        self.error = None;
        self.notice = None;
        let values = if let Some(i) = &item {
            vec![
                i.name.clone(),
                i.group.clone(),
                i.role.clone(),
                i.color.clone(),
                percent(i.size),
                percent(i.position.map(|p| p[0])),
                percent(i.position.map(|p| p[1])),
                i.when.clone(),
                i.note.clone(),
                percent(i.width),
                i.term.clone(),
            ]
        } else if let Some(k) = &self.kit {
            vec![k.name.clone(), k.tags.clone()]
        } else {
            return;
        };
        self.fields = values.into_iter().map(TextEdit::new).collect();
        self.editing = item;
    }
    fn edited(&self) -> Result<Kit> {
        let mut k = self.kit.clone().ok_or("Choose a kit.")?;
        let v = |n: usize| self.fields[n].text.trim().to_owned();
        if let Some(mut item) = self.editing.clone() {
            item.name = v(0);
            item.group = v(1);
            item.role = v(2);
            item.color = v(3);
            item.size = fraction(&v(4))?;
            item.position = match (fraction(&v(5))?, fraction(&v(6))?) {
                (Some(x), Some(y)) => Some([x, y]),
                (None, None) => None,
                _ => return Err("Provide both center coordinates or leave both empty.".into()),
            };
            item.when = v(7);
            item.note = v(8);
            item.width = fraction(&v(9))?;
            item.term = v(10);
            if let Some(old) = k.items.iter_mut().find(|i| i.id == item.id) {
                *old = item
            } else {
                k.items.push(item)
            }
        } else {
            k.name = v(0);
            k.tags = v(1)
        }
        Ok(k)
    }
    pub fn context_for(&self, aspect: &str) -> Result<BTreeMap<String, String>> {
        let mut ctx = crate::dna::context(&self.context.text)?;
        ctx.insert("aspect".into(), aspect.into());
        Ok(ctx)
    }
    fn resolve(
        &self,
        ctx: &BTreeMap<String, String>,
        ids: &[String],
        opts: Options,
    ) -> Result<(Vec<Item>, Vec<String>)> {
        let kit = self.kit.as_ref().ok_or("Choose a kit.")?;
        if ids.iter().any(|id| !kit.items.iter().any(|i| i.id == *id)) {
            return Err("Unknown brand item.".into());
        }
        let mut notes = vec![];
        let mut items = vec![];
        for item in &kit.items {
            if self.excluded.contains(&item.id) || !ids.contains(&item.id) {
                continue;
            }
            match item.matches(ctx) {
                Ok(true) => {}
                Ok(false) => {
                    notes.push(format!("{} · Context does not match", item.name));
                    continue;
                }
                Err(e) => {
                    notes.push(format!("{} · {e}", item.name));
                    continue;
                }
            }
            let mut i = item.clone();
            if !i.logo.is_empty() {
                if !opts.logo {
                    continue;
                }
            } else {
                if !opts.color {
                    i.color.clear()
                }
                if !opts.size {
                    i.size = None
                }
                if !opts.position {
                    i.position = None
                }
                if !opts.font {
                    i.font.clear()
                }
                if !opts.term {
                    i.term.clear()
                }
                if i.font.is_empty()
                    && i.term.is_empty()
                    && i.color.is_empty()
                    && i.size.is_none()
                    && i.position.is_none()
                {
                    notes.push(format!(
                        "{} · No enabled style fields. Review notes manually.",
                        item.name
                    ));
                    continue;
                }
            }
            items.push(i);
        }
        if items.is_empty() {
            return Err(format!("No applicable items. {}", notes.join(" · ")));
        }
        Ok((items, notes))
    }
}

impl Studio {
    pub fn brand_store(&self) -> Store {
        Store::new(self.projects.library().root())
    }
    pub fn brand_run(&mut self, f: impl FnOnce(&mut Studio) -> Result<()>) {
        self.brand.error = None;
        if let Err(e) = f(self) {
            self.brand.error = Some(e)
        }
    }
    pub fn refresh_brands(&mut self) {
        let store = self.brand_store();
        self.brand_run(|s| {
            let kits = store.list()?;
            s.brand.published = kits
                .iter()
                .filter(|k| k.revision > 0)
                .filter_map(|k| store.version(&k.pin()).ok())
                .collect();
            s.brand.kits = kits;
            s.brand.pinned = None;
            s.brand.pinned_name = None;
            if let Some(key) = &s.projects.trust_key {
                s.brand.pinned = store.pin(key)?;
                if let Some(pin) = &s.brand.pinned {
                    s.brand.pinned_name = store.version(pin).ok().map(|v| v.name)
                }
            }
            Ok(())
        });
    }
    pub fn refresh_brand_project(&mut self) {
        self.brand = Brand::default();
        self.refresh_brands();
    }
    pub fn brand_leave(&mut self) {
        self.brand = Brand {
            kits: std::mem::take(&mut self.brand.kits),
            published: std::mem::take(&mut self.brand.published),
            pinned: self.brand.pinned.take(),
            pinned_name: self.brand.pinned_name.take(),
            ..Default::default()
        };
    }
    pub fn brand_back(&mut self) {
        let b = &mut self.brand;
        b.error = None;
        b.notice = None;
        if b.manage.take().is_some() {
            b.sources = Default::default();
        } else if !b.fields.is_empty() {
            b.fields.clear();
            b.editing = None;
            if b.kit.as_ref().is_some_and(|p| p.draft == 0) {
                self.brand_leave()
            }
        } else if b.review.take().is_some() {
            b.frames = None
        } else if b.show_chat {
            b.show_chat = false;
            b.chat = Default::default()
        } else if b.editor || b.kit.is_none() {
            self.go(Page::Editor)
        } else {
            self.brand_leave();
            self.refresh_brands()
        }
    }
    pub fn brand_open(&mut self, k: Kit, editor: bool) {
        self.brand_leave();
        self.brand.editor = editor;
        self.brand.kit = Some(k);
        self.brand_logos();
    }
    fn brand_logos(&mut self) {
        let Some(kit) = self.brand.kit.as_ref() else {
            return;
        };
        let store = self.brand_store();
        self.brand.families.clear();
        for item in kit.items.iter().filter(|i| !i.font.is_empty()) {
            self.brand
                .families
                .entry(item.font.clone())
                .or_insert_with(|| {
                    store
                        .font(&kit.id, &item.font)
                        .and_then(|path| emotion_render::ProjectFont::read(&path, &item.font))
                        .map_or_else(|_| "Missing font".into(), |face| face.family().to_owned())
                });
        }
        self.brand.logos.clear();
        for i in kit.items.iter().filter(|i| !i.logo.is_empty()) {
            if let Ok(path) = store.logo(&kit.id, &i.logo)
                && let Ok(data) = std::fs::read(path)
                && let Some((w, h, rgba)) = rune::image::png_rgba_bytes(&data)
            {
                // Keep only the small preview in memory. The renderer loads the original.
                let step = w.max(h).div_ceil(144).max(1);
                let mut thumb = Vec::new();
                for y in (0..h).step_by(step as usize) {
                    for x in (0..w).step_by(step as usize) {
                        let offset = ((y * w + x) * 4) as usize;
                        thumb.extend_from_slice(&rgba[offset..offset + 4]);
                    }
                }
                self.brand.logos.insert(
                    i.id.clone(),
                    Pixels::from_rgba(w.div_ceil(step), h.div_ceil(step), thumb),
                );
            }
        }
    }
    pub fn brand_new(&mut self, chat: bool) -> Result<()> {
        let mut k = Kit {
            id: uid(),
            name: if chat {
                "Untitled brand".into()
            } else {
                String::new()
            },
            ..Default::default()
        };
        if chat {
            self.brand_store().save(&mut k)?;
        }
        self.brand_open(k, false);
        if chat {
            self.brand.show_chat = true;
            self.open_brand_chat()
        } else {
            self.brand.edit(None)
        }
        Ok(())
    }
    pub fn brand_save_form(&mut self) -> Result<()> {
        let k = self.brand.edited()?;
        self.accept_brand_draft(k)?;
        self.brand.fields.clear();
        self.brand.editing = None;
        Ok(())
    }
    pub fn accept_brand_draft(&mut self, mut kit: Kit) -> Result<()> {
        let prev = self.brand.kit.as_ref().ok_or("Choose a kit.")?;
        if self.brand.editor
            || kit.id != prev.id
            || kit.draft != prev.draft
            || kit.revision != prev.revision
        {
            return Err("Draft changed. Reopen the kit.".into());
        }
        self.brand_store().save(&mut kit)?;
        self.brand.kit = Some(kit);
        self.brand_logos();
        self.refresh_brands();
        self.brand.notice = Some("Draft saved. Save a version to use it in a project.".into());
        Ok(())
    }
    pub fn brand_publish(&mut self) -> Result<()> {
        let store = self.brand_store();
        let k = self.brand.kit.as_mut().ok_or("Choose a kit.")?;
        if self.brand.editor || k.items.is_empty() {
            return Err("Add a brand item first.".into());
        }
        store.publish(k)?;
        self.brand.notice = Some(format!(
            "Saved v{}. Existing project pins stay unchanged.",
            k.revision
        ));
        self.refresh_brands();
        Ok(())
    }
    pub fn brand_capture_start(&mut self) {
        self.go(Page::BrandKits);
        self.brand_leave();
        self.brand.capturing = true;
    }
    pub fn brand_capture(&mut self, existing: Option<Kit>) -> Result<()> {
        if !self.projects.verify_trust_folder() {
            return Err("Project folder changed. Reopen it before capturing.".into());
        }
        let mut k = existing.unwrap_or_else(|| Kit {
            id: uid(),
            name: self.history.project().title.clone(),
            ..Default::default()
        });
        let items = brand_edit::capture(self, &self.brand_store(), &k.id)?;
        k.items.extend(items);
        self.brand_store().save(&mut k)?;
        self.brand_open(k, false);
        self.refresh_brands();
        self.brand.notice = Some(
            "Selection copied to draft. Review the properties before saving a version.".into(),
        );
        Ok(())
    }
    pub fn brand_use_default(&mut self, check: bool) {
        self.go(Page::BrandKits);
        self.brand_leave();
        if let Some(pin) = self.brand.pinned.clone() {
            self.brand_use(pin, check)
        } else {
            self.brand.check = check;
            self.brand.notice = Some("Choose a saved version for this project.".into())
        }
    }
    pub fn brand_use(&mut self, pin: Pin, check: bool) {
        self.go(Page::BrandKits);
        self.brand_run(|s| {
            let kit = s.brand_store().version(&pin)?;
            s.brand_open(kit, true);
            s.brand.check = check;
            if check && s.timeline.selected.is_empty() {
                s.brand.scope = Scope::Project;
            }
            Ok(())
        });
    }
    pub fn brand_pin(&mut self, pin: Option<Pin>) -> Result<()> {
        if !self.projects.verify_trust_folder() {
            return Err("Project folder changed. Reopen it before pinning.".into());
        }
        let key = self
            .projects
            .trust_key
            .as_deref()
            .ok_or("Cannot identify project.")?;
        self.brand_store().set_pin(key, pin.as_ref())?;
        self.brand.pinned_name = pin
            .as_ref()
            .and_then(|_| self.brand.kit.as_ref().map(|k| k.name.clone()));
        self.brand.pinned = pin;
        self.brand.notice = Some("Project default updated. Timeline unchanged.".into());
        Ok(())
    }
    pub fn propose_brand_edit(
        &mut self,
        ids: Vec<String>,
        opts: Options,
        check: bool,
    ) -> Result<()> {
        if !self.projects.verify_trust_folder() {
            return Err("Reopen the changed project folder before reviewing.".into());
        }

        let b = &self.brand;
        let k = b.kit.as_ref().ok_or("Choose a kit.")?;
        let store = self.brand_store();
        if !b.editor || store.version(&k.pin())? != *k {
            return Err("Reopen a saved version.".into());
        }
        let ctx = b.context_for(self.history.project().size.name())?;
        let (items, notes) = b.resolve(&ctx, &ids, opts)?;
        let mut review =
            brand_edit::review(self, &store, &k.pin(), &items, b.scope.clone(), check)?;
        review.notes.extend(notes);
        self.brand.frames = None;
        self.brand.review = Some(review);
        self.brand.check = check;
        self.brand.notice = None;
        Ok(())
    }
    pub fn brand_preview(&mut self, frame: u32) -> Result<()> {
        let r = self.brand.review.as_ref().ok_or("Review changes first.")?;
        self.brand.frames = Some(r.preview(self, frame)?);
        Ok(())
    }
    pub fn brand_apply(&mut self) -> Result<()> {
        let kit = self.brand.kit.as_ref().ok_or("Select a saved kit.")?;
        if self.brand_store().version(&kit.pin())? != *kit {
            return Err("The saved kit changed. Open it again.".into());
        }
        let r = self.brand.review.take().ok_or("Review changes first.")?;
        if let Err(e) = r.apply(self) {
            self.brand.review = Some(r);
            return Err(e);
        }
        self.go(Page::Editor);
        Ok(())
    }
}

impl Studio {
    pub fn brand_manage(&mut self, command: &str) -> Result<()> {
        let store = self.brand_store();
        let k = self
            .brand
            .kit
            .as_ref()
            .filter(|_| !self.brand.editor)
            .ok_or("Open a draft.")?;
        let page = match command {
            "/new" => return self.brand_new(true),
            "/list" => {
                self.refresh_brand_project();
                return Ok(());
            }
            "/publish" => Manage::Publish,
            "/trash" => Manage::Trash(store.trashed()?),
            "/delete" => Manage::Delete(store.usages(&k.id)?.len()),
            "/sources" => Manage::Sources,
            "/share" if k.revision > 0 => Manage::Share,
            "/history" => {
                let mut pins = store.usages(&k.id)?;
                for (key, _) in &mut pins {
                    *key = self
                        .projects
                        .entries
                        .iter()
                        .find(|e| {
                            crate::projects::trust_key(self.projects.library(), &e.id).as_ref()
                                == Some(key)
                        })
                        .and_then(|e| e.title.clone())
                        .unwrap_or_else(|| "Unavailable project".into());
                }
                Manage::History(pins, k.revision)
            }
            "/variant" | "/copy" if k.revision > 0 => Manage::Fork(
                command == "/variant",
                Box::new(TextEdit::new(format!(
                    "{} {}",
                    k.name,
                    if command == "/variant" {
                        "variant"
                    } else {
                        "copy"
                    }
                ))),
            ),
            "/sync" => Manage::Sync(Box::new(store.sync(k)?), Default::default()),
            "/share" | "/variant" | "/copy" => return Err("Save a version first.".into()),
            _ => {
                return Err(
                    "Use /new, /list, /publish, /history, /copy, /variant, /sync, /sources, /share, /trash or /delete."
                        .into(),
                );
            }
        };
        self.brand.manage = Some(page);
        self.brand.notice = None;
        Ok(())
    }
    pub fn brand_loaded(&mut self, kit: Kit) {
        self.brand_open(kit, false);
        self.refresh_brands();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_position_and_conditions_preserve_brand_exceptions() {
        let item = Item {
            id: uid(),
            name: "A".into(),
            color: "#334411".into(),
            position: Some([0.2, 0.4]),
            when: "aspect=9:16".into(),
            ..Default::default()
        };
        let ids = vec![item.id.clone()];
        let mut b = Brand {
            kit: Some(Kit {
                items: vec![item],
                ..Default::default()
            }),
            ..Default::default()
        };
        let ctx = b.context_for("9:16").unwrap();
        let opts = Options::default();
        assert_eq!(b.resolve(&ctx, &ids, opts).unwrap().0[0].position, None);
        assert!(
            b.resolve(&b.context_for("16:9").unwrap(), &ids, opts)
                .is_err()
        );
        assert!(b.resolve(&ctx, &["other".into()], opts).is_err());
        b.excluded.insert(ids[0].clone());
        assert!(b.resolve(&ctx, &ids, opts).is_err());
    }
}
