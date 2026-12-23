use super::{Edit, Files, Item, Review, Row, Store};
use emotion_project::{Asset, Clip, Content, Media, Track};
use sha2::{Digest, Sha256};
use std::{fs, io::Write};

pub(super) struct Logo {
    pub row: usize,
    pub asset: Asset,
    bytes: Vec<u8>,
}

impl Logo {
    fn matches_file(&self, files: &Files) -> Result<(), String> {
        let path = files.asset(&self.asset);
        let msg = "The logo in the project is missing or has changed. Check the file first.";
        let meta = path.symlink_metadata().map_err(|_| msg)?;
        if !meta.is_file()
            || meta.len() != self.bytes.len() as u64
            || fs::read(path).map_err(|_| msg)? != self.bytes
        {
            return Err(msg.into());
        }
        Ok(())
    }

    // A content-addressed asset survives undo. Never overwrite an existing file.
    pub fn commit(&self, files: &Files) -> Result<(), String> {
        if !files.assets.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err("Project assets folder is unavailable.".into());
        }
        let path = files.asset(&self.asset);
        if path.exists() {
            return self.matches_file(files);
        }
        let mut staged =
            tempfile::NamedTempFile::new_in(&files.assets).map_err(|e| e.to_string())?;
        staged.write_all(&self.bytes).map_err(|e| e.to_string())?;
        staged.as_file().sync_all().map_err(|e| e.to_string())?;
        staged.persist_noclobber(path).map_err(|e| e.to_string())?;
        Ok(())
    }
}

impl Review {
    pub(super) fn inspect_logo(
        &mut self,
        store: &Store,
        kit_id: &str,
        item: &Item,
        check: bool,
        target: impl Fn(&Clip) -> bool,
    ) -> Result<(), String> {
        let path = store.logo(kit_id, &item.logo)?;
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        if format!("{:x}", Sha256::digest(&bytes)) != item.logo {
            return Err("Logo changed. Review again.".into());
        }
        // Same 8-byte prefix as Library::import. Verify complete data on reuse.
        let id = item.logo[..16].to_owned();
        let pix = tiny_skia::Pixmap::decode_png(&bytes).map_err(|e| e.to_string())?;
        let media = Media::Image {
            width: pix.width(),
            height: pix.height(),
        };
        let p = &self.original;
        let mut edits = vec![];
        let existing = p.asset(&id);
        let asset = if let Some(a) = existing {
            if a.media != media {
                return Err("Logo does not match this project's media.".into());
            }
            a.clone()
        } else {
            let a = Asset {
                id: id.clone(),
                file: format!("{id}.png"),
                name: format!("{}.png", item.name),
                media,
            };
            if p.assets
                .iter()
                .any(|old| old.file.eq_ignore_ascii_case(&a.file))
            {
                return Err("Logo filename is in use.".into());
            }
            edits.push(Edit::AddAsset { asset: a.clone() });
            a
        };
        let logo = Logo {
            row: self.rows.len(),
            asset,
            bytes,
        };
        if existing.is_some() {
            logo.matches_file(&self.files)?;
        }
        let [cw, ch] = p.size.pixels().map(|x| x as f32);
        let aspect = pix.width() as f32 / pix.height() as f32;
        let width = item
            .width
            .map_or_else(|| (cw * 0.15).min(ch * 0.15 * aspect), |v| v * cw);
        let height = width / aspect;
        let [x, y] = item.position.map_or([cw * 0.05, ch * 0.05], |[a, b]| {
            [a * cw - width / 2., b * ch - height / 2.]
        });
        if x < -0.01 || y < -0.01 || x + width > cw + 0.01 || y + height > ch + 0.01 {
            return Err("Logo would be clipped. Change its width or position.".into());
        }
        let content = Content::Image {
            asset: id.clone(),
            x,
            y,
            width,
            height,
        };
        let start = self.span.start;
        let end = self.span.end;
        let at = format!("{} · frames {start}–{}", item.name, end - 1);
        let mut overlaps = p.uses(&id).filter(|c| c.start < end && c.end() > start);
        let original = overlaps.next();
        let key = super::fingerprint(&(p.size, p.fps, original, &content, start, end))?;
        let action = if let Some(c) = original {
            if !target(c) {
                self.notes.push(format!(
                    "{at} · logo outside the selected clips or track. Select the logo to change it."
                ));
                return Ok(());
            }
            if overlaps.next().is_some() || c.start != start || c.end() != end {
                self.notes.push(format!(
                    "{at} · existing logo overlaps this interval. Review timing manually."
                ));
                return Ok(());
            }
            if p.tracks
                .iter()
                .any(|t| t.id == c.track && (t.hidden || t.locked))
            {
                self.notes
                    .push(format!("{at} · existing logo on hidden or locked track."));
                return Ok(());
            }
            if c.content == content {
                self.notes
                    .push(format!("{at} · logo and base placement match."));
                return Ok(());
            }
            edits.push(Edit::SetContent {
                clip: c.id.clone(),
                content,
            });
            "Reposition logo"
        } else {
            let track = p.free_ids("track").next().unwrap();
            edits.push(Edit::AddTrack {
                track: Track {
                    id: track.clone(),
                    name: "Brand logo".into(),
                    ..Default::default()
                },
                at: p.tracks.len(),
            });
            edits.push(Edit::Add {
                clip: Clip {
                    id: p.free_ids("clip").next().unwrap(),
                    track,
                    label: item.name.clone(),
                    content,
                    start,
                    duration: end - start,
                    fade: [0, 0],
                    motion: [[0., 0.]; 2],
                },
            });
            "Add logo"
        };
        self.logo = Some(logo);
        self.rows.push(Row {
            frame: start,
            label: format!("{action} · {at} · ({x:.0},{y:.0}) {width:.0}×{height:.0}"),
            selected: !check,
            kept: false,
            key,
            edits,
        });
        Ok(())
    }
}
