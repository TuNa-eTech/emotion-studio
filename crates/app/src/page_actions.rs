//! What the sidebar, the pages and the command list do.

use std::path::PathBuf;

use emotion_project::Author;
use rune::{FileDialogOptions, Key, KeyEvent, TextEdit, Tx};

use crate::chat_actions::STEP;
use crate::export::movies;
use crate::layout::Panel;
use crate::pages::{Page, Palette, title_from};
use crate::shelf::{Sort, name};
use crate::studio::Studio;

/// What the command list offers.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Open(String),
    New,
    FindProjects,
    SaveDna,
    SaveBrand,
    ApplyBrand,
    CheckBrand,
    SaveTemplate,
    Reveal,
    Export,
    ToggleSidebar,
    Billing,
    Go(Page),
}

impl Command {
    pub fn keys(&self) -> Option<&'static str> {
        match self {
            Self::New => Some("⌘N"),
            Self::FindProjects => Some("⌘O"),
            Self::ToggleSidebar => Some("⇧⌘S"),
            Self::Go(Page::Settings) => Some("⌘,"),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Open(_) => "Open project",
            Self::New => "New project",
            Self::FindProjects => "Import projects from a folder…",
            Self::SaveBrand => "Save to brand kit",
            Self::ApplyBrand => "Apply brand",
            Self::CheckBrand => "Check brand",
            Self::SaveDna => "Save as Creative DNA",
            Self::SaveTemplate => "Save as video template",
            Self::Reveal => "Show project in Finder",
            Self::Export => "Export video",
            Self::ToggleSidebar => "Open or collapse the sidebar",
            Self::Billing => crate::settings::Section::Billing.title(),
            Self::Go(page) => page.name(),
        }
    }
}

/// Projects in the list while nothing is typed, and when something is.
const RECENT: usize = 6;
const MATCHES: usize = 30;

impl Studio {
    // Pages

    pub fn go(&mut self, page: Page) {
        if page != Page::Editor && self.pages.now == Page::Editor {
            // Nothing half done stays behind where nobody sees it.
            self.finish_writing();
            self.post.stop_typing();
            if self.engine.is_playing() {
                self.pause();
            }
        }
        if page == Page::Settings && self.pages.now != Page::Settings {
            self.settings.from = self.pages.now;
            self.settings.focus = None;
            self.settings.target = None;
            self.settings.restore_scroll = true;
        }
        if self.pages.now == Page::Settings && page != Page::Settings {
            self.wipe_secret();
            self.settings.after_dialog = None;
            self.settings.confirm = None;
            self.settings.search = TextEdit::default();
            self.settings.last_query.clear();
            self.settings.marked = 0;
            self.settings.disk.cancel();
        }
        self.dna.confirm = None;
        if self.pages.now == Page::BrandKits && page != Page::BrandKits {
            self.brand_leave();
        }
        self.pages.now = page;
        self.pages.peek = None;
        match page {
            Page::Editor => self.pages.news = false,
            Page::Home => self.pages.idea.focused = true,
            Page::CreativeDna => self.refresh_dna(),
            Page::BrandKits => self.refresh_brands(),
            Page::Templates => self.open_templates(),
            _ => {}
        }
    }

    /// Shows a project in the editor, whatever is open now.
    pub fn visit(&mut self, id: &str) {
        self.open_project(id);
        if self.projects.open == id {
            self.go(Page::Editor);
        }
    }

