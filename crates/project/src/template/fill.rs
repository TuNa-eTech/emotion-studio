//! From a template and new footage to a timeline.

use std::collections::BTreeSet;

use super::{
    Code, Follow, Framing, Kind, Length, Place, Report, Slot, Template, Value, Values, called,
    clock, moved,
};
use crate::{Asset, Clip, Content, Media, Project};

/// Part of a picture that may be outside the frame before somebody has to look.
const CROP: f32 = 0.25;
/// Most frames worth looking at.
const LOOKS: usize = 12;

/// A piece of a file in frames: first and length.
type Piece = [u32; 2];

/// Puts `values` into the slots of `template`, on the empty timeline of `base`. There is no
/// project if anything stops it. The files of the template's own assets are the caller's
/// business, and so is how wide the words are.
pub fn fill(base: &Project, template: &Template, values: &Values) -> (Option<Project>, Report) {
    let template = template.at(base.fps);
    let mut work = Work {
        base,
        frame: template.size.pixels(),
        report: Report {
            fps: base.fps,
            duration: template.duration,
            ..Report::default()
        },
        by: 0,
        clips: Vec::new(),
        looks: BTreeSet::new(),
        pieces: Vec::new(),
        total: 0,
    };
    let doc = work.run(&template, values);
    let mut report = work.report;
    report.look = thin(work.looks);
    match report.stops() {
        true => (None, report),
        false => (Some(doc), report),
    }
}

/// No more than [`LOOKS`], evenly over the video.
fn thin(looks: BTreeSet<u32>) -> Vec<u32> {
    let all: Vec<u32> = looks.into_iter().collect();
    match all.len() {
        0..=LOOKS => all,
        n => (0..LOOKS).map(|i| all[i * (n - 1) / (LOOKS - 1)]).collect(),
    }
}

struct Work<'a> {
    base: &'a Project,
    frame: [u32; 2],
    report: Report,
    /// How much longer the video gets.
    by: i64,
    clips: Vec<Clip>,
    looks: BTreeSet<u32>,
    /// The clips of each place, for the groups.
    pieces: Vec<(String, Vec<String>)>,
    total: u32,
}

