//! What the media panel, dropped files and the volume panel do.

use std::path::PathBuf;

use emotion_project::{Asset, Clip, Content, Edit, Layer, Media, Project, Spot, Track};
use rune::{FileDialogOptions, Tx};

use crate::actions::free_track_name;
use crate::browser::MediaSource;
use crate::canvas_actions::with;
use crate::cover_actions::is_picture;
use crate::importer::{Done, IMAGES, SOUNDS, Then, VIDEOS};
use crate::media::Held;
use crate::projects::count;
use crate::request::Attachment;
use crate::studio::Studio;
use crate::timeline::Landing;
use emotion_project::MediaFolders;

/// How long a picture stays, in seconds.
const STILL: u32 = 5;

impl Studio {
    // Bringing files in

    pub fn choose_media(&mut self, then: Then, tx: &mut Tx) {
        // Any file will do, so none is greyed out.
        let options = FileDialogOptions {
            title: "Import files".into(),
            confirm_label: Some("Import".into()),
            ..FileDialogOptions::default()
        };
        tx.open_files(options, move |s: &mut Studio, answer, _| match answer {
            Ok(files) => s.import(files.unwrap_or_default(), then.clone()),
            Err(error) => s.import_problem(&then, no_dialog(&error)),
        });
    }

    /// Asks for a file to show in the place of what a clip shows.
    pub fn replace_media(&mut self, clip: &str, tx: &mut Tx) {
        let Some(found) = self.history.project().clip(clip) else {
            return;
        };
        let options = FileDialogOptions {
            title: "Replace media".into(),
            confirm_label: Some("Replace".into()),
            ..FileDialogOptions::default()
        };
        let options = match found.content {
            Content::Audio { .. } => options.filter("Audio", &SOUNDS),
            _ => options.filter("Video and images", &[&VIDEOS[..], &IMAGES[..]].concat()),
        };
        let then = Then::Replace { clip: clip.into() };
        let project = self.projects.open.clone();
        tx.open_files(options, move |s: &mut Studio, answer, _| match answer {
            Ok(files) if s.projects.open == project => {
                let first = files.into_iter().flatten().take(1);
                s.import(first.collect(), then.clone());
            }
            Ok(_) => {}
            Err(error) => s.import_problem(&then, no_dialog(&error)),
        });
    }

    pub fn choose_media_folder(&mut self, tx: &mut Tx) {
        let project = self.projects.open.clone();
        tx.open_folder(
            FileDialogOptions::default(),
            move |s: &mut Studio, answer, _| match answer {
                Ok(Some(folder)) if s.projects.open == project => {
                    s.import(vec![folder], Then::Nothing);
                }
                Ok(_) => {}
                Err(error) => s.import_problem(&Then::Nothing, no_dialog(&error)),
            },
        );
    }

    /// Says why files did not come in, where it can be seen: in the chat if they were for the
    /// message, else in the Media panel, or in the header while that panel is away.
    fn import_problem(&mut self, then: &Then, problem: String) {
        if *then == Then::Mention {
            self.local_error(problem);
        } else if self.off_screen || self.panels.media_open && !self.review.focus {
            self.media.complain(problem);
        } else {
            self.projects.problem = Some(problem);
        }
    }

    /// Hidden files were let go of. Any others are taken.
    pub fn refuse_files(&mut self, files: &[PathBuf], then: &Then) {
        let name = files.first().and_then(|f| f.file_name());
        let name = name.unwrap_or_default().to_string_lossy();
        self.import_problem(
            then,
            format!("{name} is a hidden file, which may hold passwords or keys, so it stays out."),
        );
    }

    pub fn import(&mut self, files: Vec<PathBuf>, then: Then) {
        if files.is_empty() || self.locked() {
            return;
        }
        self.media.problem = None;
        let fps = self.history.project().fps;
        let project = self.projects.open.clone();
        let base = if self.media.browser.source == MediaSource::Project && then == Then::Nothing {
            self.media.browser.directory.clone().unwrap_or_default()
        } else {
            String::new()
        };
        self.media
            .importer
            .import(&project, fps, files, then, base, Default::default());
        self.finish_if_headless();
    }