    /// Keys that work on every page. `None` leaves the key to the editor.
    pub fn page_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if self.pages.now == Page::BrandKits && self.pages.palette.is_none() {
            if self.brand.show_chat
                && let Some(result) = self.brand_chat_key(event, tx)
            {
                return Some(result);
            }
            if event.key == Key::Escape {
                self.brand_back();
                return Some(true);
            }
        }
        if self.pages.now == Page::Templates
            && self.pages.palette.is_none()
            && event.key == Key::Escape
            && self.templates_back()
        {
            return Some(true);
        }
        if self.pages.now == Page::CreativeDna
            && self.pages.palette.is_none()
            && self.dna_key(event, tx)
        {
            return Some(true);
        }
        if self.canvas.is_full() {
            return None;
        }
        if event.is_command('s') && event.mods.shift {
            let open = self.panels.sidebar_open;
            self.set_open(Panel::Sidebar, !open);
            return Some(true);
        }
        if !event.mods.shift {
            let command = [
                ('n', Command::New),
                ('o', Command::FindProjects),
                (',', Command::Go(Page::Settings)),
            ];
            if event.is_command('k') {
                self.toggle_commands();
                return Some(true);
            }
            if let Some((_, command)) = command.into_iter().find(|(key, _)| event.is_command(*key))
            {
                self.run(command, tx);
                return Some(true);
            }
        }
        if self.pages.now == Page::Editor {
            return None;
        }
        // The other keys are the editor's, which is out of sight.
        let back = event.key == Key::Escape;
        if back {
            self.go(Page::Editor);
        }
        Some(back)
    }

    // The command list

    pub fn toggle_commands(&mut self) {
        self.pages.palette = match self.pages.palette {
            Some(_) => None,
            None => {
                let mut palette = Palette::default();
                palette.query.focused = true;
                Some(palette)
            }
        };
        self.pages.peek = None;
    }

    /// What fits the typed words, in groups.
    pub fn commands(&self) -> Vec<(&'static str, Vec<Command>)> {
        let query = self.pages.palette.as_ref().map(|p| p.query.text.trim());
        let query = query.unwrap_or_default().to_lowercase();
        let fits = |name: &str| name.to_lowercase().contains(&query);
        let shelf = &self.projects.shelf;
        let mut projects: Vec<_> = shelf.sorted(&self.projects.entries);
        projects.retain(|e| fits(name(e)) && (!query.is_empty() || !shelf.is_archived(&e.id)));
        projects.truncate(if query.is_empty() { RECENT } else { MATCHES });
        let projects = projects
            .iter()
            .map(|e| Command::Open(e.id.clone()))
            .collect();
        let pick = |commands: Vec<Command>| {
            let fitting = commands.into_iter().filter(|c| fits(c.name()));
            fitting.collect::<Vec<_>>()
        };
        let actions = pick(vec![
            Command::New,
            Command::FindProjects,
            Command::SaveBrand,
            Command::ApplyBrand,
            Command::CheckBrand,
            Command::SaveDna,
            Command::SaveTemplate,
            Command::Reveal,
            Command::Export,
            Command::ToggleSidebar,
        ]);
        let mut pages: Vec<_> = Page::PLACES.map(Command::Go).into();
        pages.extend([
            Command::Go(Page::Projects),
            Command::Billing,
            Command::Go(Page::Settings),
        ]);
        let title = match query.is_empty() {
            true => "Recent projects",
            false => "Projects",
        };
        let groups = [
            (title, projects),
            ("Quick actions", actions),
            ("Go to", pick(pages)),
        ];
        let filled = groups.into_iter().filter(|(_, items)| !items.is_empty());
        filled.collect()
    }

    /// Runs the marked command, or another one.
    pub fn choose_command(&mut self, index: Option<usize>, tx: &mut Tx) {
        let Some(palette) = &self.pages.palette else {
            return;
        };
        let index = index.unwrap_or(palette.marked());
        let commands = self.commands().into_iter().flat_map(|(_, items)| items);
        let command = commands.into_iter().nth(index);
        if let Some(command) = command {
            self.pages.palette = None;
            self.run(command, tx);
        }
    }

    /// Moves the mark, round the ends.
    pub fn mark_command(&mut self, by: i64, tx: &mut Tx) {
        let count: usize = self.commands().iter().map(|(_, items)| items.len()).sum();
        if let Some(palette) = &mut self.pages.palette
            && count > 0
        {
            palette.mark((palette.marked() as i64 + by).rem_euclid(count as i64) as usize);
            tx.scroll_into_view(format!("command-{}", palette.marked()));
        }
    }

    pub fn run(&mut self, command: Command, tx: &mut Tx) {
        match command {
            Command::Open(id) => self.visit(&id),
            Command::New => self.new_project(),
            Command::SaveDna => self.dna_from_project(),
            Command::SaveTemplate => self.template_from_project(),
            Command::SaveBrand => self.brand_capture_start(),
            Command::ApplyBrand => self.brand_use_default(false),
            Command::CheckBrand => self.brand_use_default(true),
            Command::FindProjects => self.choose_folder(tx),
            Command::Reveal => self.reveal_project(&self.projects.open.clone(), tx),
            Command::Export => {
                self.go(Page::Editor);
                self.open_export(tx);
            }
            Command::ToggleSidebar => {
                let open = self.panels.sidebar_open;
                self.set_open(Panel::Sidebar, !open);
            }
            Command::Billing => self.open_billing("plans-credits", tx),
            Command::Go(Page::Settings) => {
                let key = tx.focused().map(str::to_owned);
                self.go(Page::Settings);
                self.settings.focus = key;
            }
            Command::Go(page) => self.go(page),
        }
    }

    // Projects

    /// Makes a project from what is typed on the home page and asks the agent for it.
    pub fn start_idea(&mut self) {
        let idea = self.pages.idea.text.trim().to_owned();
        if idea.is_empty() || self.locked() {
            return;
        }
        let Some(id) = self.projects.create(&title_from(&idea)) else {
            return;
        };
        self.visit(&id);
        if self.projects.open != id {
            return;
        }
        self.pages.idea = TextEdit::default();
        self.chat.composer = TextEdit::new(idea);
        self.set_open(Panel::Chat, true);
        // The words stay in the field if there is no agent to take them.
        if self.apply_home_dna() {
            self.send();
        }
    }

    pub fn reveal_project(&mut self, id: &str, tx: &mut Tx) {
        let folder = self.projects.library().folder(id);
        if let Err(error) = tx.reveal_path(&folder) {
            tracing::warn!(%error, "the project's folder cannot be shown");
        }
    }

    /// Changes how projects are kept, and remembers it.
    pub fn arrange(&mut self, change: impl FnOnce(&mut crate::shelf::Shelf)) {
        change(&mut self.projects.shelf);
        self.pages.over = None;
        self.remember_shelf();
    }

    pub fn set_sort(&mut self, sort: Sort) {
        self.arrange(|shelf| shelf.sort = sort);
    }

    pub fn place_project(&mut self, project: &str, at: &str) {
        let entries = self.projects.entries.clone();
        self.arrange(|shelf| shelf.place(project, at, &entries));
    }

    /// Adds a folder, with a project in it if one is given, and starts naming it.
    pub fn add_folder(&mut self, project: Option<&str>) {
        let mut id = String::new();
        self.arrange(|shelf| {
            id = shelf.add_folder("New folder");
            if let Some(project) = project {
                shelf.put(project, Some(&id));
            }
        });
        self.start_renaming(&id);
    }

    pub fn toggle_archive(&mut self) {
        self.pages.archived ^= true;
        self.pages.peek = None;
    }

    /// Whether the last thing that happened to a project is an agent's turn.
    pub fn can_undo_turn(&self, id: &str) -> bool {
        id == self.projects.open && self.history.next_undo() == Some((STEP, Author::Agent))
    }

    // Projects from elsewhere

    /// Asks for a folder and looks for projects in it. Only there: looking everywhere would make
    /// the system ask for the person's documents.
    pub fn choose_folder(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Look for projects in".into(),
            directory: movies(),
            confirm_label: Some("Choose".into()),
            ..FileDialogOptions::default()
        };
        tx.open_folder(options, |s: &mut Studio, answer, _| match answer {
            Ok(Some(folder)) => s.look_in(folder),
            Ok(None) => {}
            Err(error) => {
                s.projects.problem = Some(format!("Couldn't open the file dialog: {error}."));
            }
        });
    }

    pub fn look_in(&mut self, folder: PathBuf) {
        self.go(Page::Import);
        let library = self.projects.library().clone();
        self.pages.finder.look(&library, folder);
        self.find_if_headless();
    }

    pub fn adopt(&mut self, projects: Vec<PathBuf>) {
        let library = self.projects.library().clone();
        self.pages.finder.copy(&library, projects);
        self.find_if_headless();
    }

    pub fn poll_finder(&mut self) -> bool {
        let (changed, new) = self.pages.finder.poll();
        if !new.is_empty() {
            self.projects.take_in(&new);
        }
        changed
    }

    fn find_if_headless(&mut self) {
        while rune::is_headless() && self.pages.finder.is_busy() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.poll_finder();
        }
    }
}
