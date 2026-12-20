use std::sync::Arc;

use crate::{Edit, EditError, Project};

/// How many steps can be undone. A step shares nothing with the next, so this bounds memory.
const STEPS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Author {
    You,
    Agent,
}

#[derive(Debug)]
struct Step {
    label: String,
    author: Author,
    /// The document on the other side of this step.
    project: Arc<Project>,
}

/// The open document and the way back.
#[derive(Debug)]
pub struct History {
    project: Arc<Project>,
    undo: Vec<Step>,
    redo: Vec<Step>,
}

impl History {
    pub fn new(project: Arc<Project>) -> Self {
        Self {
            project,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn project(&self) -> &Arc<Project> {
        &self.project
    }

    /// Applies all `edits` as one step, or none of them if one is refused. Returns whether the
    /// document changed. `label` names the step for the user.
    pub fn edit(
        &mut self,
        label: impl Into<String>,
        author: Author,
        edits: impl IntoIterator<Item = Edit>,
    ) -> Result<bool, EditError> {
        let mut next = Project::clone(&self.project);
        for edit in edits {
            next.apply(edit)?;
        }
        if next == *self.project {
            return Ok(false);
        }
        self.push(label.into(), author, Arc::new(next));
        Ok(true)
    }

    /// Takes a whole document as one step from `before`, the document some time ago. Called again
    /// with the same `before`, it changes that step instead of adding another, so that all an
    /// agent does in a turn is undone at once. Returns whether the document changed.
    pub fn take(
        &mut self,
        label: impl Into<String>,
        author: Author,
        before: &Arc<Project>,
        project: Project,
    ) -> bool {
        if project == *self.project {
            return false;
        }
        if !Arc::ptr_eq(before, &self.project) {
            let last = self.undo.pop_if(|step| Arc::ptr_eq(before, &step.project));
            if last.is_some() {
                self.project = before.clone();
            }
        }
        if project != *self.project {
            self.push(label.into(), author, Arc::new(project));
        }
        true
    }

    fn push(&mut self, label: String, author: Author, next: Arc<Project>) {
        let project = std::mem::replace(&mut self.project, next);
        if self.undo.len() == STEPS {
            self.undo.remove(0);
        }
        self.undo.push(Step {
            label,
            author,
            project,
        });
        self.redo.clear();
    }

    /// Goes one step back. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        step(&mut self.project, &mut self.undo, &mut self.redo)
    }

    /// Takes back the last [`Self::undo`]. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        step(&mut self.project, &mut self.redo, &mut self.undo)
    }

    /// Label and author of the step [`Self::undo`] would take back.
    pub fn next_undo(&self) -> Option<(&str, Author)> {
        self.undo.last().map(|s| (s.label.as_str(), s.author))
    }

    /// Label and author of the step [`Self::redo`] would repeat.
    pub fn next_redo(&self) -> Option<(&str, Author)> {
        self.redo.last().map(|s| (s.label.as_str(), s.author))
    }
}

fn step(project: &mut Arc<Project>, from: &mut Vec<Step>, to: &mut Vec<Step>) -> bool {
    let Some(mut step) = from.pop() else {
        return false;
    };
    std::mem::swap(project, &mut step.project);
    to.push(step);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_an_agent_does_in_a_turn_is_one_step() {
        let before = Arc::new(Project::demo());
        let mut history = History::new(before.clone());
        let titled = |title: &str| Project {
            title: title.into(),
            ..Project::demo()
        };
        for title in ["a", "b", "c"] {
            assert!(history.take("Agent", Author::Agent, &before, titled(title)));
            assert!(!history.take("Agent", Author::Agent, &before, titled(title)));
        }
        assert_eq!(history.project().title, "c");
        assert_eq!(history.next_undo(), Some(("Agent", Author::Agent)));
        assert!(history.undo());
        assert!(Arc::ptr_eq(history.project(), &before));
        assert!(!history.undo());
    }

    #[test]
    fn a_turn_that_ends_where_it_began_leaves_no_step() {
        let before = Arc::new(Project::demo());
        let mut history = History::new(before.clone());
        history.take("Agent", Author::Agent, &before, Project::new("x"));
        assert!(history.take("Agent", Author::Agent, &before, Project::demo()));
        assert_eq!(history.next_undo(), None);
        assert_eq!(**history.project(), *before);
    }
}