    /// A snapshot shows the files, and what was made from them.
    fn finish_if_headless(&mut self) {
        if rune::is_headless() && !self.off_screen {
            for _ in 0..2 {
                self.media.importer.flush();
                self.poll_media();
            }
        }
    }

    /// Whether files are on their way into this project.
    pub fn is_importing(&self) -> bool {
        self.media.importer.is_importing(&self.projects.open)
    }

    /// Takes in what the importer finished. Returns whether something on screen changed.
    pub fn poll_media(&mut self) -> bool {
        let done: Vec<Done> = self.media.importer.done().collect();
        let news = !done.is_empty();
        for done in done {
            match done {
                Done::Imported {
                    project,
                    assets,
                    folders,
                    failed,
                    then,
                } => {
                    self.media.importer.arrived(&project);
                    // The user may have gone to another project meanwhile.
                    self.with_desk(&project, |s| s.take_in(assets, &failed, then, folders));
                }
                Done::Restored {
                    project,
                    asset,
                    same,
                } => {
                    self.media.importer.arrived(&project);
                    self.with_desk(&project, |s| s.is_back(&asset, same));
                }
                Done::Peaks { asset, peaks } => self.media.set_peaks(asset, peaks),
                Done::Light { asset, made } => {
                    if made && self.history.project().uses(&asset).next().is_some() {
                        self.pictures.strip.get_mut().invalidate();
                        self.engine.reload();
                        self.wait_if_headless(self.engine.frame());
                    }
                }
            }
        }
        news || self.media.importer.is_copying()
    }

