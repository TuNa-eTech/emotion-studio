//! Navigation and searchable metadata. Never index a user's values.
pub mod storage;
use crate::{local_tools::Op, pages::Page, studio::Studio};
use rune::{Key, KeyEvent, TextEdit, Tx};
use serde::{Deserialize, Serialize};
use std::{cell::Cell, collections::BTreeMap, rc::Rc};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Section {
    #[default]
    General,
    Billing,
    Editing,
    Export,
    Storage,
    Shortcuts,
    Agents,
    Models,
    #[serde(alias = "Providers")]
    Voice,
    About,
}
use Section::*;
impl Section {
    pub const ALL: [Self; 10] = [
        General, Billing, Editing, Export, Storage, Shortcuts, Agents, Models, Voice, About,
    ];
    pub fn title(self) -> &'static str {
        match self {
            General => "General",
            Billing => "Plans & credits",
            Editing => "Editing",
            Export => "Export",
            Storage => "Storage",
            Shortcuts => "Shortcuts",
            Agents => "Chat agents",
            Models => "Local models",
            Voice => "Voice & Audio",
            About => "About",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            General => "Personalize the workspace on this device.",
            Billing if crate::account::polar_sandbox() => {
                "Polar Sandbox is active. Use a test card only."
            }
            Billing => "Manage your plan and the credits you use for Emotion AI.",
            Editing => "Adjust the preview and timeline across projects.",
            Export => "Choose starting values for your next export.",
            Storage => "Manage project locations and temporary files.",
            Shortcuts => "Search by action or key combination.",
            Agents => "Choose when AI can start work on this project.",
            Models if cfg!(target_os = "macos") => {
                "Run captions, edit suggestions and image cutouts on this device."
            }
            Models => "Offline model tools currently require macOS.",
            Voice => "Use Emotion credits or your own API key to create audio in Chat.",
            #[cfg(target_os = "macos")]
            About => "Emotion Studio for macOS",
            #[cfg(target_os = "linux")]
            About => "Emotion Studio for Linux",
            #[cfg(windows)]
            About => "Emotion Studio for Windows",
        }
    }
    pub fn scope(self) -> String {
        format!("settings-{self:?}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item(pub Section, pub &'static str, pub &'static str);
pub const ITEMS: &[Item] = &[
    Item(
        General,
        "Account",
        "sign in out login logout email dang nhap dang xuat tai khoan",
    ),
    Item(
        Billing,
        "Plans & credits",
        "billing buy credits upgrade pro subscription top up payment pricing history wallet mua goi nap credit thanh toan",
    ),
    Item(
        General,
        "Appearance",
        "theme dark light system giao dien sang toi",
    ),
    Item(General, "Panel layout", "reset workspace bo cuc"),
    Item(
        Editing,
        "Preview quality",
        "detail full half quarter proxy xem truoc",
    ),
    Item(Editing, "Grid", "luoi"),
    Item(Editing, "Safe area", "tiktok reels shorts vung an toan"),
    Item(
        Editing,
        "Track height",
        "density compact standard tall chieu cao",
    ),
    Item(Editing, "Snapping", "magnet bat dinh"),
    Item(Editing, "Ripple editing", "delete trim don clip"),
    Item(
        Export,
        "Resolution",
        "480p 720p 1080p 2k 1440p 2160p 4k do phan giai",
    ),
    Item(Export, "Quality", "bitrate draft balanced high chat luong"),
    Item(Export, "Save to", "output folder thu muc luu xuat video"),
    Item(Storage, "Projects folder", "finder library du an thu muc"),
    Item(Storage, "Temporary files", "scratch folder tam"),
    Item(
        Storage,
        "Disk usage",
        "cache cleanup clear proxies dung luong don dep",
    ),
    Item(
        Agents,
        "Always allow",
        "trust this project allow once approval permissions edits automatic revoke tin cay quyen luon cho phep tu dong chinh sua",
    ),
    Item(Agents, "Claude", "anthropic cli"),
    Item(Agents, "Codex", "openai cli"),
    Item(Agents, "Antigravity", "google cli"),
    Item(
        Models,
        "Whisper",
        "captions speech to text phu de transcribe bin",
    ),
    Item(Models, "Language", "qwen gguf plan an edit goi y dung"),
    Item(Models, "Cutout", "u2net onnx background removal tach nen"),
    Item(Models, "Media runtime", "python ffmpeg"),
    Item(Models, "Language runtime", "llama"),
    Item(
        Voice,
        "Voice source",
        "emotion credits personal narration giong doc",
    ),
    Item(
        Voice,
        "ElevenLabs",
        "voice id api key tts khoa dich vu giong noi",
    ),
    Item(
        Voice,
        "Models and voices",
        "elevenlabs model chon giong doc",
    ),
    Item(Voice, "Voice preview", "elevenlabs nghe thu test voice"),
    Item(Voice, "Local key storage", "remove key keychain xoa khoa"),
    Item(
        Voice,
        "Google Gemini",
        "gemini tts accounts budget connections api key",
    ),
    Item(
        Voice,
        "Usage",
        "tracking requests tokens credits quota traffic statistics thong ke luu luong",
    ),
    Item(
        Voice,
        "Agent defaults",
        "model voice character alias default audio",
    ),
    Item(About, "Version", "build phien ban"),
    Item(
        About,
        "Software updates",
        "check for updates install new version release notes cap nhat phien ban moi",
    ),
    Item(
        About,
        "Automatic downloads",
        "automatic updates background daily tu dong tai ve",
    ),
    Item(About, "Licenses", "open source giay phep"),
];
pub const KEYS: &[(&str, &str, &str)] = &[
    ("Workspace", "Find a project or run a command", "⌘K"),
    ("Workspace", "New project", "⌘N"),
    ("Workspace", "Import projects from a folder", "⌘O"),
    ("Workspace", "Settings", "⌘,"),
    ("Workspace", "Open or collapse the sidebar", "⇧⌘S"),
    ("Workspace", "Undo, redo", "⌘Z, ⇧⌘Z"),
    ("Preview", "Play or pause", "Space"),
    ("Preview", "Play backward, pause, play forward", "J K L"),
    ("Preview", "Back or forward one frame", "← →"),
    ("Preview", "Back or forward ten frames", "⇧← ⇧→"),
    ("Preview", "Start and end of the loop", "I O"),
    ("Timeline", "Split at playhead", "S"),
    ("Timeline", "Select tool, split tool", "V B"),
    ("Timeline", "Snapping", "N"),
    ("Timeline", "Zoom to selection", "Z"),
    ("Preview", "Full screen", "F"),
    ("Timeline", "Select all", "⌘A"),
    ("Timeline", "Duplicate", "⌘D"),
    ("Timeline", "Delete", "⌫"),
    ("Timeline", "Drag without snapping", "Hold ⌥"),
    ("Preview", "Keep a shape's proportions", "Hold ⇧"),
    ("Chat", "Ask the agent about the selection", "A"),
    ("Chat", "Mention a clip in the chat", "@"),
    ("Media", "Open or close selected media", "Space"),
    ("Media", "Browse media", "← →"),
    ("Chat", "Pick a tool", "#"),
    ("Chat", "Run a command", "/"),
    ("Chat", "New line", "⇧ Return"),
    ("Settings", "Search settings", "⌘F"),
    ("Settings", "Clear search or go back", "Esc"),
];

fn normalize(s: &str) -> String {
    s.to_lowercase()
        .nfd()
        .filter(|&c| !is_combining_mark(c))
        .collect::<String>()
        .replace('đ', "d")
        .replace("cmd", "⌘")
        .replace("command+", "⌘")
        .replace("⌘+", "⌘")
}
pub fn results(query: &str) -> Vec<Item> {
    let q = normalize(query);
    let mut rows: Vec<_> = ITEMS
        .iter()
        .copied()
        .chain(
            KEYS.iter()
                .map(|&(_, name, key)| Item(Shortcuts, name, key)),
        )
        .filter_map(|item| {
            let label = normalize(item.1);
            let aliases = normalize(item.2);
            let group = if item.0 == Shortcuts {
                KEYS.iter()
                    .find(|row| row.1 == item.1)
                    .map_or("", |row| row.0)
            } else {
                ""
            };
            let words = normalize(&format!("{} {group} {} {}", item.0.title(), label, item.2));
            q.split_whitespace().all(|t| words.contains(t)).then_some((
                (
                    !aliases.eq(q.trim()),
                    !label.starts_with(q.trim()),
                    !label.contains(q.trim()),
                    !aliases.contains(q.trim()),
                ),
                item,
            ))
        })
        .collect();
    rows.sort_by_key(|r| r.0);
    rows.into_iter().map(|r| r.1).collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    Layout,
    RemoveKey,
    #[cfg(target_os = "macos")]
    MoveKey,
    Speech,
    Forget(usize),
    Cache,
    Licenses,
}

#[derive(Default)]
pub struct Settings {
    pub section: Section,
    pub from: Page,
    pub focus: Option<String>,
    pub restore_scroll: bool,
    pub after_dialog: Option<String>,
    pub search: TextEdit,
    pub model_picker: rune_kit::SelectState,
    pub voice_picker: rune_kit::ComboboxState,
    pub agent_setup: Option<emotion_agent::Agent>,
    pub last_query: String,
    pub marked: usize,
    pub target: Option<&'static str>,
    pub confirm: Option<Confirm>,
    pub offsets: [Rc<Cell<f32>>; Section::ALL.len()],
    pub failed: BTreeMap<String, serde_json::Value>,
    pub folder_error: Option<String>,
    pub model_errors: [Option<String>; 3],
    pub disk: storage::Disk,
}
impl Settings {
    /// Only a verified project without a choice defaults to direct sends. Keep
    /// an unsaved opt-out in effect even if a later write reloads preferences.
    pub fn always_allow(&self, prefs: &rune::prefs::Prefs, key: Option<&str>) -> bool {
        let Some(key) = key else { return false };
        if let Some(value) = self.failed.get(key) {
            return value.as_bool() == Some(true);
        }
        !prefs.contains(key) || prefs.get::<bool>(key) == Some(true)
    }

    pub fn save<T: serde::Serialize + ?Sized>(
        &mut self,
        prefs: &mut rune::prefs::Prefs,
        key: &str,
        value: &T,
    ) {
        if let Err(error) = prefs.set(key, value) {
            tracing::warn!(%error,key,"setting not saved");
            if let Ok(json) = serde_json::to_value(value) {
                self.failed.insert(key.into(), json);
            }
        } else {
            self.failed.remove(key);
        }
    }
    pub fn retry(&mut self, prefs: &mut rune::prefs::Prefs) {
        for (key, value) in std::mem::take(&mut self.failed) {
            self.save(prefs, &key, &value);
        }
    }
}
impl Studio {
    pub fn poll_settings(&mut self, tx: &mut Tx) {
        if self.pages.now != Page::Settings {
            return;
        }
        if let Some(trigger) = self.settings.after_dialog.take() {
            tx.focus(trigger, false);
        }
        if std::mem::take(&mut self.settings.restore_scroll) {
            let section = self.settings.section;
            tx.scroll_to_y(
                section.scope(),
                self.settings.offsets[section as usize].get(),
            );
            self.refresh_section(section);
        }
        // Rune can request a mutable TextEdit on blur too. Only reset navigation
        // when the query itself changed.
        if self.settings.last_query != self.settings.search.text {
            self.settings
                .last_query
                .clone_from(&self.settings.search.text);
            self.wipe_secret();
            self.settings.marked = 0;
            self.settings.target = None;
            tx.scroll_to_y("settings-results", 0.);
        }
    }

    pub fn wipe_secret(&mut self) {
        self.ai.secret = TextEdit::default().secure();
        self.ai.confirm_delete = false;
        self.settings.model_picker = Default::default();
        self.settings.voice_picker = Default::default();
        self.chat.local.eleven.manage_key = false;
        self.chat.local.eleven.stop_preview();
        self.chat.local.key = TextEdit::default().secure()
    }
    fn refresh_section(&mut self, section: Section) {
        match section {
            Billing => self.wallet_action(crate::account::wallet::Action::Refresh),
            Storage => self.scan_storage(false),
            _ => {}
        }
    }
    pub fn open_billing(&mut self, from: &'static str, tx: &mut Tx) {
        self.go(Page::Settings);
        self.settings.focus = Some(from.into());
        self.settings.offsets[Billing as usize].set(0.);
        self.visit_settings(Billing, None, tx);
    }
    pub fn visit_settings(&mut self, section: Section, target: Option<&'static str>, tx: &mut Tx) {
        if section == Section::Agents {
            self.chat.emotion.requested = true;
        }
        self.wipe_secret();
        self.settings.search = TextEdit::default();
        self.settings.last_query.clear();
        self.settings.restore_scroll = false;
        self.settings.agent_setup = None;
        self.settings.section = section;
        if section == Voice
            && let Some(name) = target
        {
            if name == "Google Gemini" {
                self.ai.provider = "gemini".into();
            }
            self.ai.tab = usize::from(name == "Usage");
        }
        self.settings.target = match target {
            Some("Models and voices" | "Voice preview") if !self.chat.choice.access.eleven => {
                Some("ElevenLabs")
            }
            _ => target,
        };
        self.settings.marked = 0;
        self.remember("settings-section", &section);
        if let Some(name) = self.settings.target {
            tx.scroll_center_in_instant(section.scope(), format!("pref-{name}"));
            tx.focus(format!("pref-{name}"), false)
        } else {
            tx.scroll_to_y(
                section.scope(),
                self.settings.offsets[section as usize].get(),
            )
        }
        self.refresh_section(section);
    }
    pub fn review_setup(&self) -> Option<String> {
        let review = self.chat.local.review.as_ref()?;
        if review.product.is_some() {
            return None;
        }
        let op = *review.plan.jobs.first()?;
        self.chat.choice.access.setup(op).or_else(|| {
            (op == Op::Eleven && self.chat.local.needs_key)
                .then(|| "Check your ElevenLabs API key in Settings.".into())
        })
    }
    pub fn chat_settings(&mut self, op: Option<Op>, tx: &mut Tx) {
        let (section, target) = match op {
            Some(Op::Eleven) => (Voice, "ElevenLabs"),
            Some(Op::Transcribe | Op::Cutout | Op::Prompt | Op::Clean | Op::Sync | Op::AudioFx) => {
                let a = &self.chat.choice.access;
                let name = match op {
                    Some(Op::Transcribe) if a.whisper.is_none() => "Whisper",
                    Some(Op::Cutout) if a.mask.is_none() => "Cutout",
                    Some(Op::Prompt) if a.llm.is_none() => "Language",
                    Some(Op::Prompt) => "Language runtime",
                    _ => "Media runtime",
                };
                (Models, name)
            }
            _ => (Agents, self.chat.choice.agent.name()),
        };
        self.go(Page::Settings);
        self.settings.focus = Some("composer".into());
        self.visit_settings(section, Some(target), tx);
    }
    pub fn leave_settings(&mut self, tx: &mut Tx) {
        if self.settings.disk.cleaning {
            return;
        }
        let origin = self.settings.from;
        self.go(origin);
        if let Some(key) = self.settings.focus.take() {
            if key == "composer" && self.chat.local.review.is_some() {
                tx.focus(
                    if self.review_setup().is_some() {
                        "tool-setup"
                    } else {
                        "apply-tools"
                    },
                    false,
                );
            } else {
                tx.focus(key, false)
            }
        }
    }
    pub fn pick_result(&mut self, tx: &mut Tx) {
        let rows = results(&self.settings.search.text);
        if let Some(&Item(section, title, _)) = rows.get(self.settings.marked) {
            self.visit_settings(section, Some(title), tx);
        }
    }
    pub fn settings_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if self.settings.confirm.is_some() {
            return false;
        }
        if event.is_command('f') {
            self.wipe_secret();
            tx.focus("search-settings", true);
            return true;
        }
        let searching = !self.settings.search.text.trim().is_empty();
        match &event.key {
            Key::Escape => {
                if self.settings.search.text.is_empty() {
                    self.leave_settings(tx)
                } else {
                    self.visit_settings(self.settings.section, None, tx);
                    tx.focus("search-settings", false)
                }
                true
            }
            Key::Up | Key::Down if searching => {
                let n = results(&self.settings.search.text).len();
                if n > 0 {
                    let step = if event.key == Key::Up { n - 1 } else { 1 };
                    self.settings.marked = (self.settings.marked + step) % n;
                    tx.scroll_into_view(format!("setting-result-{}", self.settings.marked));
                }
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn always_allow_keeps_a_failed_opt_out_until_retry() {
        use rune::prefs::Prefs;
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path().join("blocked");
        let path = parent.join("prefs.json");
        std::fs::write(&parent, "blocked").unwrap();
        let mut prefs = Prefs::at(&path);
        let mut settings = Settings::default();
        let key = "chat-trust-test";
        settings.save(&mut prefs, key, &false);
        assert!(settings.failed.contains_key(key));
        std::fs::remove_file(&parent).unwrap();
        settings.save(&mut prefs, "settings-section", &Agents);
        assert!(!settings.always_allow(&prefs, Some(key)));
        settings.retry(&mut prefs);
        assert!(settings.failed.is_empty());
        assert!(!settings.always_allow(&Prefs::at(&path), Some(key)));
    }

    #[test]
    fn retry_persists_only_last_choice_and_reads_old_prefs() {
        use rune::prefs::Prefs;
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path().join("config");
        let path = parent.join("prefs.json");
        std::fs::write(&parent, "blocked").unwrap();
        let mut prefs = Prefs::at(&path);
        let mut settings = Settings::default();
        settings.save(&mut prefs, "settings-section", &Storage);
        settings.save(&mut prefs, "settings-section", &Models);
        assert_eq!(settings.failed.len(), 1);
        std::fs::remove_file(&parent).unwrap();
        settings.retry(&mut prefs);
        assert!(settings.failed.is_empty());
        assert_eq!(
            Prefs::at(&path).get::<Section>("settings-section"),
            Some(Models)
        );
        std::fs::write(
            &path,
            r#"{"settings-section":"old","export":{"size":2},"chat":{}}"#,
        )
        .unwrap();
        let old = Prefs::at(path);
        assert_eq!(
            old.get::<Section>("settings-section").unwrap_or_default(),
            General
        );
        assert_eq!(
            old.get::<crate::export::Choice>("export")
                .unwrap()
                .resolution,
            2160
        );
        assert!(
            old.get::<std::path::PathBuf>("export-fixed-folder")
                .is_none()
        );
    }

    #[test]
    fn all_sections_have_distinct_ids_and_search_targets() {
        let scopes: std::collections::BTreeSet<_> =
            Section::ALL.map(Section::scope).into_iter().collect();
        assert_eq!(scopes.len(), Section::ALL.len());
        for section in Section::ALL {
            assert!(results(section.title()).iter().any(|r| r.0 == section));
        }
    }

    #[test]
    fn previous_audio_sections_open_the_same_page() {
        for name in ["Voice", "Providers"] {
            assert_eq!(
                serde_json::from_value::<Section>(serde_json::json!(name)).unwrap(),
                Voice
            );
        }
    }

    #[test]
    fn purchasing_questions_lead_to_plans_instead_of_provider_usage() {
        for query in [
            "credits",
            "billing",
            "buy credits",
            "upgrade",
            "mua gói",
            "nạp credit",
            "thanh toán",
        ] {
            assert_eq!(
                results(query).first().map(|i| i.1),
                Some("Plans & credits"),
                "{query}"
            );
        }
    }

    #[test]
    fn search_uses_labels_aliases_and_keys() {
        for (q, first) in [
            ("phụ đề", "Whisper"),
            ("PHU DE", "Whisper"),
            ("2k", "Resolution"),
            ("phiên bản", "Version"),
            ("check for updates", "Software updates"),
            ("cập nhật", "Software updates"),
            ("automatic downloads", "Automatic downloads"),
            ("api key", "ElevenLabs"),
            ("voice source", "Voice source"),
            ("gemini", "Google Gemini"),
            ("keychain", "Local key storage"),
            ("remove key", "Local key storage"),
            ("tin cậy", "Always allow"),
            ("luôn cho phép", "Always allow"),
            ("always allow", "Always allow"),
            ("cmd+k", "Find a project or run a command"),
        ] {
            assert_eq!(results(q).first().map(|item| item.1), Some(first), "{q}");
        }
        assert!(results("impossible-result").is_empty());
    }
}