impl Work<'_> {
    fn run(&mut self, template: &Template, values: &Values) -> Project {
        let base = self.base;
        if !base.clips.is_empty() || base.tracks.iter().any(|t| t.locked) {
            self.report.add(
                Code::TimelineUsed,
                "",
                "the timeline is not empty: a template needs a new project",
            );
        }
        for id in values.keys().filter(|id| template.slot(id).is_none()) {
            self.report
                .add(Code::SlotUnknown, id, "the template has no such slot");
        }
        let empty = Value::default();
        let given = |slot: &Slot| values.get(&slot.id).unwrap_or(&empty);
        // The main footage says how long everything else is.
        let main = template
            .main()
            .map(|slot| (slot, self.main(slot, given(slot), template.shortest)));
        if let Some((slot, Some(pieces))) = &main {
            let length: i64 = pieces.iter().map(|p| i64::from(p[1])).sum();
            self.by = length - i64::from(slot.places[0].clip.duration);
        }
        self.total = (i64::from(template.duration) + self.by).max(1) as u32;
        for kept in &template.kept {
            self.keep(template, &kept.clip, kept.follow);
        }
        for slot in &template.slots {
            let value = given(slot);
            let known = match &main {
                Some((m, pieces)) if m.id == slot.id => Some(pieces.clone()),
                _ => None,
            };
            self.slot(slot, value, known);
        }
        self.report.left = template
            .remake
            .iter()
            .map(|r| match r.clips {
                1 => r.name.clone(),
                n => format!("{}, {n} in the original", r.name),
            })
            .collect();
        self.document(template)
    }

    fn asset(&mut self, slot: &Slot, value: &Value) -> Option<Asset> {
        if value.text.is_some() {
            self.report
                .add(Code::WrongKind, &slot.id, "takes a file, not words");
            return None;
        }
        let Some(id) = value.asset.as_deref().filter(|id| !id.is_empty()) else {
            if !slot.optional {
                self.report
                    .add(Code::SlotEmpty, &slot.id, format!("needs {}", slot.name));
            }
            return None;
        };
        let Some(asset) = self.base.asset(id) else {
            self.report.add(
                Code::FileMissing,
                &slot.id,
                format!("{id:?} is not in the project's media"),
            );
            return None;
        };
        let fits = match slot.kind {
            Kind::Picture => asset.media.size().is_some(),
            Kind::Sound => matches!(asset.media, Media::Audio { .. }),
            Kind::Words => false,
        };
        if !fits {
            let words = match slot.kind {
                Kind::Sound => format!("{:?} is not a sound file", asset.name),
                _ => format!("{:?} is not a video or a picture", asset.name),
            };
            self.report.add(Code::WrongKind, &slot.id, words);
            return None;
        }
        if slot.sound && slot.kind == Kind::Picture && !asset.media.has_sound() {
            self.report.add(
                Code::NoSound,
                &slot.id,
                format!("{:?} has no sound, the old footage had", asset.name),
            );
        }
        Some(asset.clone())
    }

    /// The chosen parts of a file in frames, or the whole file.
    fn parts(&mut self, slot: &Slot, value: &Value, media: Media) -> Option<Vec<Piece>> {
        let fps = self.base.fps;
        let Some(frames) = media.frames() else {
            // A picture is there as long as it is asked for.
            let seconds: f64 = value.parts.iter().map(|[a, b]| b - a).sum();
            let length = (seconds * f64::from(fps)).round();
            return Some(match length.is_finite() && length >= 1.0 {
                true => vec![[0, length.min(f64::from(u32::MAX / 4)) as u32]],
                false => Vec::new(),
            });
        };
        if value.parts.is_empty() {
            return Some(vec![[0, frames]]);
        }
        let mut pieces = Vec::new();
        for [from, to] in &value.parts {
            let first = (from * f64::from(fps)).round();
            let last = (to * f64::from(fps)).round();
            // A file's length is rounded to frames too.
            let inside = first >= 0.0 && last <= f64::from(frames) + 1.0;
            if !(inside && last > first) {
                self.report.add(
                    Code::PartOutside,
                    &slot.id,
                    format!(
                        "part {from}–{to} s does not work, the file goes from 0 to {:.1} s",
                        f64::from(frames) / f64::from(fps)
                    ),
                );
                return None;
            }
            let (first, last) = (first as u32, (last as u32).min(frames));
            if last > first {
                pieces.push([first, last - first]);
            }
        }
        Some(pieces)
    }

    fn main(&mut self, slot: &Slot, value: &Value, shortest: u32) -> Option<Vec<Piece>> {
        let asset = self.asset(slot, value)?;
        let mut pieces = self.parts(slot, value, asset.media)?;
        if pieces.is_empty() {
            pieces.push([0, slot.places[0].clip.duration]);
        }
        let length: u32 = pieces.iter().map(|p| p[1]).sum();
        if length < shortest {
            self.short(slot, length, shortest, "at least ");
            return None;
        }
        Some(pieces)
    }

    fn short(&mut self, slot: &Slot, has: u32, needs: u32, least: &str) {
        let seconds = |frames: u32| f64::from(frames) / f64::from(self.base.fps);
        let words = format!(
            "{:.1} s of footage, needs {least}{:.1} s: {:.1} s are missing",
            seconds(has),
            seconds(needs),
            seconds(needs - has)
        );
        self.report.add(Code::FootageShort, &slot.id, words);
    }

    /// Cuts the parts to `needs` frames, from the end.
    fn cut(
        &mut self,
        slot: &Slot,
        mut pieces: Vec<Piece>,
        media: Media,
        needs: u32,
    ) -> Option<Vec<Piece>> {
        let Some(frames) = media.frames() else {
            return Some(vec![[0, needs]]);
        };
        let has: u32 = pieces.iter().map(|p| p[1]).sum();
        let mut left = needs;
        pieces.retain_mut(|piece| {
            piece[1] = piece[1].min(left);
            left -= piece[1];
            piece[1] > 0
        });
        // Seconds were rounded: a frame for each part may be taken from what follows it.
        if left > 0
            && left as usize <= pieces.len()
            && let Some(last) = pieces.last_mut()
            && last[0] + last[1] + left <= frames
        {
            last[1] += left;
            left = 0;
        }
        if left == 0 {
            return Some(pieces);
        }
        if slot.kind == Kind::Sound && !pieces.is_empty() {
            self.report.add(
                Code::MusicShort,
                &slot.id,
                format!(
                    "the sound ends {:.1} s early",
                    f64::from(left) / f64::from(self.base.fps)
                ),
            );
            return Some(pieces);
        }
        self.short(slot, has, needs, "");
        None
    }

    /// Where a place is now. Says so if it cannot be.
    fn time(&mut self, at: &str, clip: &Clip, follow: Follow) -> Option<(u32, u32)> {
        let (start, duration) = moved(clip, follow, self.by);
        if start < 0 || duration < 1 {
            self.report.add(
                Code::ClipsMeet,
                at,
                "has no room left in a video this short",
            );
            return None;
        }
        Some((start as u32, duration as u32))
    }

    fn slot(&mut self, slot: &Slot, value: &Value, known: Option<Option<Vec<Piece>>>) {
        if slot.kind == Kind::Words {
            self.words(slot, value);
            return;
        }
        let main = known.is_some();
        // What is wrong with the main footage has been said.
        let asset = match main {
            true => value
                .asset
                .as_deref()
                .and_then(|id| self.base.asset(id))
                .cloned(),
            false => self.asset(slot, value),
        };
        let Some(asset) = asset else {
            return;
        };
        let Some(pieces) = known.unwrap_or_else(|| self.parts(slot, value, asset.media)) else {
            return;
        };
        if value
            .focus
            .is_some_and(|f| f.iter().any(|n| !(0.0..=1.0).contains(n)))
        {
            self.report.add(
                Code::Invalid,
                &slot.id,
                "focus is two numbers from 0 to 1, from the left and from the top",
            );
            return;
        }
        for place in &slot.places {
            let Some((start, duration)) = self.time(&slot.id, &place.clip, place.follow) else {
                continue;
            };
            let pieces = match main {
                true => Some(pieces.clone()),
                false => self.cut(slot, pieces.clone(), asset.media, duration),
            };
            if let Some(pieces) = pieces {
                self.show(slot, value, place, &asset, start, &pieces);
            }
        }
    }

    fn show(
        &mut self,
        slot: &Slot,
        value: &Value,
        place: &Place,
        asset: &Asset,
        start: u32,
        pieces: &[Piece],
    ) {
        let [x, y, width, height] = self.framed(slot, value, place, asset.media);
        let volume = place.clip.content.volume().unwrap_or(1.0);
        let whole: u32 = pieces.iter().map(|p| p[1]).sum();
        let mut names = Vec::new();
        let mut done = 0;
        for (n, [from, duration]) in pieces.iter().copied().enumerate() {
            let content = match asset.media {
                Media::Image { .. } => Content::Image {
                    asset: asset.id.clone(),
                    x,
                    y,
                    width,
                    height,
                },
                Media::Video { .. } => Content::Video {
                    asset: asset.id.clone(),
                    x,
                    y,
                    width,
                    height,
                    from,
                    volume,
                },
                Media::Audio { .. } => Content::Audio {
                    asset: asset.id.clone(),
                    from,
                    volume,
                },
                // No slot takes one.
                Media::Font | Media::Document => return,
            };
            let [fade_in, fade_out] = place.clip.fade;
            let at = |frame: u32| {
                let [a, b] = place.clip.motion;
                let t = frame as f32 / whole.saturating_sub(1).max(1) as f32;
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            };
            let (first, last) = (n == 0, n + 1 == pieces.len());
            let id = match n {
                0 => place.clip.id.clone(),
                n => self.free(&place.clip.id, n + 1),
            };
            names.push(id.clone());
            self.clips.push(Clip {
                id,
                track: place.clip.track.clone(),
                label: slot.name.clone(),
                start: start + done,
                duration,
                content,
                motion: [
                    if first {
                        place.clip.motion[0]
                    } else {
                        at(done)
                    },
                    if last {
                        place.clip.motion[1]
                    } else {
                        at(done + duration - 1)
                    },
                ],
                fade: [
                    if first { fade_in } else { 0 },
                    if last { fade_out } else { 0 },
                ],
            });
            if asset.media.size().is_some() {
                self.looks.insert(start + done + duration / 2);
                if !first {
                    self.looks.insert(start + done);
                }
            }
            done += duration;
        }
        self.pieces.push((place.clip.id.clone(), names));
    }

    fn free(&self, id: &str, mut n: usize) -> String {
        loop {
            let name = format!("{id}-{n}");
            if !self.clips.iter().any(|c| c.id == name) {
                return name;
            }
            n += 1;
        }
    }

    fn framed(&mut self, slot: &Slot, value: &Value, place: &Place, media: Media) -> [f32; 4] {
        let (Some(size), Some(framing)) = (media.size(), place.framing) else {
            return [0.0; 4];
        };
        let [w, h] = size.map(|n| n.max(1) as f32);
        let round = |n: f32| (n * 10.0).round() / 10.0;
        match framing {
            Framing::Inside([x, y, width, height]) => {
                let by = (width / w).min(height / h);
                let (w, h) = ((w * by).round(), (h * by).round());
                [
                    (x + (width - w) / 2.0).round(),
                    (y + (height - h) / 2.0).round(),
                    w,
                    h,
                ]
            }
            Framing::Cover { focus, zoom } => {
                let [across, down] = self.frame.map(|n| n as f32);
                let by = (across / w).max(down / h) * zoom.max(1.0);
                // Rounding must not leave a line of background at the edge.
                let (w, h) = (round(w * by).max(across), round(h * by).max(down));
                let [fx, fy] = value.focus.unwrap_or(focus);
                for (lost, side) in [(1.0 - across / w, "width"), (1.0 - down / h, "height")] {
                    if lost > CROP {
                        self.report.add(
                            Code::Crop,
                            &slot.id,
                            format!("{:.0}% of the {side} is outside the frame", lost * 100.0),
                        );
                    }
                }
                [
                    round((across / 2.0 - fx * w).clamp(across - w, 0.0)),
                    round((down / 2.0 - fy * h).clamp(down - h, 0.0)),
                    w,
                    h,
                ]
            }
        }
    }

    fn words(&mut self, slot: &Slot, value: &Value) {
        if value.asset.is_some() || !value.parts.is_empty() || value.focus.is_some() {
            self.report
                .add(Code::WrongKind, &slot.id, "takes words, not a file");
            return;
        }
        let Some(text) = value.text.as_deref().filter(|t| !t.trim().is_empty()) else {
            if !slot.optional {
                self.report
                    .add(Code::SlotEmpty, &slot.id, format!("needs {}", slot.name));
            }
            return;
        };
        for place in &slot.places {
            let Some((start, duration)) = self.time(&slot.id, &place.clip, place.follow) else {
                continue;
            };
            let mut clip = place.clip.clone();
            (clip.start, clip.duration) = (start, duration);
            clip.label.clone_from(&slot.name);
            clip.content.set_text(text);
            self.looks.insert(start + duration / 2);
            self.pieces.push((clip.id.clone(), vec![clip.id.clone()]));
            self.clips.push(clip);
        }
    }

    fn keep(&mut self, template: &Template, clip: &Clip, follow: Follow) {
        let Some((start, mut duration)) = self.time(called(clip), clip, follow) else {
            return;
        };
        let mut clip = clip.clone();
        let longer = follow == Follow::Stretch && self.by != 0;
        let frames = clip
            .content
            .asset()
            .and_then(|id| template.assets.iter().find(|a| a.id == id))
            .and_then(|a| Some((a.name.clone(), a.media.frames()?)));
        if let Some((name, frames)) = frames.filter(|_| longer) {
            let rest = frames.saturating_sub(clip.content.from()).max(1);
            if rest < duration {
                duration = rest;
                self.report.add(
                    Code::MusicShort,
                    name,
                    format!(
                        "ends at {}, the video at {}",
                        clock(start + rest, self.base.fps),
                        clock(self.total, self.base.fps)
                    ),
                );
                self.looks.insert(start + rest);
            }
        }
        let moves = clip.motion[0] != clip.motion[1];
        if longer && (moves || clip.content.scene().is_some()) {
            self.report.add(
                Code::Slowed,
                called(&clip),
                format!(
                    "its movement now takes {} instead of {}",
                    clock(duration, self.base.fps),
                    clock(clip.duration, self.base.fps)
                ),
            );
            self.looks.insert(start + duration / 2);
        }
        if let Content::Scene {
            from,
            source_duration: Some(all),
            ..
        } = &mut clip.content
        {
            *all = (*all).max(from.saturating_add(duration));
        }
        (clip.start, clip.duration) = (start, duration);
        self.clips.push(clip);
    }

    fn document(&mut self, template: &Template) -> Project {
        let mut doc = self.base.clone();
        doc.size = template.size;
        doc.background.clone_from(&template.background);
        doc.tracks.clone_from(&template.tracks);
        doc.clips = std::mem::take(&mut self.clips);
        doc.clips.sort_by_key(|c| c.start);
        let end = doc.clips.iter().map(Clip::end).max();
        doc.duration = end.unwrap_or(self.total).max(1);
        doc.groups = template
            .groups
            .iter()
            .map(|group| {
                let named = |id: &String| match self.pieces.iter().find(|(place, _)| place == id) {
                    Some((_, clips)) => clips.clone(),
                    None => vec![id.clone()],
                };
                let all = group.iter().flat_map(named);
                all.filter(|id| doc.clips.iter().any(|c| &c.id == id))
                    .collect::<Vec<_>>()
            })
            .filter(|g| g.len() > 1)
            .collect();
        for asset in &template.assets {
            if doc.asset(&asset.id).is_none() {
                doc.assets.push(asset.clone());
            }
        }
        for (name, code) in &template.scenes {
            match doc.scenes.get(name) {
                Some(there) if there.as_ref() != code => self.report.add(
                    Code::SceneTaken,
                    name,
                    "the project has another scene with this name",
                ),
                _ => {
                    doc.scenes.insert(name.clone(), code.as_str().into());
                }
            }
        }
        self.meet(template, &doc);
        if !self.report.stops()
            && let Err(why) = doc.check()
        {
            self.report.add(Code::Invalid, "", why.to_string());
        }
        self.report.duration = doc.duration;
        self.report.clips = doc.clips.len();
        doc
    }

    /// Clips in each other's way that were not so in the old video.
    fn meet(&mut self, template: &Template, doc: &Project) {
        let origin = |clip: &Clip| {
            let of = |(_, clips): &&(String, Vec<String>)| clips.contains(&clip.id);
            let id = self
                .pieces
                .iter()
                .find(of)
                .map_or(&clip.id, |(place, _)| place);
            let places = template.slots.iter().flat_map(|s| &s.places);
            let mut old = template
                .kept
                .iter()
                .map(|k| &k.clip)
                .chain(places.map(|p| &p.clip));
            old.find(|c| &c.id == id)
        };
        let together = |a: &Clip, b: &Clip| a.start < b.end() && b.start < a.end();
        let mut found = Vec::new();
        for track in &doc.tracks {
            let clips: Vec<&Clip> = doc.on_track(&track.id).collect();
            for (n, a) in clips.iter().enumerate() {
                for b in clips[n + 1..].iter().take_while(|b| b.start < a.end()) {
                    let old = origin(a).zip(origin(b));
                    if !old.is_some_and(|(a, b)| together(a, b)) {
                        found.push((called(a).to_owned(), called(b).to_owned(), b.start));
                    }
                }
            }
        }
        for (a, b, at) in found {
            let words = format!(
                "runs into {b:?} at {} on the same track",
                clock(at, doc.fps)
            );
            self.report.add(Code::ClipsMeet, a, words);
        }
    }
}

