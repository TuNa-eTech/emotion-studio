use super::{Action, Menu, Row, normalized, rank};
use crate::{
    local_tools::{CAPTION_STYLES, Op},
    review::Mode,
    studio::Studio,
    timeline::timecode,
};
use rune::Tx;
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Media,
    Scenes,
    Inspirations,
    Captions,
    Voices,
    Projects,
    Timeline,
    Preview,
    Notes,
    Dna,
    Brands,
}
use Section::*;
impl Section {
    pub const ALL: [Self; 11] = [
        Media,
        Scenes,
        Inspirations,
        Captions,
        Voices,
        Projects,
        Timeline,
        Preview,
        Notes,
        Dna,
        Brands,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Media => "Media",
            Scenes => "Scenes",
            Brands => "Brand kits",
            Inspirations => "Inspirations",
            Captions => "Captions",
            Voices => "Voices",
            Projects => "Projects",
            Timeline => "Timeline",
            Preview => "Preview",
            Notes => "Notes",
            Dna => "Creative DNA",
        }
    }
}

impl Menu {
    pub fn next_section(&self, backwards: bool) -> Section {
        let n = Section::ALL.len();
        let section = (1..=n)
            .map(|step| (self.tab + if backwards { n - step } else { step }) % n)
            .find(|&i| self.tabs_available[i])
            .unwrap_or(self.tab);
        Section::ALL[section]
    }
}