    fn take_in(
        &mut self,
        assets: Vec<Asset>,
        failed: &[(String, String)],
        then: Then,
        imported: MediaFolders,
    ) {
        match failed {
            [] => {}
            [(name, why)] => {
                self.import_problem(&then, format!("Couldn't import {name}: {why}."));
            }
            [(name, why), rest @ ..] => {
                let others = count(rest.len() as u64, "other file");
                self.import_problem(
                    &then,
                    format!("Couldn't import {name} ({why}) and {others}."),
                );
            }
        }
        let restored: Vec<_> = assets
            .iter()
            .filter(|a| self.media.is_missing(&a.id))
            .filter_map(|a| self.history.project().asset(&a.id))
            .filter(|a| self.media.files.asset(a).is_file())
            .cloned()
            .collect();
        if !restored.is_empty() {
            self.refresh_restored(&restored);
        }
        let project = self.history.project();
        let mut known: std::collections::HashSet<_> =
            project.assets.iter().map(|a| a.id.as_str()).collect();
        let new: Vec<_> = assets
            .iter()
            .filter(|a| known.insert(&a.id))
            .cloned()
            .collect();
        for asset in &new {
            let fps = project.fps;
            self.media.importer.prepare(asset, &self.media.files, fps);
        }
        let ids: Vec<String> = assets.into_iter().map(|a| a.id).collect();
        let mut folders = project.folders.clone();
        for path in imported.paths {
            if folders.contains(MediaFolders::parent(&path)) {
                folders.paths.insert(path);
            }
        }
        for a in &new {
            if let Some(f) = imported.members.get(&a.id)
                && folders.contains(f)
            {
                folders.assign(&a.id, f);
            }
        }

        let mut edits: Vec<Edit> = new
            .into_iter()
            .map(|asset| Edit::AddAsset { asset })
            .collect();
        if folders != project.folders {
            edits.push(Edit::SetFolders(folders));
        }
        let mut clips = Vec::new();
        let mentions = then == Then::Mention;
        let mut layers = Vec::new();
        if then == Then::Cover && !ids.is_empty() {
            let draft = with(project, edits.clone());
            let mut cover = self.cover_now();
            for asset in ids
                .iter()
                .filter_map(|id| draft.asset(id))
                .filter(is_picture)
            {
                if let Some(content) = asset.content(draft.size.pixels()) {
                    layers.push(Layer::clip(&cover.add(content)));
                }
            }
            match layers.is_empty() {
                // A font is for the words on it.
                true if ids.iter().any(|id| draft.asset(id).is_some_and(is_font)) => {}
                true => self
                    .media
                    .complain("Only pictures can go on the cover.".into()),
                false => edits.push(Edit::SetCover(Some(cover))),
            }
        }
        if let Then::Generated(ref items) = then {
            if !failed.is_empty() {
                return;
            }
            match crate::ai::place(project, &ids, items, &mut edits) {
                Ok(selected) => clips = selected,
                Err(e) => {
                    self.media.complain(e);
                    return;
                }
            }
        }
        let used = matches!(then, Then::Add { .. } | Then::Cover);
        let mut swapped = false;
        let mut told = None;
        if let Then::Replace { clip } = &then {
            let draft = with(project, edits.clone());
            let asset = ids.first().and_then(|id| draft.asset(id));
            match asset.map(|a| emotion_project::template::swap(&draft, clip, a)) {
                Some(Ok((content, notes))) => {
                    edits.push(Edit::SetContent {
                        clip: clip.clone(),
                        content,
                    });
                    swapped = true;
                    if !notes.is_empty() {
                        let notes = notes.join(", ");
                        told = Some(format!("Replaced. Look at it: {notes}."));
                    }
                }
                Some(Err(why)) => told = Some(format!("Couldn't replace the clip: {why}.")),
                None => {}
            }
        }
        if let Then::Add { track, at } = &then {
            let at = *at;
            // Where a clip goes depends on those before it.
            let mut draft = Project::clone(project);
            for edit in edits.iter().cloned() {
                let _ = draft.apply(edit);
            }
            // Pictures follow each other, and so do sounds, under them. The track is for the kind
            // that comes first.
            let sounds = |id: &String| {
                let asset = draft.asset(id);
                asset.is_some_and(|a| matches!(a.media, Media::Audio { .. }))
            };
            let playable = |id: &&String| draft.asset(id).is_some_and(|a| a.media.is_playable());
            let ids: Vec<String> = ids.iter().filter(playable).cloned().collect();
            let kinds: Vec<usize> = ids.iter().map(|id| usize::from(sounds(id))).collect();
            let mut next = [at; 2];
            for (id, kind) in ids.iter().zip(&kinds) {
                let track = track.as_deref().filter(|track| {
                    *kind == kinds[0]
                        && draft.asset(id).is_some_and(|a| {
                            let end = next[*kind].saturating_add(length(a, &draft));
                            !draft.is_locked(track)
                                && draft.track_index(track).is_some()
                                && !draft.clips.iter().any(|c| {
                                    c.track == *track && c.start < end && c.end() > next[*kind]
                                })
                        })
                });
                let Some((clip, more)) = adding(&draft, id, track, next[*kind]) else {
                    continue;
                };
                for edit in more.iter().cloned() {
                    let _ = draft.apply(edit);
                }
                next[*kind] = draft.clip(&clip).map_or(at, Clip::end);
                edits.extend(more);
                clips.push(clip);
            }
        }
        if !edits.is_empty() {
            let label = match (layers.is_empty(), swapped) {
                (_, true) => "Replace media",
                (true, _) => "Import media",
                (false, _) => "Add a picture to the cover",
            };
            self.edit(label, edits);
        }
        if let Some(words) = told {
            self.import_problem(&then, words);
        }
        if !self.off_screen && self.media.browser.source != MediaSource::Catalog && !ids.is_empty()
        {
            let visible: std::collections::HashSet<_> = self.media_ids().into_iter().collect();
            self.media.browser.reset_selection();
            self.media
                .browser
                .selected
                .extend(ids.iter().filter(|id| visible.contains(*id)).cloned());
        }
        if mentions {
            self.attach_assets(&ids);
        }
        // A font that was let go of over the stage or the timeline is for the selected words. With
        // none selected it is only brought in.
        let font = |id: &&String| self.history.project().asset(id).is_some_and(is_font);
        if used
            && let Some(font) = ids.iter().find(font)
            && !self.selected_words().is_empty()
        {
            self.use_font(Some(font));
        }
        layers.retain(|id| self.on_cover() && self.shown().clip(id).is_some());
        if !layers.is_empty() {
            *self.cover.pick(&mut self.timeline) = layers.into_iter().collect();
        }
        if !clips.is_empty() {
            self.timeline.selected = clips.into_iter().collect();
            self.timeline.show_selected(self.history.project());
        }
    }

    // Using them

    /// Puts one of the project's pictures on the cover.
    pub fn add_cover_picture(&mut self, asset: &str) {
        if self.locked() {
            return;
        }
        let asset = self.history.project().asset(asset).cloned();
        if let Some(asset) = asset {
            self.take_in(vec![asset], &[], Then::Cover, MediaFolders::default());
        }
    }

