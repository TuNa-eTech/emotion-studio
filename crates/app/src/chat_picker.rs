//! Caret-aware composer picker. Picking binds identities, not display names.
use crate::{
    abilities::{Ability, Context},
    importer::Then,
    local_tools::Op,
    pages::Page,
    request::{AgentTool, Attachment},
    studio::Studio,
    timeline::timecode,
    timeline_refs::Reference,
};
use rune::{Key, KeyEvent, Tx};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

mod sections;
pub use sections::Section;

#[derive(Clone)]
pub enum Action {
    Upload,
    Brand(emotion_library::brand::Pin),
    Dna(emotion_library::dna::Pin),
    Review(crate::review::Mode),
    CaptionStyle(i32),
    Voice(String),
    Here,
    Frame,
    Clips(Vec<String>),
    Track(String),
    Asset(String),
    Folder(String),
    Note(String),
    Project(String),
    Preset(String),
    Library,
    LibraryFile(String),
    Tool(Op),
    Ability(Ability),
    Workflow(usize),
    Page(usize),
    Command(&'static str),
}
#[derive(Clone)]
pub struct Row {
    pub title: String,
    pub detail: String,
    pub tag: &'static str,
    pub action: Action,
}
pub struct Menu {
    pub sign: char,
    pub start: usize,
    pub rows: Vec<Row>,
    pub tabs: &'static [&'static str],
    pub tab: usize,
    pub counts: [usize; Section::ALL.len()],
    pub tabs_available: [bool; Section::ALL.len()],
}
pub(crate) fn normalized(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c == 'đ' { 'd' } else { c })
        .collect()
}
fn rank(name: &str, query: &str) -> u8 {
    let name = name.trim_start_matches('/');
    if query.is_empty() || name == query {
        0
    } else if name.starts_with(query) {
        1
    } else if name.contains(query) {
        2
    } else {
        3
    }
}
fn token(s: &str, caret: usize) -> Option<(usize, char, &str)> {
    let prefix = s.get(..caret)?;
    let start = prefix.rfind(['@', '#', '/'])?;
    if prefix[..start]
        .chars()
        .next_back()
        .is_some_and(|c| !c.is_whitespace())
    {
        return None;
    }
    let sign = prefix[start..].chars().next()?;
    let q = &prefix[start + 1..];
    if sign == '/'
        && let Some(term) = q.strip_prefix("tools ")
        && term.len() <= 80
        && !term.contains(['/', '@', '#', '\n', '\r', '\t'])
    {
        return Some((start, sign, q));
    }
    if q.len() > 160
        || q.contains(['\r', '\n', '\t', '\\', '/', '@', '#', ':'])
        || q.ends_with(' ')
        || q.split_whitespace().count() > 5
    {
        return None;
    }
    if sign == '/' && (q.contains([' ', '.']) || s[caret..].starts_with('/')) {
        return None;
    }
    if sign == '#'
        && !q.is_empty()
        && (q.chars().all(|c| c.is_ascii_digit())
            || [3, 6, 8].contains(&q.len()) && q.chars().all(|c| c.is_ascii_hexdigit()))
    {
        return None;
    }
    Some((start, sign, q))
}
const COMMANDS: &[(&str, &str, &str)] = &[
    ("clear", "Start fresh · keep previous chats", "Chat"),
    ("fork", "Branch this chat · same timeline", "Chat"),
    ("compact", "Shorten context · keep history", "Chat"),
    ("copy", "Copy this conversation as text", "Chat"),
    (
        "brand",
        "Manage brand kits and chat about a draft",
        "Workflows",
    ),
    ("tools", "Choose a manual editing step", "Workflows"),
    ("review", "Check project and grab a frame", "Workflows"),
    ("voice-mix", "Lower music and fade in", "Workflows"),
    ("captions", "Paste SRT or WebVTT", "Workflows"),
    ("storyboard", "Create scenes from lines", "Workflows"),
    ("footage", "Inspect footage and compare frames", "Workflows"),
    (
        "podcast",
        "Check selected camera audio for sync",
        "Workflows",
    ),
    ("stop", "Cancel the active task", "Chat"),
    ("settings", "Chat, models and services", "Chat"),
    ("help", "Commands and shortcuts", "Chat"),
    (
        "save",
        "Save steps · first line names the workflow",
        "Workflows",
    ),
    ("workflows", "Manage project workflows", "Workflows"),
    ("import", "Import workflow JSON for review", "Workflows"),
];
/// Precompute normalized names once per document or Media Library change.
/// A Weak reference keeps identity stable without retaining an old timeline.
#[derive(Default)]
pub struct ReferenceIndex {
    doc: std::sync::Weak<emotion_project::Project>,
    library: u64,
    entries: Vec<(Section, String, Row)>,
}
impl ReferenceIndex {
    fn update(&mut self, s: &Studio) {
        let p = s.history.project();
        let revision = s.media.browser.index_revision;
        let doc = std::sync::Arc::downgrade(p);
        if self.doc.ptr_eq(&doc) && self.library == revision {
            return;
        }
        self.doc = doc;
        self.library = revision;
        self.entries.clear();
        let tc = |n| timecode(n, p.fps);
        let mut add = |title: &str, detail: &str, tag: &'static str, section, action| {
            let key = normalized(&format!("{title}\n{detail} {tag}"));
            self.entries.push((
                section,
                key,
                Row {
                    title: title.into(),
                    detail: detail.into(),
                    tag,
                    action,
                },
            ));
        };
        for a in &p.assets {
            add(
                &a.name,
                &format!("Project · {}", a.id),
                "File",
                Section::Media,
                Action::Asset(a.id.clone()),
            );
            if matches!(a.media, emotion_project::Media::Image { .. }) {
                add(
                    &a.name,
                    "Project image",
                    "Image",
                    Section::Scenes,
                    Action::Asset(a.id.clone()),
                );
            }
        }
        for c in &p.clips {
            let tr = p
                .tracks
                .iter()
                .find(|t| t.id == c.track)
                .map_or("", |t| t.name.as_str());
            add(
                &c.label,
                &format!("{tr} · {}–{} · {}", tc(c.start), tc(c.end()), c.id),
                "Clip",
                Section::Timeline,
                Action::Clips(vec![c.id.clone()]),
            );
            if matches!(c.content, emotion_project::Content::Text { .. }) {
                add(
                    &c.label,
                    &tc(c.start),
                    "Title",
                    Section::Scenes,
                    Action::Clips(vec![c.id.clone()]),
                );
            }
        }
        for (i, g) in p.groups.iter().enumerate() {
            let title = format!("Group {}", i + 1);
            add(
                &title,
                &g.join(", "),
                "Group",
                Section::Timeline,
                Action::Clips(g.clone()),
            );
            add(
                &title,
                &format!("{} layers", g.len()),
                "Scene",
                Section::Scenes,
                Action::Clips(g.clone()),
            );
        }
        for t in &p.tracks {
            add(
                &t.name,
                &format!("{} clips · {}", p.on_track(&t.id).count(), t.id),
                "Track",
                Section::Timeline,
                Action::Track(t.id.clone()),
            );
        }
        for path in &p.folders.paths {
            add(
                path,
                "All project files in this folder",
                "Folder",
                Section::Media,
                Action::Folder(path.clone()),
            );
        }
        add(
            "Browse Library",
            "Read local projects · choose a file to copy",
            "Open",
            Section::Media,
            Action::Library,
        );
        let present = p
            .assets
            .iter()
            .map(|a| a.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        let mut items = s.media.browser.index.items.iter().collect::<Vec<_>>();
        items.sort_by_key(|(_, i)| &i.asset.name);
        for (id, i) in items {
            if !present.contains(id.as_str()) {
                add(
                    &i.asset.name,
                    "Copy into this project and pin",
                    "Library",
                    Section::Media,
                    Action::LibraryFile(id.clone()),
                );
            }
        }
    }
}
fn matches_ability(ability: Ability, query: &str) -> bool {
    use std::sync::LazyLock;
    static INDEX: LazyLock<std::collections::HashMap<Ability, String>> = LazyLock::new(|| {
        Ability::ALL
            .iter()
            .map(|&a| {
                let s = a.spec();
                (
                    a,
                    normalized(&[s.name, s.description, s.keywords].join("\n")),
                )
            })
            .collect()
    });
    query.is_empty() || INDEX[&ability].contains(query)
}