impl Template {
    /// The same template at another number of frames per second.
    pub fn at(&self, fps: u32) -> Self {
        let mut next = self.clone();
        if fps == self.fps || fps == 0 || self.fps == 0 {
            return next;
        }
        let to = |frames: u32| {
            let (n, new, old) = (u64::from(frames), u64::from(fps), u64::from(self.fps));
            ((n * new + old / 2) / old).min(u64::from(u32::MAX / 2)) as u32
        };
        for asset in &mut next.assets {
            if let Media::Video { frames, .. } | Media::Audio { frames } = &mut asset.media {
                *frames = to(*frames).max(1);
            }
        }
        let time = |clip: &mut Clip| {
            let (start, end) = (to(clip.start), to(clip.end()));
            clip.start = start;
            clip.duration = (end - start).max(1);
            clip.fade = clip.fade.map(to);
            match &mut clip.content {
                Content::Video { from, .. } | Content::Audio { from, .. } => *from = to(*from),
                Content::Scene {
                    from,
                    source_duration,
                    ..
                } => {
                    *from = to(*from);
                    *source_duration = source_duration.map(|n| to(n).max(1));
                }
                _ => {}
            }
        };
        next.kept.iter_mut().for_each(|k| time(&mut k.clip));
        for slot in &mut next.slots {
            slot.sample = to(slot.sample);
            slot.places.iter_mut().for_each(|p| time(&mut p.clip));
        }
        next.remake
            .iter_mut()
            .filter_map(|r| r.sample.as_mut())
            .for_each(time);
        // Rounding must not ask a file for a frame it does not have.
        for kept in &mut next.kept {
            let Some(id) = kept.clip.content.asset() else {
                continue;
            };
            let asset = next.assets.iter().find(|a| a.id == id);
            if let Some(frames) = asset.and_then(|a| a.media.frames()) {
                let over = kept
                    .clip
                    .content
                    .from()
                    .saturating_add(kept.clip.duration)
                    .saturating_sub(frames);
                if over <= 2
                    && let Content::Video { from, .. } | Content::Audio { from, .. } =
                        &mut kept.clip.content
                {
                    *from = from.saturating_sub(over);
                }
            }
        }
        next.fps = fps;
        next.duration = to(self.duration).max(1);
        next.shortest = match self.length {
            Length::Fixed => 0,
            Length::Follows(_) => to(self.shortest).max(1),
        };
        next
    }
}