    /// Puts an asset on the timeline, on a track or where there is room, and selects its clip.
    pub fn add_media(&mut self, asset: &str, track: Option<&str>, at: u32) {
        if self.locked() {
            return;
        }
        match self.history.project().asset(asset).map(|a| a.media) {
            Some(Media::Font) => return self.use_font(Some(asset)),
            Some(Media::Document) => {
                return self.media.complain(
                    "Documents can't go on the timeline. Add them to the chat instead.".into(),
                );
            }
            _ => {}
        }
        if let Some((clip, edits)) = adding(self.history.project(), asset, track, at) {
            self.edit("Add to timeline", edits);
            self.timeline.selected = [clip].into();
            self.timeline.show_selected(self.history.project());
        }
    }

    pub fn add_media_at_playhead(&mut self, asset: &str) {
        self.add_media(asset, None, self.timeline.playhead());
    }

    /// The text elements selected on the stage or the timeline.
    pub(crate) fn selected_words(&self) -> Vec<&Clip> {
        let project = self.shown();
        let clips = self.picked().iter().filter_map(|id| project.clip(id));
        clips.filter(|c| c.content.text().is_some()).collect()
    }

    /// Writes the selected text in an imported font, or in the app's own.
    pub fn use_font(&mut self, asset: Option<&str>) {
        self.write_words_in(Vec::new(), asset);
    }

    /// The same with fonts that come into the project in the same step.
    pub(crate) fn write_words_in(&mut self, new: Vec<Asset>, asset: Option<&str>) {
        if self.locked() {
            return;
        }
        let project = self.history.project();
        let found = new.iter().find(|a| Some(a.id.as_str()) == asset);
        let asset = found.or_else(|| project.asset(asset?));
        let written = font_edits(&self.selected_words(), asset, &self.projects.files());
        let (words, told) = match written {
            Ok(written) => written,
            Err(problem) => return self.import_problem(&Then::Nothing, problem),
        };
        let mut edits: Vec<Edit> = new
            .into_iter()
            .map(|asset| Edit::AddAsset { asset })
            .collect();
        if self.on_cover() && !words.is_empty() {
            let mut cover = self.cover_now();
            cover.layers = Layer::of_scene(&with(self.shown(), words));
            edits.push(Edit::SetCover(Some(cover)));
        } else {
            edits.extend(words);
        }
        if !edits.is_empty() {
            self.edit("Change font", edits);
        }
        if let Some(told) = told {
            self.import_problem(&Then::Nothing, told);
        }
    }

    pub fn request_delete(&mut self) {
        self.delete_selected_media(false);
    }

    pub fn confirm_delete(&mut self) {
        self.delete_selected_media(true);
    }

    fn delete_selected_media(&mut self, confirmed: bool) {
        let ids: Vec<_> = self.media.browser.selected.iter().cloned().collect();
        if ids.is_empty() || self.locked() || self.media.browser.source != MediaSource::Project {
            return;
        }
        let p = self.history.project();
        if ids
            .iter()
            .any(|id| p.uses(id).any(|c| p.is_locked(&c.track)))
        {
            self.media
                .complain("Unlock the tracks that use this media first.".into());
            return;
        }
        if p.used_assets()
            .any(|a| self.media.browser.selected.contains(a))
            && (!confirmed || ids != self.media.browser.confirm)
        {
            self.media.browser.confirm = ids;
            return;
        }
        self.edit(
            "Delete media",
            ids.into_iter().map(|asset| Edit::RemoveAsset { asset }),
        );
        self.media.browser.reset_selection();
    }

    /// Asks for the file of an asset that is gone.
    pub fn find_media(&mut self, asset: &str, tx: &mut Tx) {
        let Some(asset) = self.history.project().asset(asset).cloned() else {
            return;
        };
        let options = FileDialogOptions {
            title: format!("Locate {}", asset.name),
            confirm_label: Some("Choose".into()),
            ..FileDialogOptions::default()
        };
        tx.open_file(options, move |s: &mut Studio, answer, _| match answer {
            Ok(Some(file)) => s.put_back(&asset, file),
            Ok(None) => {}
            Err(error) => s.import_problem(&Then::Nothing, no_dialog(&error)),
        });
    }