impl Menu {
    fn simple(sign: char, start: usize, rows: Vec<Row>) -> Self {
        Self {
            sign,
            start,
            rows,
            tabs: &[],
            tab: 0,
            counts: [0; Section::ALL.len()],
            tabs_available: [false; Section::ALL.len()],
        }
    }
}

impl Studio {
    fn ability_menu(&self, start: usize, query: &str) -> Menu {
        let context = Context::capture(self, &self.chat.composer.text[..start]);
        let config = self.ai.data().map(|d| &d.config);
        let rows = context
            .ordered()
            .into_iter()
            .filter(|&a| matches_ability(a, query))
            .map(|a| {
                let spec = a.spec();
                let selected = self
                    .chat
                    .attachments
                    .contains(&Attachment::Tool(AgentTool::Ability(a)));
                let blocked = !selected
                    && self.chat.choice.agent == emotion_agent::Agent::Emotion
                    && matches!(
                        a,
                        Ability::CreateImage
                            | Ability::CreateVideo
                            | Ability::Music
                            | Ability::SoundEffects
                    )
                    && !self.offers_media();
                let hint = if blocked {
                    Some("Set up media generation in Settings first.".into())
                } else {
                    context.hint(a, config, &self.chat.choice.access)
                };
                Row {
                    title: spec.name.into(),
                    tag: if blocked {
                        "Unavailable"
                    } else if selected {
                        "Added"
                    } else {
                        ""
                    },
                    detail: hint.unwrap_or_else(|| spec.description.into()),
                    action: Action::Ability(a),
                }
            })
            .collect();
        Menu::simple('#', start, rows)
    }

