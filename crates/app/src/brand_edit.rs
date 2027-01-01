//! A brand review owns the exact project snapshot and resolved fields. A change
//! always uses the same edits for the preview and the one-step History entry.
use crate::studio::Studio;
use emotion_library::brand::{Item, Pin, Store, uid};
use emotion_library::dna::{Rule, Selection};
use emotion_project::{Clip, Content, Edit, Files, Project};
use rune::image::Pixels;
use std::{ops::Range, sync::Arc};

mod font;
mod logo;
use logo::Logo;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Selection,
    Track(String),
    Range,
    Project,
}

pub struct Row {
    pub label: String,
    pub selected: bool,
    pub kept: bool,
    key: String,
    pub frame: u32,
    edits: Vec<Edit>,
}

pub struct Review {
    pub rows: Vec<Row>,
    pub notes: Vec<String>,
    pub frame: u32,
    original: Arc<Project>,
    project: String,
    files: Files,
    span: Range<u32>,
    logo: Option<Logo>,
    font: Option<emotion_render::ProjectFont>,
    font_rows: Vec<usize>,
    dna: Option<Selection>,
    pin: Pin,
    folder: Option<String>,
}

pub fn capture(s: &Studio, store: &Store, kit_id: &str) -> Result<Vec<Item>, String> {
    let p = s.history.project();
    collect_items(
        p,
        s.timeline.selected_clips(p),
        store,
        kit_id,
        &s.projects.files(),
    )
}

fn collect_items<'a>(
    p: &Project,
    clips: impl Iterator<Item = &'a Clip>,
    store: &Store,
    kit_id: &str,
    files: &Files,
) -> Result<Vec<Item>, String> {
    let mut items = vec![];
    for clip in clips {
        let mut item = Item {
            id: uid(),
            source: format!("Frame {}", clip.start),
            ..Default::default()
        };
        let [w, h] = p.size.pixels().map(|x| x as f32);
        match &clip.content {
            Content::Text {
                x,
                y,
                size,
                fill,
                font,
                ..
            } => {
                if let Some(hash) = font {
                    item.font =
                        store.import_font(kit_id, &files.font(hash).map_err(|e| e.to_string())?)?;
                    if &item.font != hash {
                        return Err("Project font changed. Restore the original file.".into());
                    }
                }
                item.color = normalize_color(fill)?;
                item.size = Some(*size / w.min(h));
                item.position = Some([*x / w, *y / h]);
                item.group = "Text styles".into();
                item.role = "Text".into();
            }
            Content::Image {
                asset,
                x,
                y,
                width,
                height,
            } => {
                let asset = p.asset(asset).ok_or("The selected image is missing.")?;
                if *x < -0.001 || *y < -0.001 || x + width > w + 0.001 || y + height > h + 0.001 {
                    return Err("Move the entire logo inside the frame before saving it.".into());
                }
                item.logo = store.import_logo(kit_id, &files.asset(asset))?;
                item.position = Some([(*x + width / 2.) / w, (*y + height / 2.) / h]);
                item.width = Some(*width / w);
                item.group = "Logos".into();
                item.role = "Logo".into();
            }
            Content::Rect { fill, .. } | Content::Glow { color: fill, .. } => {
                item.color = normalize_color(fill)?;
                item.group = "Colors".into();
                item.role = "Color".into();
            }
            _ => continue,
        }
        if item
            .position
            .is_some_and(|pos| pos.iter().any(|n| !(0.0..=1.).contains(n)))
            || item.size.is_some_and(|v| !(v > 0. && v <= 1.))
        {
            return Err("Choose text inside the frame and no larger than its short edge.".into());
        }
        // Never capture a clip label (it can contain the entire subtitle).
        item.name = format!("{} · {}", item.role, clip.start);
        items.push(item);
    }
    if items.is_empty() {
        return Err("Select text, a shape or a PNG logo in the editor first.".into());
    }
    Ok(items)
}

fn normalize_color(value: &str) -> Result<String, String> {
    let hex = value.trim_start_matches('#');
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Only solid RGB colors can be saved.".into());
    }
    match hex.len() {
        3 => Ok(format!(
            "#{}",
            hex.chars().flat_map(|c| [c, c]).collect::<String>()
        )),
        6 => Ok(format!("#{hex}")),
        _ => Err("Only solid RGB colors can be saved.".into()),
    }
}