    /// Only the same file can take the place of one that is gone: the clips rely on its length.
    fn put_back(&mut self, asset: &Asset, file: PathBuf) {
        self.media.problem = None;
        let project = &self.projects.open;
        self.media.importer.restore(project, asset, file);
        self.finish_if_headless();
    }

    fn is_back(&mut self, asset: &Asset, same: Result<bool, String>) {
        match same {
            Err(error) => {
                return self
                    .media
                    .complain(format!("Couldn't read the file: {error}."));
            }
            Ok(false) => {
                return self.media.complain(format!(
                    "This isn't the same file as the missing {}, so it can't replace it.",
                    asset.name
                ));
            }
            Ok(true) => {}
        }
        self.refresh_restored(std::slice::from_ref(asset));
    }
    fn refresh_restored(&mut self, assets: &[Asset]) {
        let project = self.history.project().clone();
        for asset in assets {
            self.media
                .importer
                .prepare(asset, &self.media.files, project.fps);
            if !self.off_screen {
                self.pictures.forget(&asset.id);
            }
        }
        self.media.look_for(&project);
        if self.off_screen {
            return;
        }
        self.media.browser.invalidate();
        self.pictures.want(&project, &self.media.files);
        self.engine.reload();
    }

    // Dragging one

    pub fn drag_media(&mut self, asset: &str, at: [f32; 2], free: bool) {
        let project = self.history.project();
        let (length, content) = if let Some(a) = self.browsing_asset(asset) {
            let fps = self
                .media
                .browser
                .index
                .items
                .get(asset)
                .filter(|_| self.media.browser.source == MediaSource::Library)
                .map_or(project.fps, |i| i.fps);
            let len = a.media.frames().map_or(STILL * project.fps, |n| {
                (n as f64 * project.fps as f64 / fps as f64).round() as u32
            });
            (len, a.content(project.size.pixels()))
        } else if let Some(v) = self.media.browser.variant(asset) {
            (v.duration(project.fps), None)
        } else {
            return;
        };
        // Fonts and documents become no clip, so no place for one is shown.
        let playable = self
            .browsing_asset(asset)
            .is_none_or(|a| a.media.is_playable());
        self.media.landing = playable
            .then(|| {
                self.timeline
                    .land(at, length, free, content.as_ref(), project)
            })
            .flatten();
        self.media.held = Some(Held {
            asset: asset.into(),
            at,
        });
    }

    /// Lets go of it: over the timeline it becomes a clip, and over the preview too, at the
    /// playhead. Returns whether it did.
    pub fn drop_media(&mut self) -> bool {
        let Some(held) = self.media.held.take() else {
            return false;
        };
        if let Some(landing) = self.media.landing.take() {
            self.use_media(
                self.dragged_ids(&held.asset),
                Then::Add {
                    track: on(&landing).map(str::to_owned),
                    at: landing.start,
                },
            );
            return true;
        }
        let over = self.is_over_stage(held.at) || self.files_landing(held.at, true).is_some();
        if over {
            self.use_media(self.dragged_ids(&held.asset), self.onto_stage());
        }
        if !over
            && self.media.browser.source == MediaSource::Project
            && let Some(target) = self.media.browser.folder_at(held.at)
        {
            self.move_files(&self.dragged_ids(&held.asset), &target);
            return true;
        }
        over
    }

    /// What becomes of files let go of over the stage.
    fn onto_stage(&self) -> Then {
        match self.on_cover() {
            true => Then::Cover,
            false => Then::Add {
                track: None,
                at: self.timeline.playhead(),
            },
        }
    }

    pub fn cancel_media(&mut self) {
        (self.media.held, self.media.landing) = (None, None);
    }

    /// Follows files dragged in from another app. They are not read before they are dropped, so
    /// only the place is known.
    pub fn files_over(&mut self, at: [f32; 2], free: bool) {
        self.media.landing = self.files_landing(at, free);
    }

    /// Focus mode hides the timeline, which still remembers where it was.
    fn files_landing(&self, at: [f32; 2], free: bool) -> Option<Landing> {
        if self.review.focus {
            return None;
        }
        let project = self.history.project();
        self.timeline.land(at, 0, free, None, project)
    }

