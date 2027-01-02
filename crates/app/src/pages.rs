//! What the window shows beside the sidebar: the editor or one of the pages.

use rune::TextEdit;

use crate::calendar::{Month, today};
use crate::finder::Finder;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Editor,
    Home,
    BrandKits,
    CreativeDna,
    Templates,
    Inspirations,
    Publish,
    Projects,
    Import,
    Settings,
}

impl Page {
    /// Those at the top of the sidebar.
    pub const PLACES: [Self; 6] = [
        Self::Home,
        Self::BrandKits,
        Self::CreativeDna,
        Self::Templates,
        Self::Inspirations,
        Self::Publish,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Editor => "Editor",
            Self::Home => "Home",
            Self::BrandKits => "Brand kits",
            Self::CreativeDna => "Creative DNA",
            Self::Templates => "Video templates",
            Self::Inspirations => "Inspirations",
            Self::Publish => "Publish",
            Self::Projects => "All projects",
            Self::Import => "Import projects",
            Self::Settings => "Settings",
        }
    }
}

/// The list that Command K opens.
#[derive(Default)]
pub struct Palette {
    pub query: TextEdit,
    marked: usize,
    /// The words the mark was set for. With others there is another list.
    asked: String,
}

impl Palette {
    pub fn marked(&self) -> usize {
        match self.asked == self.query.text {
            true => self.marked,
            false => 0,
        }
    }

    pub fn mark(&mut self, index: usize) {
        self.asked.clone_from(&self.query.text);
        self.marked = index;
    }
}

/// What happened in a project while nobody looked at it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum News {
    #[default]
    None,
    Done,
    Failed,
    /// Something in its chat waits for the person.
    Waiting,
}

pub struct Pages {
    pub now: Page,
    /// What to make, typed on the home page.
    pub idea: TextEdit,
    /// Search on the page of all projects.
    pub search: TextEdit,
    /// The sidebar and the page of all projects show the archive.
    pub archived: bool,
    pub palette: Option<Palette>,
    /// The project whose row the pointer rests on.
    pub peek: Option<String>,
    /// The row or folder a dragged project is over.
    pub over: Option<String>,
    /// What happened in the open project while another page was open.
    pub news: News,
    pub finder: Finder,
    // Typed on pages that do nothing with it yet.
    pub link: TextEdit,
    pub saved: bool,
    pub performance: bool,
    pub month: Month,
}

impl Default for Pages {
    fn default() -> Self {
        Self {
            now: Page::default(),
            idea: TextEdit::default(),
            search: TextEdit::default(),
            archived: false,
            palette: None,
            peek: None,
            over: None,
            news: News::None,
            finder: Finder::default(),
            link: TextEdit::default(),
            saved: false,
            performance: false,
            month: today().0,
        }
    }
}

/// A title for a project from what the person wants to make: the first words of it.
pub fn title_from(idea: &str) -> String {
    const LONGEST: usize = 40;
    let line = idea.trim().lines().next().unwrap_or_default().trim();
    if line.chars().count() <= LONGEST {
        return line.trim_end_matches(['.', ',', ':']).into();
    }
    let cut: String = line.chars().take(LONGEST).collect();
    let cut = cut
        .rsplit_once(' ')
        .map_or(cut.as_str(), |(words, _)| words);
    format!("{}…", cut.trim_end_matches(['.', ',', ':']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_short_and_ends_at_a_word() {
        assert_eq!(title_from("  A red ball.\nIt jumps"), "A red ball");
        assert_eq!(
            title_from("Giới thiệu quán cà phê mới mở ở góc phố trong 15 giây"),
            "Giới thiệu quán cà phê mới mở ở góc phố…"
        );
        assert_eq!(title_from(&"a".repeat(60)).chars().count(), 41);
    }
}
