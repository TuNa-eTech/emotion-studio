use super::{Content, Files, Item, Review, Store, one};
use emotion_render::ProjectFont;
use std::{collections::HashSet, io::Write};

pub(super) fn commit(font: &ProjectFont, files: &Files) -> Result<(), String> {
    if !files.assets.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("Project assets folder is unavailable.".into());
    }
    let path = files.font(font.hash()).map_err(|e| e.to_string())?;
    if path.exists() {
        ProjectFont::read(&path, font.hash())?;
        return Ok(());
    }
    let mut file = tempfile::NamedTempFile::new_in(&files.assets).map_err(|e| e.to_string())?;
    file.write_all(font.bytes()).map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist_noclobber(path).map_err(|e| e.to_string())?;
    Ok(())
}

impl Review {
    pub(super) fn prepare_font(
        &mut self,
        store: &Store,
        id: &str,
        items: &[Item],
    ) -> Result<(), String> {
        if let Some(hash) = one(
            items
                .iter()
                .map(|i| i.font.as_str())
                .filter(|h| !h.is_empty()),
            "font",
        )? {
            self.font = Some(ProjectFont::read(&store.font(id, hash)?, hash)?);
        }
        Ok(())
    }

    pub(super) fn selected_font(&self) -> Option<&ProjectFont> {
        self.font.as_ref().filter(|_| {
            self.font_rows
                .iter()
                .any(|&i| self.rows[i].selected && !self.rows[i].kept)
        })
    }

    // Preview files live in a temporary folder that is deleted with the review frame.
    pub(super) fn stage_fonts(&self, files: &Files) -> Result<(), String> {
        let mut seen = HashSet::new();
        for clip in &self.original.clips {
            if let Content::Text {
                font: Some(hash), ..
            } = &clip.content
                && seen.insert(hash)
            {
                let src = self.files.font(hash).map_err(|e| e.to_string())?;
                if self.selected_font().is_some_and(|font| font.hash() == hash)
                    && !src.try_exists().map_err(|e| e.to_string())?
                {
                    continue; // Staged from the reviewed kit below.
                }
                commit(&ProjectFont::read(&src, hash)?, files)?;
            }
        }
        if let Some(font) = self.selected_font() {
            commit(font, files)?
        }
        Ok(())
    }
}

// Match whole protected names, including names with spaces. Preserve the original
// codepoint boundaries when lowercase conversion expands a character.
pub(super) fn spelling_mismatch(text: &str, term: &str) -> bool {
    let folded = term.to_lowercase();
    let len = term.chars().count();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.char_indices().any(|(at, _)| {
        if text[..at].chars().next_back().is_some_and(word) {
            return false;
        }
        let rest = &text[at..];
        let end = rest
            .char_indices()
            .nth(len)
            .map_or(rest.len(), |(pos, _)| pos);
        let candidate = &rest[..end];
        candidate != term
            && !rest[end..].chars().next().is_some_and(word)
            && candidate.to_lowercase() == folded
    })
}