    /// Imports files and attaches them to the message being typed.
    pub fn drop_files_on_chat(&mut self, files: &[PathBuf]) {
        self.media.dropping_on_chat = false;
        self.chat.local.notice = None;
        self.import(files.to_vec(), Then::Mention);
    }

    pub fn drop_files(&mut self, files: &[PathBuf], at: Option<[f32; 2]>, free: bool) {
        let landing = at.and_then(|at| self.files_landing(at, free));
        (self.media.landing, self.media.dropping) = (None, false);
        let then = match landing {
            Some(landing) => Then::Add {
                track: on(&landing).map(str::to_owned),
                at: landing.start,
            },
            None if at.is_some_and(|at| self.is_over_stage(at)) => self.onto_stage(),
            None => Then::Nothing,
        };
        self.import(files.to_vec(), then);
    }

    // Volume and fades

    /// The only selected clip.
    pub fn selected_clip(&self) -> Option<&Clip> {
        let id = self.timeline.selected.first()?;
        let one = self.timeline.selected.len() == 1;
        self.history.project().clip(id).filter(|_| one)
    }

    pub fn cancel_mix(&mut self) {
        if self.mixing_draft.take().is_some() {
            self.try_out(self.history.project().clone());
        }
    }

    /// Changes the volume or the fades of the selected clip. Until `done` it is only tried out.
    pub fn mix(&mut self, done: bool, change: impl FnOnce(&mut Clip)) {
        let project = self.history.project().clone();
        let Some(clip) = self.selected_clip() else {
            return;
        };
        let label = match clip.content.scene() {
            Some(_) => "Adjust scene",
            None => "Adjust volume and fades",
        };
        let mut changed = clip.clone();
        change(&mut changed);
        let id = || clip.id.clone();
        let edits = [
            Edit::SetContent {
                clip: id(),
                content: changed.content,
            },
            Edit::SetFade {
                clip: id(),
                fade: changed.fade,
            },
        ];
        if done {
            if self.mixing_draft.take().is_some() && changed_nothing(&project, &edits) {
                return self.try_out(project);
            }
            return self.edit(label, edits);
        }
        let mut draft = Project::clone(&project);
        if edits.into_iter().all(|edit| draft.apply(edit).is_ok()) {
            self.mixing_draft = draft.clip(&changed.id).cloned();
            self.try_out(std::sync::Arc::new(draft));
        }
    }
}

fn changed_nothing(project: &Project, edits: &[Edit]) -> bool {
    let mut draft = Project::clone(project);
    let made = edits.iter().all(|e| draft.apply(e.clone()).is_ok());
    !made || draft == *project
}

/// Writes clips in an imported font, or in the app's own. It also says what the font cannot write:
/// that looks odd, but who picked it may want it for the other letters.
fn font_edits(
    words: &[&Clip],
    asset: Option<&Asset>,
    files: &emotion_project::Files,
) -> Result<(Vec<Edit>, Option<String>), String> {
    if words.is_empty() {
        return Err("Select the text to write in this font first.".into());
    }
    let hash = asset.and_then(Asset::font);
    let mut told = None;
    if let Some(hash) = hash {
        let path = files.font(hash).map_err(|e| e.to_string())?;
        let font = emotion_render::ProjectFont::read(&path, hash)?;
        let text: String = words.iter().filter_map(|c| c.content.text()).collect();
        told = crate::fonts::lacks(&font, &text);
    }
    let edits = words.iter().filter(|c| c.content.font() != hash);
    let edits = edits.map(|clip| {
        let mut content = clip.content.clone();
        content.set_font(hash);
        Edit::SetContent {
            clip: clip.id.clone(),
            content,
        }
    });
    Ok((edits.collect(), told))
}

fn is_font(asset: &Asset) -> bool {
    asset.media == Media::Font
}

/// The track something lands on. `None` is a new one, or wherever there is room.
fn on(landing: &Landing) -> Option<&str> {
    match &landing.spot {
        Spot::On(track) => Some(track.as_str()),
        Spot::New(_) => None,
    }
}

pub(crate) fn length(asset: &Asset, project: &Project) -> u32 {
    let still = STILL * project.fps;
    asset.media.frames().unwrap_or(still).max(1)
}