pub fn review(
    s: &Studio,
    store: &Store,
    pin: &Pin,
    items: &[Item],
    scope: Scope,
    check: bool,
) -> Result<Review, String> {
    let p = s.history.project();
    let span = match &scope {
        Scope::Selection => s
            .timeline
            .selection_span(p)
            .ok_or("Select the clips to review first.")?,
        Scope::Range => s
            .timeline
            .region
            .clone()
            .ok_or("Set an In and Out range in the editor.")?,
        Scope::Project => 0..p.duration,
        Scope::Track(track) => {
            let start = p
                .on_track(track)
                .map(|c| c.start)
                .min()
                .ok_or("Select a nonempty track.")?;
            start..p.on_track(track).map(Clip::end).max().unwrap_or(start)
        }
    };
    if span.is_empty() || span.end > p.duration {
        return Err("Choose a range inside this video.".into());
    }
    let mut r = Review::new(p.clone(), &s.projects.open, s.projects.files(), span);
    let dna = s.dna_store();
    r.dna = dna.selection(&s.projects.open)?;
    if let Some(selection) = &r.dna {
        let profile = dna.version(&selection.pin)?;
        let preview =
            crate::dna_editor::preview(&profile, p, &selection.labels, &selection.excluded)?;
        for rule in &preview.rules {
            check_required(p, items, rule)?;
        }
        r.notes.extend(preview.missing);
    }
    let target = |c: &Clip| match &scope {
        Scope::Selection => s.timeline.selected.contains(&c.id),
        Scope::Track(track) => &c.track == track,
        _ => true,
    };
    r.prepare_font(store, &pin.id, items)?;
    r.text(items, target, check)?;
    let mut logos = items.iter().filter(|i| !i.logo.is_empty());
    if let Some(item) = logos.next() {
        if logos.next().is_some() {
            return Err("Choose a single logo for this interval.".into());
        }
        r.inspect_logo(store, &pin.id, item, check, target)?;
    }
    if r.rows.is_empty() && r.notes.is_empty() {
        return Err(
            "Choose a logo, font, protected name, text size, position or color to review.".into(),
        );
    }
    r.pin = pin.clone();
    r.folder = s.projects.trust_key.clone();
    r.load_exceptions(store)?;
    if let Some(row) = r.rows.first() {
        r.frame = row.frame;
    }
    Ok(r)
}

/// Compare only the direct, measurable fields that the kit will set.
/// A chat-only DNA draft must never override a project's approved exclusions.
fn check_required(project: &Project, items: &[Item], rule: &Rule) -> Result<(), String> {
    if rule.priority != "must" {
        return Ok(());
    }
    let [w, h] = project.size.pixels();
    let value = rule.value.trim();
    for item in items.iter().filter(|i| i.logo.is_empty()) {
        let conflict = match rule.key.trim().to_ascii_lowercase().as_str() {
            "color" => !item.color.is_empty() && !item.color.eq_ignore_ascii_case(value),
            "font_size" => {
                item.size
                    .zip(value.parse::<f32>().ok())
                    .is_some_and(|(scale, expected)| {
                        (scale * w.min(h) as f32 - expected).abs() > 0.001
                    })
            }
            _ => false,
        };
        if conflict {
            return Err(format!(
                "{} conflicts with Creative DNA ({} = {}). Deselect this field or review the project's DNA exclusions.",
                item.name, rule.key, value
            ));
        }
    }
    Ok(())
}

fn fingerprint(value: &impl serde::Serialize) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

fn one<T: PartialEq>(
    mut candidates: impl Iterator<Item = T>,
    name: &str,
) -> Result<Option<T>, String> {
    let first = candidates.next();
    if candidates.any(|v| Some(&v) != first.as_ref()) {
        return Err(format!(
            "Multiple values for {name}. Choose one in the kit."
        ));
    }
    Ok(first)
}

impl Review {
    fn new(original: Arc<Project>, project: &str, files: Files, span: Range<u32>) -> Self {
        Self {
            rows: vec![],
            notes: vec![],
            frame: span.start,
            span,
            original,
            project: project.into(),
            files,
            logo: None,
            font: None,
            font_rows: vec![],
            dna: None,
            pin: Pin::default(),
            folder: None,
        }
    }