    fn manual_menu(&self, start: usize, query: &str) -> Menu {
        let mut rows = Op::ALL
            .iter()
            .copied()
            .filter(|op| normalized(&format!("{} {}", op.label(), op.detail())).contains(query))
            .map(|op| Row {
                title: op.label().into(),
                detail: op.detail().into(),
                tag: self.tool_tag(op),
                action: Action::Tool(op),
            })
            .collect::<Vec<_>>();
        for (title, detail, id) in [
            (
                "Emotion Image Gen",
                "Create or edit an image",
                "emotion-image",
            ),
            (
                "Emotion Video Gen",
                "Create, edit or extend a video",
                "emotion-video",
            ),
        ] {
            if normalized(&format!("{title} {detail}")).contains(query) {
                rows.push(Row {
                    title: title.into(),
                    detail: detail.into(),
                    tag: "Credits",
                    action: Action::Command(id),
                });
            }
        }
        rows.sort_by_cached_key(|r| {
            (
                u8::from(!matches!(r.action, Action::Command(_))),
                rank(&normalized(&r.title), query),
            )
        });
        Menu::simple('/', start, rows)
    }

    pub fn picker(&self) -> Option<Menu> {
        let input = &self.chat.composer;
        if self.ai.managed.form.is_some()
            || self.ai.managed.reviewing.is_some()
            || self.dna_editor.reviewing
            || self.chat.asking.is_some()
            || !input.focused
            || (!self.chat.local.add_open && input.anchor != input.focus)
            || input.is_composing()
            || self.chat.local.review.is_some() && !self.chat.local.background
            || self.chat.local.workflows
            || self.chat.local.help
            || self.chat.local.outgoing.is_some()
        {
            return None;
        }
        if self.chat.local.add_open {
            return Some(self.references(input.focus, ""));
        }
        let (start, sign, q) = token(&input.text, input.focus)?;
        if self.chat.unlisted == Some(start) {
            return None;
        }
        let query = normalized(q);
        match sign {
            '@' => return Some(self.references(start, &query)),
            '#' => return Some(self.ability_menu(start, &query)),
            '/' => {
                if let Some(term) = query.strip_prefix("tools ") {
                    return Some(self.manual_menu(start, term));
                }
            }
            _ => return None,
        }
        let tabs = &["All", "Chat", "Workflows"];
        let tab = self.chat.local.filter.min(tabs.len() - 1);
        let mut rows = Vec::new();
        let mut add = |title: &str, detail: &str, tag: &'static str, group: &str, action| {
            if (tab != 0 && tabs[tab] != group)
                || (!query.is_empty() && !normalized(&format!("{title} {detail}")).contains(&query))
            {
                return;
            }
            rows.push(Row {
                title: title.into(),
                detail: detail.into(),
                tag,
                action,
            });
        };
        for (i, w) in self
            .chat
            .chats
            .workflows
            .iter()
            .enumerate()
            .filter(|(_, w)| w.enabled)
        {
            add(
                &format!("/{}", w.name),
                &w.description,
                "Project",
                "Workflows",
                Action::Workflow(i),
            );
        }
        for &(command, detail, group) in COMMANDS {
            add(
                &format!("/{command}"),
                detail,
                "",
                group,
                Action::Command(command),
            )
        }
        if !query.is_empty() {
            rows.sort_by_cached_key(|r| rank(&normalized(&r.title), &query));
        }
        Some(Menu {
            sign,
            start,
            rows,
            tabs,
            tab,
            counts: [0; Section::ALL.len()],
            tabs_available: [false; Section::ALL.len()],
        })
    }

    fn tool_tag(&self, op: Op) -> &'static str {
        if self.chat.chats.now().steps.iter().any(|s| s.op == op) {
            "Added"
        } else if self.chat.choice.access.setup(op).is_some() {
            "Set up"
        } else {
            match op.group() {
                "Service" => "Key",
                "Model" => "Model",
                _ => "Local",
            }
        }
    }
    pub fn insert_trigger(&mut self, sign: char, tx: &mut Tx) {
        self.chat.local.add_open = false;
        self.chat.local.section = None;
        let current = self.picker().map(|q| q.start);
        let input = &mut self.chat.composer;
        if let Some(start) = current {
            input.anchor = start
        }
        let needs_space = input
            .text
            .get(..input.focus.min(input.anchor))
            .and_then(|x| x.chars().next_back())
            .is_some_and(|c| !c.is_whitespace());
        input.insert_user(&format!("{}{sign}", if needs_space { " " } else { "" }));
        input.focused = true;
        self.chat.marked = 0;
        self.chat.local.page = 0;
        self.chat.local.filter = 0;
        self.chat.unlisted = None;
        tx.focus("composer", false);
    }
    pub fn picker_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if self.chat.composer.is_composing() {
            return false;
        }
        if !matches!(event.key, Key::Down | Key::Up | Key::Tab | Key::Enter) {
            self.chat.local.page = 0;
        }
        if matches!(
            event.key,
            Key::Text(_) | Key::Backspace | Key::Delete | Key::Left | Key::Right
        ) {
            self.chat.local.add_open = false;
            self.chat.local.section = None;
            self.chat.marked = 0;
        }
        if let Key::Text(t) = &event.key {
            if t == "@" {
                self.chat.local.voices.load(self.chat.waker())
            }
            if ["@", "#", "/"].contains(&t.as_str()) {
                self.chat.unlisted = None;
                self.chat.local.page = 0;
                self.chat.local.filter = 0;
            }
            self.chat.marked = 0;
            tx.scroll_to("chat-options", 0., 0.);
            return false;
        }
        if event.mods.alt || (event.mods.shift && event.key != Key::Tab) {
            return false;
        }
        let Some(m) = self.picker() else { return false };
        if event.key == Key::Tab && m.sign == '@' {
            self.select_section(m.next_section(event.mods.shift), tx);
            return true;
        }
        if event.mods.shift {
            return false;
        }
        let n = m.rows.len();
        let k = self.chat.marked.min(n.saturating_sub(1));
        match event.key {
            Key::Escape => self.dismiss_picker(m.start, tx),
            Key::Down | Key::Up if n > 0 => {
                self.chat.marked = if event.key == Key::Up {
                    (k + n - 1) % n
                } else {
                    (k + 1) % n
                };
                tx.scroll_into_view(format!("suggestion-{}", self.chat.marked));
            }
            Key::Enter | Key::Tab if n > 0 => self.pick_row(m.start, m.rows[k].clone(), tx),
            Key::Enter => self.dismiss_picker(m.start, tx),
            _ => return false,
        }
        true
    }
    pub fn pick_row(&mut self, start: usize, row: Row, tx: &mut Tx) {
        if row.tag == "Unavailable" {
            return;
        }
        if let Action::Page(page) = row.action {
            self.chat.local.page = page;
            self.chat.marked = 0;
            tx.focus("composer", false);
            tx.scroll_to("chat-options", 0., 0.);
            return;
        }
        let input = &mut self.chat.composer;
        if !input.text.is_char_boundary(start) || start > input.focus {
            return;
        }
        if let Action::Command(c) = row.action
            && matches!(c, "clear" | "fork" | "compact")
            && (!input.text[..start].trim().is_empty()
                || !input.text[input.focus..].trim().is_empty())
        {
            self.chat.unlisted = Some(start);
            return self.local_error("Use chat commands on their own.");
        }
        if !self.chat.local.add_open {
            input.anchor = start;
            input.insert_user("");
            self.chat.unlisted = None;
        }
        self.chat.local.add_open = false;
        self.chat.local.section = None;
        self.chat.marked = 0;
        self.chat.local.page = 0;
        self.chat.local.filter = 0;
        self.chat.local.notice = None;
        self.chat.local.help = false;
        tx.focus("composer", false);
        let p = self.history.project();
        let pin = match row.action {
            Action::Page(_) => return,
            Action::Brand(pin) => {
                self.brand_use(pin, false);
                return;
            }
            Action::Dna(pin) => {
                self.choose_dna(pin);
                tx.focus("dna-context", false);
                return;
            }
            Action::Upload => {
                self.choose_media(Then::Mention, tx);
                return;
            }
            Action::Review(mode) => {
                tx.blur();
                self.choose_tool(mode);
                return;
            }
            Action::CaptionStyle(style) if self.chat.chats.now().steps.is_empty() => {
                self.chat
                    .attachments
                    .retain(|a| !matches!(a, Attachment::CaptionStyle(_)));
                Attachment::CaptionStyle(style)
            }
            Action::Voice(voice) if self.chat.chats.now().steps.is_empty() => {
                self.chat
                    .attachments
                    .retain(|a| !matches!(a, Attachment::LocalVoice(_)));
                Attachment::LocalVoice(voice)
            }
            Action::CaptionStyle(style) => {
                self.configure_step(Op::Captions, |step| step.value = style);
                return;
            }
            Action::Voice(voice) => {
                self.configure_step(Op::Speak, |step| step.voice = Some(voice));
                return;
            }
            Action::Here => Attachment::Timeline(Box::new(self.timeline_reference())),
            Action::Frame | Action::Clips(_) => {
                let selection = if let Action::Clips(ids) = row.action {
                    ids.into_iter().collect()
                } else {
                    Default::default()
                };
                let mut reference = Reference::capture(
                    &self.projects.open,
                    p,
                    &selection,
                    None,
                    self.timeline.playhead(),
                );
                // Choosing the current Preview frame explicitly selects the composite.
                reference.preview = selection.is_empty();
                Attachment::Timeline(Box::new(reference))
            }
            Action::Track(id) => Attachment::Track {
                id,
                name: row.title,
            },
            Action::Project(id) => Attachment::Project {
                id,
                name: row.title,
            },
            Action::Asset(id) => Attachment::Asset {
                id,
                name: row.title,
            },
            Action::Note(id) => {
                if let Some(m) = self
                    .chat
                    .chats
                    .now()
                    .marks
                    .iter()
                    .find(|m| m.id == id)
                    .cloned()
                {
                    self.add_mark(m)
                }
                return;
            }
            Action::Preset(id) => {
                let Some(v) = self.media.browser.variant(&id) else {
                    return;
                };
                Attachment::Preset {
                    id: v.key(),
                    name: v.name(),
                    layers: v.clips(p.size, p.fps),
                    background: v.background(),
                }
            }
            Action::Folder(path) => {
                let ids = p
                    .folders
                    .members
                    .iter()
                    .filter(|(_, v)| **v == path)
                    .map(|(id, _)| id.clone())
                    .collect::<Vec<_>>();
                if ids.is_empty() {
                    return self.local_error("This folder is empty");
                }
                self.attach_assets(&ids);
                return;
            }
            Action::Library => {
                self.media
                    .browser
                    .switch(crate::browser::MediaSource::Library, tx);
                self.set_open(crate::layout::Panel::Media, true);
                self.chat.local.add_open = true;
                self.select_section(Section::Media, tx);
                return;
            }
            Action::LibraryFile(id) => {
                self.media
                    .browser
                    .switch(crate::browser::MediaSource::Library, tx);
                self.use_media(vec![id], Then::Mention);
                return;
            }
            Action::Ability(a) => {
                let pin = Attachment::Tool(AgentTool::Ability(a));
                if let Some(index) = self.chat.attachments.iter().position(|a| a == &pin) {
                    self.chat.attachments.remove(index);
                } else if self.chat.chats.now().steps.is_empty() {
                    self.attach(pin);
                } else {
                    return self
                        .local_error("Finish or clear the manual steps before asking the agent.");
                }
                self.save_chats();
                tx.scroll_to_bottom("attachments");
                return;
            }
            Action::Tool(op) => {
                self.add_step(op, true);
                tx.scroll_to_bottom("tool-stack");
                return;
            }
            Action::Workflow(i) => {
                self.load_workflow(i);
                return;
            }
            Action::Command(c) => {
                if matches!(c, "emotion-video" | "emotion-image") {
                    return self.open_generation(c == "emotion-video", tx);
                }
                if c == "tools" {
                    self.insert_trigger('/', tx);
                    self.chat.composer.insert_user("tools ");
                    tx.scroll_to("chat-options", 0., 0.);
                    return;
                }
                if c == "copy" {
                    self.copy_chat(tx);
                    return;
                }
                if c == "import" {
                    self.import_text(false, tx);
                    return;
                }
                self.run_command(c);
                return;
            }
        };
        self.attach(pin);
        self.save_chats();
        tx.scroll_to_bottom("attachments");
    }
    pub fn run_command(&mut self, name: &str) {
        if matches!(name, "fork" | "compact" | "clear")
            && (self.chat.is_working() || self.chat.local.job.is_some())
        {
            return self.local_error("Stop the current job first.");
        }
        match name {
            "brand" => {
                self.go(Page::BrandKits);
                self.refresh_brand_project();
            }
            "save" => self.save_workflow(),
            "workflows" => self.chat.local.workflows = true,
            "clear" => self.new_chat(),
            "fork" => {
                self.give_back_queue();
                self.save_review_draft();
                self.chat.chats.fork();
                self.load_review_draft();
                self.chat.fold();
                self.local_error("Branched · both chats edit the same timeline.");
            }
            "compact" => {
                self.chat.chats.now_mut().compact();
                self.chat.local.show_originals = false;
                self.local_error("Shorter context · original messages kept.");
            }
            "settings" => {
                self.go(Page::Settings);
                self.settings.focus = Some("composer".into())
            }
            "help" => self.chat.local.help = true,
            "stop" => {
                if self.chat.local.job.is_some() {
                    self.stop_local()
                } else if self.chat.is_working() {
                    self.stop_agent()
                } else {
                    self.local_error("Nothing is running.")
                }
            }
            _ => {
                use Op::*;
                let ops: &[Op] = match name {
                    "review" => &[Check, Still],
                    "voice-mix" => &[Music, FadeIn],
                    "captions" => &[Captions],
                    "storyboard" => &[Board],
                    "footage" => &[Inspect, Compare],
                    "podcast" => &[Sync],
                    _ => &[],
                };
                for &op in ops {
                    self.add_step(op, false)
                }
            }
        }
        self.save_chats()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn title_matches_beat_hits_in_track_details() {
        assert!(rank("music", "music") < rank("background 01", "music"));
        assert!(rank("doi thong", "doi thong") < rank("doi thong.mp4", "doi thong"));
        assert_eq!(rank("/fork", "fork"), 0);
    }
    #[test]
    fn ability_queries_are_bilingual_and_independent_of_manual_steps() {
        use Ability::*;
        for (input, want) in [
            ("#voice", Voiceover),
            ("#ĐỌC", Voiceover),
            ("#nhạc", Music),
            ("#sfx", SoundEffects),
            ("#phụ đề", Captions),
            ("#xoa nen", RemoveBackground),
            ("#khử ồn", CleanAudio),
            ("#kịch bản", Storyboard),
            ("#multicam", Multicam),
            ("#ảnh bìa", Cover),
            ("#thumbnail", Cover),
            ("#tiêu đề", SocialPost),
            ("#bai dang", SocialPost),
            ("#khuôn", VideoTemplate),
            ("#mẫu", VideoTemplate),
            ("#series", VideoTemplate),
            ("#hang tuan", VideoTemplate),
        ] {
            let (_, sign, q) = token(input, input.len()).unwrap();
            assert_eq!(sign, '#');
            let matches: Vec<_> = Ability::ALL
                .iter()
                .copied()
                .filter(|a| matches_ability(*a, &normalized(q)))
                .collect();
            assert_eq!(matches, [want], "{input}");
        }
        for hidden in ["export", "split", "trim", "gain", "gemini", "elevenlabs"] {
            assert!(!Ability::ALL.iter().any(|a| matches_ability(*a, hidden)));
        }
        for s in ["/tools ", "/tools split", "/tools clean sound"] {
            assert_eq!(token(s, s.len()), Some((0, '/', &s[1..])));
        }
    }

    #[test]
    fn boundaries_and_vietnamese() {
        for s in [
            "x@y.com",
            "a/b",
            "https://foo",
            " #123",
            " #AABBCC",
            " /Users/take",
            "x \\#fff",
        ] {
            assert!(token(s, s.len()).is_none(), "{s}")
        }
        let s = "🎥 trước @Đồi thông sau";
        let i = s.find(" sau").unwrap();
        let (at, sign, q) = token(s, i).unwrap();
        assert_eq!(
            (&s[at..i], sign, normalized(q)),
            ("@Đồi thông", '@', "doi thong".into())
        );
        assert!(token(s, 1).is_none());
    }
}