const PAGE: usize = 80;
#[derive(Default)]
struct Results<'a> {
    hits: Vec<(Section, u8, Cow<'a, Row>)>,
    counts: [usize; Section::ALL.len()],
    displayed: [usize; Section::ALL.len()],
}
impl<'a> Results<'a> {
    fn push(&mut self, section: Section, key: &str, row: Cow<'a, Row>, query: &str) {
        if !query.is_empty() && !key.contains(query) {
            return;
        }
        let title = key.split_once('\n').map_or(key, |v| v.0);
        if !matches!(row.action, Action::Upload | Action::Library) {
            self.displayed[section as usize] += 1;
        }
        self.hits.push((section, rank(title, query), row));
        self.counts[section as usize] += 1;
    }
    fn menu(self, start: usize, requested: Option<Section>, page: usize) -> Menu {
        let best = self
            .hits
            .iter()
            .min_by_key(|(_, score, _)| *score)
            .map(|v| v.0);
        let section = requested.or(best).unwrap_or(Media);
        let tab = section as usize;
        let total = self.counts[tab];
        let page = page.min(total.saturating_sub(1) / PAGE);
        let mut rows = Vec::new();
        let link = |title: &str, index| Row {
            title: title.into(),
            tag: "",
            detail: format!("Page {} of {}", index + 1, total.div_ceil(PAGE)),
            action: Action::Page(index),
        };
        if page > 0 {
            rows.push(link("Previous page", page - 1));
        }
        // Keep the original order within each rank and clone only the visible page.
        rows.extend(
            (0..=3)
                .flat_map(|score| {
                    self.hits.iter().filter_map(move |(group, r, v)| {
                        (*group == section && *r == score).then_some(v)
                    })
                })
                .skip(page * PAGE)
                .take(PAGE)
                .map(|v| v.as_ref().clone()),
        );
        if (page + 1) * PAGE < total {
            rows.push(link("Next page", page + 1));
        }
        Menu {
            start,
            sign: '@',
            tab,
            rows,
            counts: self.displayed,
            tabs_available: self.counts.map(|c| c != 0),
            tabs: &[],
        }
    }
}
impl Studio {
    pub fn toggle_references(&mut self, tx: &mut Tx) {
        if let Some(m) = self.picker().filter(|m| m.sign == '@') {
            self.dismiss_picker(m.start, tx);
            return;
        }
        // Opening from + does not reactivate a typed mention dismissed with Esc.
        self.chat.local.add_open = true;
        self.select_section(Media, tx);
    }
    pub fn dismiss_picker(&mut self, start: usize, tx: &mut Tx) {
        if !self.chat.local.add_open {
            self.chat.unlisted = Some(start);
        }
        self.chat.local.add_open = false;
        self.chat.local.section = None;
        self.chat.local.page = 0;
        self.chat.marked = 0;
        tx.focus("composer", false);
    }
    pub fn select_section(&mut self, section: Section, tx: &mut Tx) {
        self.chat.local.section = Some(section);
        self.chat.local.page = 0;
        self.chat.marked = 0;
        tx.scroll_to("chat-options", 0., 0.);
        tx.scroll_into_view(format!("ref-section-{}", section as usize));
        tx.focus("composer", false);
    }
    pub(super) fn references(&self, start: usize, query: &str) -> Menu {
        let p = self.history.project();
        let mut index = self.chat.local.references.borrow_mut();
        index.update(self);
        let mut list = Results::default();
        let mut add = |section, title: &str, detail: &str, tag, action| {
            let key = normalized(&format!("{title}\n{detail} {tag}"));
            list.push(
                section,
                &key,
                Cow::Owned(Row {
                    title: title.into(),
                    detail: detail.into(),
                    tag,
                    action,
                }),
                query,
            )
        };
        if query.is_empty() {
            if self.chat.local.add_open {
                add(
                    Media,
                    "Tools",
                    "Manual editing and generation",
                    "",
                    Action::Command("tools"),
                );
            }
            add(
                Media,
                "Upload files",
                "Import video, images or audio",
                "",
                Action::Upload,
            );
        }
        if !self.timeline.selected.is_empty() || self.timeline.region.is_some() {
            add(
                Timeline,
                if self.timeline.region.is_some() {
                    "In / Out"
                } else {
                    "Selection"
                },
                &self.timeline_reference().label,
                "Pin",
                Action::Here,
            );
        }
        let tc = |n| timecode(n, p.fps);
        add(
            Preview,
            "Current frame",
            &tc(self.timeline.playhead()),
            "Pin",
            Action::Frame,
        );
        add(
            Preview,
            "Comment",
            "Click the preview to leave a note",
            "C",
            Action::Review(Mode::Comment),
        );
        add(
            Preview,
            "Draw",
            "Mark up the preview",
            "D",
            Action::Review(Mode::Draw),
        );
        for m in &self.chat.chats.now().marks {
            add(
                Notes,
                &format!("Note {} · {}", m.number, m.text),
                &tc(m.frame),
                if m.resolved { "Done" } else { "Note" },
                Action::Note(m.id.clone()),
            );
        }
        for preset in crate::catalog::presets() {
            add(
                Inspirations,
                preset.title,
                preset.group,
                "Preset",
                Action::Preset(preset.id.into()),
            );
        }
        for kit in &self.brand.published {
            add(
                Brands,
                &kit.name,
                &format!("Brand kit · v{} · {}", kit.revision, kit.tags),
                "Review",
                Action::Brand(kit.pin()),
            );
        }
        for dna in self
            .dna
            .published
            .iter()
            .filter(|d| d.revision > 0 && !d.archived)
        {
            add(
                Dna,
                &dna.name,
                &format!(
                    "Creative DNA · v{} · {} {}",
                    dna.revision,
                    dna.language,
                    dna.tags.join(" ")
                ),
                "Style",
                Action::Dna(emotion_library::dna::Pin {
                    id: dna.id.clone(),
                    revision: dna.revision,
                }),
            );
        }
        for e in &self.projects.entries {
            if e.id != self.projects.open
                && let Some(title) = &e.title
            {
                add(
                    Projects,
                    title,
                    "Read-only project metadata",
                    "Project",
                    Action::Project(e.id.clone()),
                );
            }
        }
        for (i, style) in CAPTION_STYLES.iter().enumerate() {
            add(
                Captions,
                style.name,
                "SRT / VTT subtitle style",
                if self
                    .chat
                    .attachments
                    .contains(&crate::request::Attachment::CaptionStyle(i as i32))
                {
                    "Added"
                } else {
                    "Local"
                },
                Action::CaptionStyle(i as i32),
            );
        }
        if let Some(data) = self.ai.data() {
            let mut seen = std::collections::BTreeSet::new();
            for (account, _) in data.config.offers(emotion_ai_core::Task::Speech) {
                if !seen.insert(&account.id) {
                    continue;
                }
                for (id, name) in &account.catalog.voices {
                    let selected = self.chat.attachments.iter().any(|a| {
                        matches!(a,
                        crate::request::Attachment::Voice {connection, id: voice, ..}
                        if connection == &account.id && voice == id)
                    });
                    add(
                        Voices,
                        name,
                        &account.label,
                        if selected { "Added" } else { "Voice" },
                        Action::Voice(account.id.clone(), id.clone()),
                    );
                }
            }
        }
        for (group, key, row) in &index.entries {
            list.push(*group, key, Cow::Borrowed(row), query);
        }
        let local = &self.chat.local;
        let requested = local.section.or(query.is_empty().then_some(Media));
        let mut menu = list.menu(start, requested, local.page);
        for item in &mut menu.rows {
            if let Action::Asset(id) = &item.action
                && self.media.is_missing(id)
            {
                item.tag = "Missing";
            }
        }
        menu
    }
    pub(super) fn configure_step(
        &mut self,
        op: Op,
        configure: impl FnOnce(&mut crate::local_tools::Step),
    ) {
        let steps = &mut self.chat.chats.now_mut().steps;
        if let Some(step) = steps.iter_mut().find(|step| step.op == op) {
            configure(step);
        } else if steps.len() < 32 {
            let mut step = crate::local_tools::Step::new(op);
            configure(&mut step);
            steps.push(step);
        } else {
            return self.local_error("Remove a step before adding another.");
        }
        self.chat.local.expanded_tools = false;
        self.save_chats();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(title: &str) -> Row {
        Row {
            title: title.into(),
            detail: String::new(),
            tag: "",
            action: Action::Asset(title.into()),
        }
    }

    #[test]
    fn strongest_match_opens_its_group_and_tab_skips_empty_results() {
        let mut list = Results::default();
        list.push(Media, "voiceover", Cow::Owned(sample("Voiceover")), "voice");
        list.push(Timeline, "voice", Cow::Owned(sample("Voice")), "voice");
        list.push(
            Scenes,
            "background",
            Cow::Owned(sample("Background")),
            "voice",
        );
        let m = list.menu(11, None, 0);
        assert_eq!(m.start, 11);
        assert_eq!(m.tab, Timeline as usize);
        assert_eq!(m.rows[0].title, "Voice");
        assert_eq!(m.next_section(false), Media);
        assert_eq!(m.next_section(true), Media);
    }

    #[test]
    fn reference_pages_keep_the_total_and_stable_order() {
        for page in 0..2 {
            let mut list = Results::default();
            for i in 0..=PAGE {
                list.push(Media, "file", Cow::Owned(sample(&i.to_string())), "");
            }
            let m = list.menu(0, Some(Media), page);
            assert_eq!(m.counts[Media as usize], PAGE + 1);
            if page == 0 {
                assert_eq!(m.rows[PAGE - 1].title, (PAGE - 1).to_string());
                assert!(matches!(m.rows[PAGE].action, Action::Page(1)));
            } else {
                assert!(matches!(m.rows[0].action, Action::Page(0)));
                assert_eq!(m.rows[1].title, PAGE.to_string());
            }
        }
    }
}
