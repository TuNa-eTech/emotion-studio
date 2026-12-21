//! Sorting and selection never change the document.
use crate::catalog::{GROUPS, PRESETS, Variant};
use crate::media::Filter;
use crate::studio::Studio;
use emotion_library::{Library as Workspace, LibraryIndex};
use emotion_project::{Asset, Edit, MediaFolders, Project as Document};
use indexmap::IndexSet;
use rune::{TextEdit, Tx};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::time::Duration;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaSource {
    #[default]
    Project,
    Library,
    Catalog,
}
pub use MediaSource::*;
impl MediaSource {
    pub const ALL: [Self; 3] = [Project, Library, Catalog];
    pub fn name(self) -> &'static str {
        match self {
            Project => "Project",
            Library => "Library",
            Catalog => "Catalog",
        }
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Usage {
    #[default]
    Any,
    Used,
    Unused,
    Missing,
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    #[default]
    Used,
    Name,
    Newest,
}
#[derive(Default)]
pub struct Query {
    pub search: TextEdit,
    pub filter: Filter,
    pub usage: Usage,
    pub order: Order,
    pub scope: Option<String>,
    pub group: usize,
    pub scroll: Rc<Cell<f32>>,
}
pub struct Naming {
    pub old: Option<String>,
    pub parent: String,
    pub edit: TextEdit,
}
#[derive(Default)]
pub struct Browser {
    pub source: MediaSource,
    queries: [Query; 3],
    pub selected: IndexSet<String>,
    pub anchor: Option<String>,
    pub directory: Option<String>,
    pub naming: Option<Naming>,
    pub target: Option<String>,
    pub folder_rects: HashMap<String, [f32; 4]>,
    pub viewport: [f32; 4],
    pub confirm: Vec<String>,
    pub variants: HashSet<&'static str>,
    pub used: HashMap<String, u32>,
    pub index: LibraryIndex,
    pub index_revision: u64,
    pending: Option<mpsc::Receiver<Result<LibraryIndex, String>>>,
    refresh: bool,
}
impl Browser {
    pub fn folder_at(&self, [x, y]: [f32; 2]) -> Option<String> {
        let over = |[l, t, w, h]: [f32; 4]| x >= l && x < l + w && y >= t && y < t + h;
        if self.directory.is_none() || !over(self.viewport) {
            return None;
        }
        self.folder_rects
            .iter()
            .find_map(|(path, r)| over(*r).then(|| path.clone()))
    }
    pub fn query(&self) -> &Query {
        &self.queries[self.source as usize]
    }
    pub fn query_mut(&mut self) -> &mut Query {
        &mut self.queries[self.source as usize]
    }
    pub fn reset_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.confirm.clear();
    }
    pub fn switch(&mut self, source: MediaSource, tx: &mut Tx) {
        self.source = source;
        self.reset_selection();
        self.naming = None;
        self.refresh = true;
        tx.scroll_to("media-list", 0., self.query().scroll.get());
    }
    /// Rescan on entry, explicit refresh and project edits. While a scan is running,
    /// coalesce additional changes and discard the obsolete result before publishing.
    pub fn invalidate(&mut self) {
        self.refresh = true;
    }
    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }
    pub fn tick(
        &mut self,
        lib: &Workspace,
        id: &str,
        p: &Arc<Document>,
        tx: &mut Tx,
    ) -> Result<bool, String> {
        if self.source != Library {
            return Ok(false);
        }
        if let Some(rx) = &self.pending {
            tx.wake_after(Duration::from_millis(60));
            let next = match rx.try_recv() {
                Ok(next) => next,
                Err(mpsc::TryRecvError::Empty) => return Ok(false),
                Err(_) => Err("Library scan stopped.".into()),
            };
            self.pending = None;
            if !self.refresh {
                self.index = next?;
                self.index_revision = self.index_revision.wrapping_add(1);
                self.selected.retain(|id| self.index.items.contains_key(id));
                return Ok(true);
            }
        }
        if !std::mem::take(&mut self.refresh) {
            return Ok(false);
        }
        let (send, recv) = mpsc::channel();
        let (lib, id, p) = (lib.clone(), id.to_string(), p.clone());
        self.pending = Some(recv);
        let scan = move || {
            let _ = send.send(lib.media_index(&id, &p).map_err(|err| err.to_string()));
        };
        if rune::is_headless() {
            scan();
            self.index = self.pending.take().unwrap().recv().unwrap()?;
            self.index_revision = self.index_revision.wrapping_add(1);
            return Ok(true);
        }
        std::thread::spawn(scan);
        tx.wake_after(Duration::from_millis(35));
        Ok(true)
    }
    pub fn variant(&self, id: &str) -> Option<Variant> {
        let preset = PRESETS.into_iter().find(|p| p.id == id)?;
        Some(Variant {
            preset,
            warm: self.variants.contains(preset.id),
        })
    }
    pub fn ids(&self, p: &Document, missing: impl Fn(&str) -> bool) -> Vec<String> {
        let q = self.query();
        let term = q.search.text.trim().to_lowercase();
        if self.source == Catalog {
            let mut presets: Vec<_> = PRESETS
                .iter()
                .filter(|item| {
                    (q.group == 0 || item.group == GROUPS[q.group])
                        && format!("{} {} {}", item.title, item.tags, item.group)
                            .to_lowercase()
                            .contains(&term)
                })
                .collect();
            presets.sort_by_key(|v| std::cmp::Reverse(self.used.get(v.id).copied().unwrap_or(0)));
            return presets.iter().map(|v| v.id.to_string()).collect();
        }
        let mut counts = HashMap::new();
        for c in &p.clips {
            if let Some(key) = c.content.asset() {
                *counts.entry(key).or_insert(0usize) += 1;
            }
        }
        let fits = |a: &Asset, n: usize| {
            q.filter.takes(a.media)
                && a.name.to_lowercase().contains(&term)
                && match q.usage {
                    Usage::Any => true,
                    Usage::Used => n > 0,
                    Usage::Unused => n == 0,
                    Usage::Missing => missing(&a.id),
                }
        };
        let mut items: Vec<(&Asset, usize)> = match self.source {
            Project => p
                .assets
                .iter()
                .rev()
                .filter(|a| {
                    self.directory
                        .as_deref()
                        .is_none_or(|d| p.folders.location(&a.id) == d)
                })
                .map(|a| (a, *counts.get(a.id.as_str()).unwrap_or(&0)))
                .collect(),
            Library => {
                let mut items: Vec<_> = self
                    .index
                    .items
                    .values()
                    .filter(|i| {
                        q.scope
                            .as_ref()
                            .is_none_or(|id| i.sources.iter().any(|(s, _)| s == id))
                    })
                    .collect();
                items.sort_by(|a, b| {
                    b.modified
                        .cmp(&a.modified)
                        .then_with(|| a.asset.id.cmp(&b.asset.id))
                });
                items.iter().map(|i| (&i.asset, i.uses)).collect()
            }
            Catalog => unreachable!(),
        };
        items.retain(|(a, n)| fits(a, *n));
        match q.order {
            Order::Name => items.sort_by_cached_key(|(a, _)| a.name.to_lowercase()),
            Order::Used => items.sort_by_key(|(_, n)| std::cmp::Reverse(*n)),
            Order::Newest => {}
        }
        items.into_iter().map(|(a, _)| a.id.clone()).collect()
    }

    pub fn pick(&mut self, key: &str, extend: bool, toggle: bool, ids: &[String]) {
        self.confirm.clear();
        if extend
            && let Some(a) = self
                .anchor
                .as_ref()
                .and_then(|a| ids.iter().position(|id| id == a))
            && let Some(b) = ids.iter().position(|id| id == key)
        {
            if !toggle {
                self.selected.clear();
            }
            self.selected
                .extend(ids[a.min(b)..=a.max(b)].iter().cloned());
            return;
        }
        if !toggle {
            self.selected.clear();
        }
        if !self.selected.shift_remove(key) {
            self.selected.insert(key.into());
        }
        self.anchor = Some(key.into());
    }
}
impl Studio {
    pub fn media_ids(&self) -> Vec<String> {
        self.media
            .browser
            .ids(self.history.project(), |id| self.media.is_missing(id))
    }
    pub fn browsing_asset(&self, id: &str) -> Option<&Asset> {
        match self.media.browser.source {
            Project => self.history.project().asset(id),
            Library => self.media.browser.index.items.get(id).map(|i| &i.asset),
            Catalog => None,
        }
    }
    pub fn in_folder(&mut self, path: Option<String>) {
        self.media.browser.directory = path;
        self.media.browser.reset_selection();
    }
    pub fn move_files(&mut self, ids: &[String], path: &str) {
        let mut folders = self.history.project().folders.clone();
        if !folders.contains(path) {
            return;
        }
        for id in ids {
            folders.assign(id, path);
        }
        self.edit("Move media", [Edit::SetFolders(folders)]);
        self.media.browser.reset_selection();
    }
    pub fn start_folder(&mut self, old: Option<String>) {
        let parent = old
            .as_deref()
            .map(MediaFolders::parent)
            .unwrap_or_else(|| self.media.browser.directory.as_deref().unwrap_or(""))
            .to_string();
        let mut edit = TextEdit::new(
            old.as_deref()
                .and_then(|p| p.rsplit('/').next())
                .unwrap_or("")
                .to_owned(),
        );
        edit.focused = true;
        self.media.browser.naming = Some(Naming { old, parent, edit });
    }
    pub fn finish_folder(&mut self) {
        if let Some(n) = self.media.browser.naming.take() {
            self.change_folder(n.old.as_deref(), &n.parent, Some(n.edit.text.trim()));
        }
    }
    pub fn change_folder(&mut self, old: Option<&str>, parent: &str, name: Option<&str>) {
        if self.locked() {
            return;
        }
        match self.history.project().folders.change(old, parent, name) {
            Ok(f) => {
                self.edit("Organize folders", [Edit::SetFolders(f)]);
                self.in_folder(Some(parent.to_string()));
            }
            Err(e) => self.media.complain(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emotion_project::Media;

    #[test]
    fn switching_queries_and_selecting_ranges_on_a_thousand_items() {
        let mut doc = Document::new("Large");
        doc.assets = (0..1000)
            .map(|i| Asset {
                id: i.to_string(),
                name: format!("Sample {i:04}.png"),
                file: format!("{i}.png"),
                media: Media::Image {
                    width: 128,
                    height: 128,
                },
            })
            .collect();
        let mut b = Browser::default();
        let ids = b.ids(&doc, |_| false);
        assert_eq!(ids.len(), 1000);
        b.pick("998", false, false, &ids);
        b.pick("995", true, false, &ids);
        assert_eq!(b.selected.len(), 4);
        b.pick("997", false, true, &ids);
        assert!(!b.selected.contains("997"));
        b.query_mut().search = TextEdit::new("sample 000");
        b.query_mut().order = Order::Name;
        assert_eq!(b.ids(&doc, |_| false).first().unwrap(), "0");
        b.query_mut().usage = Usage::Missing;
        assert_eq!(b.ids(&doc, |id| id == "3"), ["3"]);
        b.source = Catalog;
        b.query_mut().search = TextEdit::new("heading");
        assert_eq!(b.ids(&doc, |_| false), ["clean", "slide"]);
        b.source = Project;
        assert_eq!(b.query().search.text, "sample 000");
    }
}