    fn text(
        &mut self,
        items: &[Item],
        target: impl Fn(&Clip) -> bool,
        check: bool,
    ) -> Result<(), String> {
        let p = &self.original;
        let [w, h] = p.size.pixels().map(|x| x as f32);
        let styles = || items.iter().filter(|i| i.logo.is_empty());
        let fill = one(
            styles()
                .filter(|i| !i.color.is_empty())
                .map(|i| i.color.to_ascii_lowercase()),
            "text color",
        )?;
        let scale = one(styles().filter_map(|i| i.size), "text size")?;
        let pos = one(styles().filter_map(|i| i.position), "text position")?;
        let terms: Vec<_> = items
            .iter()
            .map(|i| i.term.trim())
            .filter(|t| !t.is_empty())
            .collect();
        if fill.is_none()
            && scale.is_none()
            && pos.is_none()
            && self.font.is_none()
            && terms.is_empty()
        {
            return Ok(());
        }
        let mut checked_font_file = false;
        let mut matched = 0;
        let mut count = 0;
        for c in &p.clips {
            let Content::Text {
                x,
                y,
                size,
                fill: color,
                text,
                font,
                ..
            } = &c.content
            else {
                continue;
            };
            if !target(c) || c.end() <= self.span.start || c.start >= self.span.end {
                continue;
            }
            count += 1;
            let at = format!("{} · frame {}", c.id, c.start);
            let mut flagged = false;
            for term in &terms {
                if font::spelling_mismatch(text, term) {
                    flagged = true;
                    let seconds = c.start / p.fps;
                    self.notes.push(format!(
                        "{at} · {:02}:{:02}:{:02} · Check capitalization of “{term}”",
                        seconds / 60,
                        seconds % 60,
                        c.start % p.fps
                    ));
                }
            }
            if p.is_locked(&c.track) {
                self.notes.push(format!("{at} · locked track"));
                continue;
            }
            if c.start < self.span.start || c.end() > self.span.end {
                self.notes.push(format!("{at} · crosses range boundary"));
                continue;
            }
            let mut content = c.content.clone();
            let mut changes = vec![];
            if let Some(face) = &self.font {
                if font.as_deref() == Some(face.hash()) {
                    let path = self.files.font(face.hash()).map_err(|e| e.to_string())?;
                    if !path.try_exists().map_err(|e| e.to_string())? {
                        flagged = true;
                        if !checked_font_file {
                            checked_font_file = true;
                            self.font_rows.push(self.rows.len());
                            self.rows.push(Row {
                                label: format!(
                                    "{at} · Restore missing {} file for all clips using it",
                                    face.family()
                                ),
                                selected: !check,
                                kept: false,
                                key: fingerprint(&("restore-font", face.hash()))?,
                                frame: c.start,
                                edits: vec![],
                            });
                            self.notes.push("Both previews use the restored font. Restoring a file leaves the timeline and undo history unchanged.".into());
                        }
                    } else if !checked_font_file {
                        emotion_render::ProjectFont::read(&path, face.hash())?;
                        checked_font_file = true;
                    }
                }
                let missing = face.missing(text);
                if !missing.is_empty() {
                    flagged = true;
                    let codes = missing
                        .iter()
                        .map(|c| format!("U+{:04X}", *c as u32))
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.notes.push(format!(
                        "{at} · {} lacks {codes}. Font unchanged.",
                        face.family()
                    ));
                } else if font.as_deref() != Some(face.hash())
                    && let Content::Text { font, .. } = &mut content
                {
                    *font = Some(face.hash().into());
                    self.font_rows.push(self.rows.len());
                    changes.push(format!("Font → {} ({})", face.family(), &face.hash()[..8]));
                }
            }
            if let Some(value) = &fill
                && !normalize_color(color)
                    .unwrap_or_default()
                    .eq_ignore_ascii_case(value)
            {
                content.set_color(value);
                changes.push(format!("{color} → {value}"));
            }
            if let Some(value) = scale.map(|v| v * w.min(h))
                && (*size - value).abs() > 0.001
            {
                content.set_font_size(value);
                changes.push(format!("{size:.1} → {value:.1} px"));
            }
            if let Some([a, b]) = pos
                && ((*x - a * w).abs() > 0.001 || (*y - b * h).abs() > 0.001)
            {
                if let Content::Text { x, y, .. } = &mut content {
                    *x = a * w;
                    *y = b * h;
                }
                changes.push(format!("({x:.0},{y:.0}) → ({:.0},{:.0})", a * w, b * h));
            }
            if changes.is_empty() {
                if !flagged {
                    matched += 1;
                }
                continue;
            }
            self.rows.push(Row {
                label: format!("{at} · {}", changes.join(", ")),
                selected: !check,
                kept: false,
                key: fingerprint(&(p.size, p.fps, c, &content))?,
                frame: c.start + (c.duration - 1) / 2,
                edits: vec![Edit::SetContent {
                    clip: c.id.clone(),
                    content,
                }],
            });
        }
        if count == 0 {
            self.notes.push("No text clips in this scope.".into())
        }
        if matched > 0 {
            self.notes.push(format!(
                "Text clips matching the selected fields: {matched}"
            ))
        }
        Ok(())
    }

    fn load_exceptions(&mut self, store: &Store) -> Result<(), String> {
        let keys = store.exceptions(&self.project, &self.pin)?;
        for row in &mut self.rows {
            row.key = fingerprint(&(&self.folder, &row.key))?;
            row.kept = keys.contains(&row.key);
            if row.kept {
                row.selected = false;
            }
        }
        Ok(())
    }