/// The id of a new clip with an asset, and the edits that make it.
pub(crate) fn adding(
    project: &Project,
    asset: &str,
    track: Option<&str>,
    at: u32,
) -> Option<(String, Vec<Edit>)> {
    let asset = project.asset(asset)?;
    let content: Content = asset.content(project.size.pixels())?;
    let duration = length(asset, project);
    let spot = match track {
        Some(track) => Spot::On(track.into()),
        None => project.spot(&content, at..at.saturating_add(duration)),
    };
    let mut edits = Vec::new();
    let track = match spot {
        Spot::On(track) => track,
        Spot::New(at) => {
            let id = project.free_ids("track").next()?;
            let track = Track {
                id: id.clone(),
                name: free_track_name(project),
                ..Track::default()
            };
            edits.push(Edit::AddTrack { track, at });
            id
        }
    };
    let id = project.free_ids("clip").next()?;
    let name = std::path::Path::new(&asset.name).file_stem();
    edits.push(Edit::Add {
        clip: Clip {
            id: id.clone(),
            track,
            label: name.unwrap_or_default().to_string_lossy().into_owned(),
            start: at,
            duration,
            content,
            motion: [[0.0; 2]; 2],
            fade: [0, 0],
        },
    });
    Some((id, edits))
}

impl Studio {
    pub(crate) fn attach(&mut self, a: Attachment) {
        if !self.chat.attachments.contains(&a) {
            self.chat.attachments.push(a);
        }
        self.set_open(crate::layout::Panel::Chat, true);
        self.chat.composer.focused = true;
    }
    pub(crate) fn attach_assets(&mut self, ids: &[String]) {
        for id in ids {
            if let Some(a) = self.history.project().asset(id) {
                self.attach(Attachment::Asset {
                    id: id.clone(),
                    name: a.name.clone(),
                });
            }
        }
        self.save_chats();
    }
    fn dragged_ids(&self, id: &str) -> Vec<String> {
        if self.media.browser.selected.contains(id) {
            self.media_ids()
                .into_iter()
                .filter(|id| self.media.browser.selected.contains(id))
                .collect()
        } else {
            vec![id.into()]
        }
    }
    pub fn use_selection(&mut self, then: Then) {
        let ids = self
            .media_ids()
            .into_iter()
            .filter(|id| self.media.browser.selected.contains(id))
            .collect();
        self.use_media(ids, then);
    }
    pub fn use_media(&mut self, ids: Vec<String>, then: Then) {
        if ids.is_empty() {
            return;
        }
        let p = self.history.project();
        match self.media.browser.source {
            MediaSource::Catalog => {
                let Some(v) = self.media.browser.variant(&ids[0]) else {
                    return;
                };
                if then == Then::Mention {
                    self.attach(Attachment::Preset {
                        id: v.key(),
                        name: v.name(),
                        layers: v.clips(p.size, p.fps),
                        background: v.background(),
                    });
                } else if let Then::Add { at, .. } = then {
                    if self.chat.is_working() {
                        self.locked();
                        return;
                    }
                    let (edits, clips) = v.insert(p, at);
                    self.edit("Insert design", edits);
                    self.timeline.selected = clips.into_iter().collect();
                    self.timeline.show_selected(self.history.project());
                } else {
                    if then == Then::Cover {
                        self.media
                            .complain("Designs go on the timeline, not on the cover.".into());
                    }
                    return;
                }
                *self
                    .media
                    .browser
                    .used
                    .entry(v.preset.id.into())
                    .or_default() += 1;
                self.remember("catalog-usage", &self.media.browser.used.clone());
            }
            MediaSource::Library => {
                if self.chat.is_working() {
                    self.locked();
                    return;
                }
                // Reusing local media should never hash and probe the original again.
                if ids
                    .iter()
                    .all(|id| p.asset(id).is_some() && !self.media.is_missing(id))
                {
                    let assets = ids.iter().filter_map(|id| p.asset(id).cloned()).collect();
                    return self.take_in(assets, &[], then, MediaFolders::default());
                }
                let mut paths = Vec::new();
                let mut expected = std::collections::HashMap::new();
                for id in ids {
                    let Some(item) = self.media.browser.index.items.get(&id) else {
                        continue;
                    };
                    let path = self
                        .projects
                        .library()
                        .files(&item.sources[0].0)
                        .asset(&item.asset);
                    expected.insert(path.clone(), p.asset(&id).unwrap_or(&item.asset).clone());
                    paths.push(path);
                }
                self.media.importer.import(
                    &self.projects.open,
                    p.fps,
                    paths,
                    then,
                    String::new(),
                    expected,
                );
                self.finish_if_headless();
            }
            MediaSource::Project => {
                if ids.iter().any(|id| self.media.is_missing(id)) {
                    self.media
                        .complain("Locate missing files before using them.".into());
                    return;
                }
                if then == Then::Mention {
                    return self.attach_assets(&ids);
                }
                if self.locked() {
                    return;
                }
                if ids.len() == 1
                    && matches!(then,Then::Add{track:None,at} if at==self.timeline.playhead())
                {
                    self.add_media_at_playhead(&ids[0]);
                    return;
                }
                let assets = ids
                    .iter()
                    .filter_map(|id| self.history.project().asset(id).cloned())
                    .collect();
                self.take_in(assets, &[], then, MediaFolders::default());
            }
        }
    }
}

