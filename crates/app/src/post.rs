//! The tabs of the preview panel, and the post typed in one of them.

use std::sync::Arc;

use emotion_project::{Author, Edit, History, Post, Project};
use rune::TextEdit;
use rune_kit::CopyButtonState;

/// What the preview panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Video,
    Cover,
    Post,
}

impl Tab {
    pub const ALL: [Self; 3] = [Self::Video, Self::Cover, Self::Post];

    pub fn name(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Cover => "Cover",
            Self::Post => "Post",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Title,
    Description,
}

/// What a button copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Title,
    Description,
    Both,
}

impl Part {
    pub fn of(self, post: &Post) -> String {
        match self {
            Self::Title => post.title.trim().into(),
            Self::Description => post.description.trim().into(),
            Self::Both => post.caption(),
        }
    }
}

/// The fields hold what is typed. Each letter goes into the document at once.
#[derive(Default)]
pub struct Editor {
    pub tab: Tab,
    pub title: TextEdit,
    pub description: TextEdit,
    /// Of the button for each [`Part`].
    pub copied: [CopyButtonState; 3],
    typing: Option<Typing>,
}

/// Letters typed one after another in a field are one step to undo.
struct Typing {
    field: Field,
    before: Arc<Project>,
    after: Arc<Project>,
}

impl Editor {
    /// For a project that was just opened.
    pub fn open(post: &Post) -> Self {
        let mut editor = Self::default();
        editor.show(post);
        editor
    }

    /// Shows the document's words, unless the fields have them already.
    pub fn show(&mut self, post: &Post) {
        let typed = self.typed();
        if typed.title != post.title {
            self.title.replace_text(post.title.clone());
        }
        if typed.description != post.description {
            self.description.replace_text(post.description.clone());
        }
    }

    fn typed(&self) -> Post {
        Post {
            // Pasted lines do not make a title longer than one.
            title: self.title.text.replace(['\n', '\r'], " "),
            description: self.description.text.clone(),
        }
    }

    /// Puts what was typed in `field` into the document. Returns whether it changed.
    pub fn write(&mut self, field: Field, history: &mut History) -> bool {
        let now = history.project().clone();
        // What was typed before something else changed the document is a step of its own.
        let typing = self.typing.take();
        let typing = typing.filter(|t| t.field == field && Arc::ptr_eq(&t.after, &now));
        let before = typing.map_or_else(|| now.clone(), |t| t.before);
        let mut project = Project::clone(&now);
        if let Err(error) = project.apply(Edit::SetPost(self.typed())) {
            tracing::warn!(%error, "post refused");
            return false;
        }
        let label = match field {
            Field::Title => "Edit post title",
            Field::Description => "Edit post description",
        };
        let changed = history.take(label, Author::You, &before, project);
        self.typing = Some(Typing {
            field,
            before,
            after: history.project().clone(),
        });
        changed
    }

    /// What is typed from now on is another step to undo.
    pub fn stop_typing(&mut self) {
        self.typing = None;
    }

    /// Takes back the buttons' "Copied" in time. Returns whether one changed.
    pub fn poll(&mut self, now: f64) -> bool {
        self.copied
            .iter_mut()
            .fold(false, |news, button| button.poll(now) | news)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> (Editor, History) {
        let history = History::new(Arc::new(Project::demo()));
        (Editor::open(&history.project().post), history)
    }

    fn type_title(editor: &mut Editor, history: &mut History, words: &str) {
        for letter in words.chars() {
            editor.title.text.push(letter);
            assert!(editor.write(Field::Title, history));
        }
    }

    #[test]
    fn letters_typed_in_one_go_are_one_step() {
        let (mut editor, mut history) = open();
        let before = history.project().clone();
        type_title(&mut editor, &mut history, "Trà đá");
        assert_eq!(history.project().post.title, "Trà đá");
        assert_eq!(history.next_undo(), Some(("Edit post title", Author::You)));
        assert!(history.undo());
        assert!(Arc::ptr_eq(history.project(), &before));
        assert!(!history.undo());
    }

    #[test]
    fn each_field_and_each_visit_is_a_step() {
        let (mut editor, mut history) = open();
        type_title(&mut editor, &mut history, "Tea");
        editor.description.text = "Hot.".into();
        assert!(editor.write(Field::Description, &mut history));
        editor.stop_typing();
        editor.description.text = "Cold.".into();
        assert!(editor.write(Field::Description, &mut history));

        let words = |h: &History| {
            let post = &h.project().post;
            (post.title.clone(), post.description.clone())
        };
        for want in [("Tea", "Hot."), ("Tea", ""), ("", "")] {
            assert!(history.undo());
            assert_eq!(words(&history), (want.0.into(), want.1.into()));
        }
        assert!(!history.undo());
    }

    #[test]
    fn another_edit_while_typing_keeps_its_own_step() {
        let (mut editor, mut history) = open();
        type_title(&mut editor, &mut history, "a");
        let rename = Edit::Rename {
            title: "Other".into(),
        };
        assert_eq!(history.edit("Rename", Author::You, [rename]), Ok(true));
        type_title(&mut editor, &mut history, "b");

        assert!(history.undo());
        assert_eq!(history.project().title, "Other");
        assert_eq!(history.project().post.title, "a");
        assert!(history.undo());
        assert_ne!(history.project().title, "Other");
        assert_eq!(history.project().post.title, "a");
    }

    #[test]
    fn typing_after_an_undo_starts_from_what_is_there() {
        let (mut editor, mut history) = open();
        type_title(&mut editor, &mut history, "ab");
        assert!(history.undo());
        editor.show(&history.project().post);
        assert_eq!(editor.title.text, "");
        type_title(&mut editor, &mut history, "c");
        assert_eq!(history.project().post.title, "c");
        assert!(history.undo());
        assert_eq!(history.project().post.title, "");
        assert!(!history.undo());
    }

    #[test]
    fn a_field_emptied_again_leaves_no_step() {
        let (mut editor, mut history) = open();
        type_title(&mut editor, &mut history, "a");
        editor.title.text.clear();
        assert!(editor.write(Field::Title, &mut history));
        assert_eq!(history.next_undo(), None);
        type_title(&mut editor, &mut history, "b");
        assert!(history.undo());
        assert_eq!(history.project().post, Post::default());
        assert!(!history.undo());
    }

    #[test]
    fn a_title_is_one_line_and_the_field_is_left_alone() {
        let (mut editor, mut history) = open();
        editor.title.text = "Two\nlines".into();
        assert!(editor.write(Field::Title, &mut history));
        assert_eq!(history.project().post.title, "Two lines");
        assert!(!editor.write(Field::Title, &mut history));
        editor.show(&history.project().post);
        assert_eq!(editor.title.text, "Two\nlines");
    }

    #[test]
    fn showing_the_same_words_keeps_the_caret() {
        let (mut editor, mut history) = open();
        editor.description.text = "Hot tea".into();
        editor.description.set_caret(3);
        editor.write(Field::Description, &mut history);
        // An agent changed the other field meanwhile.
        let post = Post {
            title: "New".into(),
            ..history.project().post.clone()
        };
        editor.show(&post);
        assert_eq!(editor.title.text, "New");
        assert_eq!(editor.description.focus, 3);
    }

    #[test]
    fn the_buttons_copy_without_the_space_around() {
        let post = Post {
            title: "Tea ".into(),
            description: "\nHot.\n".into(),
        };
        assert_eq!(
            [Part::Title, Part::Description, Part::Both].map(|part| part.of(&post)),
            ["Tea", "Hot.", "Tea\n\nHot."]
        );
    }
}