    pub fn toggle_exception(&mut self, store: &Store, index: usize) -> Result<(), String> {
        let row = self
            .rows
            .get_mut(index)
            .ok_or("Review the current changes first.")?;
        store.set_exception(&self.project, &self.pin, &row.key, !row.kept)?;
        row.kept = !row.kept;
        row.selected = false;
        Ok(())
    }

    fn edits(&self) -> Vec<Edit> {
        self.rows
            .iter()
            .filter(|r| r.selected && !r.kept)
            .flat_map(|r| r.edits.iter().cloned())
            .collect()
    }
    fn verify(&self, s: &Studio) -> Result<(), String> {
        if self.project != s.projects.open
            || self.folder != s.projects.trust_key
            || self.files != s.projects.files()
            || self.original != *s.history.project()
            || self.dna != s.dna_store().selection(&s.projects.open)?
        {
            return Err("Project changed. Review the brand again.".into());
        }
        let saved = s.brand_store().exceptions(&self.project, &self.pin)?;
        if self.rows.iter().any(|r| r.kept != saved.contains(&r.key)) {
            return Err("Project exceptions changed. Review the brand again.".into());
        }
        Ok(())
    }
    fn proposed(&self, edits: &[Edit]) -> Result<Arc<Project>, String> {
        let mut p = (*self.original).clone();
        for edit in edits {
            p.apply(edit.clone()).map_err(|e| e.to_string())?;
        }
        p.check().map_err(|e| e.to_string())?;
        Ok(Arc::new(p))
    }
    pub fn apply(&self, s: &mut Studio) -> Result<(), String> {
        if s.locked()
            || s.timeline.drag.is_some()
            || s.canvas.drag.is_some()
            || s.mixing_draft.is_some()
            || s.media.importer.waiting > 0
        {
            return Err("Finish editing or importing before applying the kit.".into());
        }
        self.verify(s)?;
        let edits = self.edits();
        if edits.is_empty() && self.selected_font().is_none() {
            return Err("Select a change to apply.".into());
        }
        let proposed = self.proposed(&edits)?;
        if !s.projects.verify_trust_folder() {
            return Err("Project folder changed. Reopen the project before applying a kit.".into());
        }
        if let Some(logo) = self.selected_logo() {
            logo.commit(&self.files)?;
        }
        if let Some(font) = self.selected_font() {
            font::commit(font, &self.files)?;
            emotion_render::check_fonts(&proposed, &self.files).map_err(|e| e.to_string())?;
        }
        if !edits.is_empty() {
            s.edit("Apply brand", edits);
        }
        if *s.history.project() != proposed {
            return Err("Could not apply the reviewed changes.".into());
        }
        Ok(())
    }
    fn selected_logo(&self) -> Option<&Logo> {
        self.logo
            .as_ref()
            .filter(|l| self.rows[l.row].selected && !self.rows[l.row].kept)
    }
    pub fn preview(&self, s: &Studio, frame: u32) -> Result<(Pixels, Pixels), String> {
        self.verify(s)?;
        self.render(frame)
    }
    fn render(&self, frame: u32) -> Result<(Pixels, Pixels), String> {
        let after = self.proposed(&self.edits())?;
        if frame >= after.duration || frame >= self.original.duration {
            return Err("Frame outside video.".into());
        }
        let mut files = self.files.clone();
        let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let new_logo = self
            .selected_logo()
            .filter(|logo| self.original.asset(&logo.asset.id).is_none());
        if new_logo.is_some() || self.selected_font().is_some() {
            // Reference existing media without copying the user's entire video library.
            files.assets = temp.path().to_owned();
            for a in &self.original.assets {
                #[cfg(unix)]
                std::os::unix::fs::symlink(self.files.asset(a), files.asset(a))
                    .map_err(|e| e.to_string())?;
                #[cfg(not(unix))]
                std::fs::hard_link(self.files.asset(a), files.asset(a))
                    .map_err(|e| e.to_string())?;
            }
            self.stage_fonts(&files)?;
            if let Some(logo) = new_logo {
                logo.commit(&files)?;
            }
        }
        let files = Arc::new(files);
        let mut renderer = emotion_render::FrameRender::new().map_err(|e| e.to_string())?;
        let mut draw = |p: &Arc<Project>| {
            let mut pic = renderer
                .with_project(p, &files, 0.5, |f| f.render(frame, true))
                .map_err(|e| e.to_string())?;
            for px in pic.bgra.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            Ok::<_, String>(Pixels::from_rgba(pic.width, pic.height, pic.bgra))
        };
        Ok((draw(&self.original)?, draw(&after)?))
    }
}