fn no_dialog(error: &impl std::fmt::Display) -> String {
    tracing::warn!(%error, "no file dialog");
    format!("Couldn't open the file dialog: {error}.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_asset_becomes_a_clip_of_its_length() {
        let mut project = Project::new("x");
        let asset = |id: &str, media| Asset {
            id: id.into(),
            name: format!("{id}.part.mp4"),
            file: format!("{id}.mp4"),
            media,
        };
        project.assets = vec![
            asset("song", Media::Audio { frames: 900 }),
            asset(
                "photo",
                Media::Image {
                    width: 100,
                    height: 100,
                },
            ),
        ];
        for (id, frames) in [("song", 900), ("photo", 150)] {
            let (clip, edits) = adding(&project, id, None, 30).unwrap();
            for edit in edits {
                project.apply(edit).unwrap();
            }
            let clip = project.clip(&clip).unwrap();
            assert_eq!((clip.start, clip.duration), (30, frames));
            assert_eq!(clip.label, format!("{id}.part"));
        }
        // Over each other, not in each other's way.
        assert_ne!(project.clips[0].track, project.clips[1].track);
        assert!(adding(&project, "gone", None, 0).is_none());
    }

    #[test]
    fn text_takes_a_font_and_tells_which_letters_it_lacks() {
        let folder = tempfile::tempdir().unwrap();
        let library = emotion_library::Library::open(folder.path().join("library")).unwrap();
        let id = library.create(&Project::new("x")).unwrap();
        let files = library.files(&id);
        let inter = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../render/assets/Inter-Medium.ttf");
        let font = crate::importer::import(&library, &id, 30, &inter, None).unwrap();
        // Another file with the same names inside.
        let clash = folder.path().join("Other.ttf");
        let mut bytes = std::fs::read(&inter).unwrap();
        bytes.extend([0; 4]);
        std::fs::write(&clash, bytes).unwrap();
        let clash = crate::importer::import(&library, &id, 30, &clash, None).unwrap();

        let mut project = Project::demo();
        project.assets = vec![font.clone(), clash.clone()];
        let project = std::sync::Arc::new(project);
        let title = project.clip("title").unwrap();
        let (edits, told) = font_edits(&[title], Some(&font), &files).unwrap();
        assert_eq!(told, None);
        let after = with(&project, edits);
        let written = after.clip("title").unwrap();
        assert_eq!(written.content.font(), font.font());
        let count = |words: &Clip, font| font_edits(&[words], font, &files).unwrap().0.len();
        // Nothing to do, back to the app's own, and another font of the same name.
        assert_eq!(count(written, Some(&font)), 0);
        assert_eq!(count(written, None), 1);
        assert_eq!(count(written, Some(&clash)), 1);
        assert!(font_edits(&[], Some(&font), &files).is_err());
        // It is the person who knows whether that is fine.
        let mut chinese = title.clone();
        chinese.content.set_text("Xin chào 漢");
        let (edits, told) = font_edits(&[&chinese], Some(&font), &files).unwrap();
        let told = told.unwrap();
        assert!(edits.len() == 1 && told.contains("“漢”"), "{told}");
    }
}
