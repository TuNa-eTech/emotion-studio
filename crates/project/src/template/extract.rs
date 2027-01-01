//! From a finished video and a [`Plan`] to a template, and the try that proves it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::items::covers;
use super::{
    Choice, Code, FORMAT, Follow, Framing, Item, Kept, Kind, Length, Place, Plan, Remake, Report,
    Role, Seen, Slot, Template, Value, Values, What, called, clock, fill, items,
};
use crate::{Clip, Content, Media, Project, Scenes};

/// Longest slot id, name, hint and note on a template, in letters.
const LONGEST: [usize; 4] = [40, 80, 240, 600];
/// How far a picture may land from where it was: positions are rounded to whole pixels.
const NEAR: f32 = 1.5;
/// Part of the frame that words may fill. The rest is air.
const AIR: f32 = 0.96;

/// Makes a template of `project` and puts the old footage back into it. Without a template the
/// report says what stopped it.
pub fn extract(project: &Project, plan: &Plan) -> (Option<Template>, Report) {
    let items = items(project, &Seen::default());
    let mut report = Report {
        duration: project.duration,
        clips: project.clips.len(),
        fps: project.fps,
        ..Report::default()
    };
    check(project, &items, plan, &mut report);
    if report.stops() {
        return (None, report);
    }
    let (mut template, old) = build(project, &items, plan);
    range(&mut template, &mut report);
    rehearse(project, &items, plan, &template, &old, &mut report);
    if report.stops() {
        return (None, report);
    }
    (Some(template), report)
}

fn kind(what: What) -> Option<Kind> {
    match what {
        What::Video | What::Image => Some(Kind::Picture),
        What::Audio => Some(Kind::Sound),
        What::Text => Some(Kind::Words),
        What::Captions | What::Shape | What::Scene => None,
    }
}

fn is_id(id: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_';
    !id.is_empty() && id.len() <= LONGEST[0] && id.bytes().all(plain)
}

fn check(project: &Project, items: &[Item], plan: &Plan, report: &mut Report) {
    let mut wrong = |at: &str, words: String| report.add(Code::PlanIncomplete, at, words);
    if items.is_empty() {
        wrong("", "the timeline is empty".into());
        return;
    }
    let long = |text: &str, most: usize| text.chars().count() > most;
    if plan.name.trim().is_empty() {
        wrong("", "the template needs a name".into());
    }
    if long(&plan.name, LONGEST[1]) || long(&plan.about, LONGEST[3]) {
        wrong(
            "",
            format!(
                "the name has room for {} letters and the note for {}",
                LONGEST[1], LONGEST[3]
            ),
        );
    }
    for id in plan.items.keys() {
        if !items.iter().any(|i| &i.id == id) {
            wrong(id, "this video has no such part".into());
        }
    }
    let mut slots = BTreeMap::<&str, (Kind, usize, bool, bool)>::new();
    for item in items {
        let Some(choice) = plan.items.get(&item.id) else {
            wrong(
                &item.id,
                format!("{:?} needs a role: keep, replace or remake", item.name),
            );
            continue;
        };
        if long(choice.hint.as_deref().unwrap_or_default(), LONGEST[2]) {
            wrong(
                &item.id,
                format!("a hint has room for {} letters", LONGEST[2]),
            );
        }
        if choice.role != Role::Replace {
            continue;
        }
        let Some(kind) = kind(item.what) else {
            wrong(
                &item.id,
                "only footage, pictures, sounds and single words can be replaced; keep or remake it"
                    .into(),
            );
            continue;
        };
        let Some(id) = choice.slot.as_deref().filter(|id| is_id(id)) else {
            wrong(
                &item.id,
                "a part to replace needs a slot, written with a-z, 0-9 and -".into(),
            );
            continue;
        };
        let slot = slots.entry(id).or_insert((kind, 0, false, false));
        slot.1 += 1;
        slot.3 |= choice.optional;
        if slot.0 != kind {
            wrong(
                &item.id,
                format!("slot {id} cannot take two kinds of things"),
            );
        }
        if let Some(name) = choice.name.as_deref().filter(|n| !n.trim().is_empty()) {
            slot.2 = true;
            let own = project
                .assets
                .iter()
                .any(|a| same(&a.name, name) || same(stem(&a.name), name));
            if own || same(&item.name, name) {
                wrong(
                    &item.id,
                    format!("{name:?} is what was there; name what to supply"),
                );
            }
            if long(name, LONGEST[1]) {
                wrong(
                    &item.id,
                    format!("a slot's name has room for {} letters", LONGEST[1]),
                );
            }
        }
    }
    for (id, (_, _, named, _)) in &slots {
        if !named {
            wrong(id, "the slot needs a name that says what to supply".into());
        }
    }
    if slots.is_empty() {
        wrong("", "nothing would change from one video to the next".into());
    }
    if let Length::Follows(id) = &plan.length {
        match slots.get(id.as_str()) {
            None => wrong(id, "the length follows a slot that is not there".into()),
            Some((Kind::Words, ..)) => wrong(id, "words have no length to follow".into()),
            Some((_, 2.., ..)) => wrong(
                id,
                "the length can only follow a slot that shows in one place".into(),
            ),
            Some((_, _, _, true)) => wrong(
                id,
                "the slot that sets the length cannot be optional".into(),
            ),
            Some(_) => {}
        }
    }
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// The template, and what was in its slots.
fn build(project: &Project, items: &[Item], plan: &Plan) -> (Template, Values) {
    let clips: HashMap<&str, &Clip> = project.clips.iter().map(|c| (c.id.as_str(), c)).collect();
    let main = items.iter().find(|i| match &plan.length {
        Length::Fixed => false,
        Length::Follows(id) => plan.items[&i.id].slot.as_ref() == Some(id),
    });
    let span = main.map(|m| (m.start, m.end()));
    let mut template = Template {
        format: FORMAT,
        name: plan.name.trim().into(),
        about: plan.about.trim().into(),
        length: plan.length.clone(),
        size: project.size,
        fps: project.fps,
        duration: project.duration,
        shortest: 0,
        background: project.background.clone(),
        tracks: project.tracks.clone(),
        kept: Vec::new(),
        groups: Vec::new(),
        assets: Vec::new(),
        scenes: BTreeMap::new(),
        slots: Vec::new(),
        remake: Vec::new(),
    };
    let mut old = Values::new();
    // What a clip of the old video is called in the template.
    let mut names = HashMap::<&str, &str>::new();
    for item in items {
        let choice = &plan.items[&item.id];
        let run: Vec<&Clip> = item.clips.iter().map(|id| clips[id.as_str()]).collect();
        let follow = match main {
            Some(m) if m.id == item.id => Follow::Stretch,
            _ => choice
                .follow
                .unwrap_or_else(|| super::items::follows(item, span, project.duration)),
        };
        match choice.role {
            Role::Keep => {
                let last = run.len() - 1;
                for (n, clip) in run.into_iter().enumerate() {
                    names.insert(&clip.id, &clip.id);
                    template.kept.push(Kept {
                        clip: clip.clone(),
                        // Of several pieces only the last one can get longer.
                        follow: match follow {
                            Follow::Stretch if n < last => Follow::Start,
                            follow => follow,
                        },
                    });
                }
            }
            Role::Remake => template
                .remake
                .push(remake(item, choice, run[0], project.fps)),
            Role::Replace => {
                for clip in &run {
                    names.insert(&clip.id, &run[0].id);
                }
                let id = choice.slot.clone().unwrap_or_default();
                old.entry(id.clone())
                    .or_insert_with(|| value(project, &run));
                let place = place(project, item, choice, &run, follow);
                let slot = match template.slots.iter().position(|s| s.id == id) {
                    Some(at) => &mut template.slots[at],
                    None => {
                        template.slots.push(Slot {
                            id,
                            name: String::new(),
                            hint: String::new(),
                            kind: kind(item.what).unwrap_or(Kind::Picture),
                            optional: false,
                            sound: false,
                            sample: item.start + item.duration / 2,
                            places: Vec::new(),
                        });
                        template.slots.last_mut().expect("just pushed")
                    }
                };
                for (to, from) in [
                    (&mut slot.name, &choice.name),
                    (&mut slot.hint, &choice.hint),
                ] {
                    if to.is_empty() {
                        *to = from.as_deref().unwrap_or_default().trim().into();
                    }
                }
                slot.optional |= choice.optional;
                slot.sound |= item.sound;
                slot.places.push(place);
            }
        }
    }
    for slot in &mut template.slots {
        for place in &mut slot.places {
            place.clip.label.clone_from(&slot.name);
        }
    }
    for group in &project.groups {
        let left: BTreeSet<&str> = group
            .iter()
            .filter_map(|id| names.get(id.as_str()).copied())
            .collect();
        if left.len() > 1 {
            template
                .groups
                .push(left.into_iter().map(String::from).collect());
        }
    }
    let used: BTreeSet<&str> = template
        .kept
        .iter()
        .flat_map(|k| k.clip.content.used_assets())
        .collect();
    let files = project.assets.iter();
    // The code of a scene can name a font by its family, so they all come along.
    let scenes = || {
        template
            .kept
            .iter()
            .any(|k| k.clip.content.scene().is_some())
    };
    template.assets = files
        .filter(|a| used.contains(a.id.as_str()) || (a.media == Media::Font && scenes()))
        .cloned()
        .collect();
    let drawn = template
        .kept
        .iter()
        .filter_map(|k| k.clip.content.scene().map(|(name, _)| name.into()))
        .collect();
    template.scenes = code(&project.scenes, drawn);
    (template, old)
}

/// The code of `wanted` scenes and of all they mention.
fn code(scenes: &Scenes, mut wanted: Vec<String>) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    while let Some(name) = wanted.pop() {
        let Some(code) = scenes.get(&name).filter(|_| !found.contains_key(&name)) else {
            continue;
        };
        let words: BTreeSet<&str> = code
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .collect();
        let more = scenes.keys().filter(|k| words.contains(k.as_str()));
        wanted.extend(more.cloned());
        found.insert(name, code.to_string());
    }
    found
}

fn remake(item: &Item, choice: &Choice, first: &Clip, fps: u32) -> Remake {
    let mut sample = first.clone();
    sample.content.set_text("");
    sample.label = String::new();
    let free = matches!(
        sample.content,
        Content::Text { .. } | Content::Rect { .. } | Content::Glow { .. }
    );
    let name = match (&choice.name, item.what) {
        (Some(name), _) if !name.trim().is_empty() => name.trim().into(),
        (_, What::Captions) => "captions".into(),
        (_, What::Text) => "words".into(),
        (_, What::Audio) => "sound".into(),
        (_, What::Video) => "footage".into(),
        (_, What::Image) => "picture".into(),
        (_, What::Shape) => "shape".into(),
        (_, What::Scene) => "scene".into(),
    };
    Remake {
        name: match item.what {
            What::Captions => name,
            _ => format!("{name} at {}", clock(item.start, fps)),
        },
        clips: item.clips.len(),
        sample: free.then_some(sample),
    }
}

/// What was in the slot, so that it can be put back.
/// What a clip shows with another file in it: in the same place, for the same time, from the
/// file's beginning. Also says what a person should look at.
pub fn swap(
    project: &Project,
    clip: &str,
    asset: &crate::Asset,
) -> Result<(Content, Vec<String>), String> {
    let gone = "this clip shows no file";
    let clip = project.clip(clip).ok_or("the clip is gone")?;
    clip.content.asset().ok_or(gone)?;
    let mut one = project.clone();
    one.tracks.retain(|t| t.id == clip.track);
    one.tracks.iter_mut().for_each(|t| t.locked = false);
    one.clips = vec![clip.clone()];
    one.groups.clear();
    if one.asset(&asset.id).is_none() {
        one.assets.push(asset.clone());
    }
    let items = items(&one, &Seen::default());
    let slot = "file";
    let choice = Choice {
        role: Role::Replace,
        slot: Some(slot.into()),
        name: Some(called(clip).into()),
        hint: None,
        follow: None,
        optional: false,
    };
    let plan = Plan {
        name: slot.into(),
        items: [(items.first().ok_or(gone)?.id.clone(), choice)].into(),
        ..Plan::default()
    };
    let (template, _) = build(&one, &items, &plan);
    one.clips.clear();
    let value = Value {
        asset: Some(asset.id.clone()),
        ..Value::default()
    };
    let (filled, report) = fill(&one, &template, &[(slot.to_owned(), value)].into());
    let words = |stops: bool| {
        let some = report
            .problems
            .iter()
            .filter(move |p| p.code.stops() == stops);
        some.map(|p| p.words.clone()).collect::<Vec<_>>()
    };
    let Some(shown) = filled.and_then(|doc| doc.clips.into_iter().next()) else {
        return Err(words(true).join(", "));
    };
    Ok((shown.content, words(false)))
}

fn value(project: &Project, run: &[&Clip]) -> Value {
    let first = &run[0].content;
    let fps = f64::from(project.fps);
    let timed = matches!(first, Content::Video { .. } | Content::Audio { .. });
    let part = |clip: &&Clip| {
        let from = clip.content.from();
        [f64::from(from) / fps, f64::from(from + clip.duration) / fps]
    };
    Value {
        asset: first.asset().map(String::from),
        parts: match timed {
            true => run.iter().map(part).collect(),
            false => Vec::new(),
        },
        focus: None,
        text: first.text().map(String::from),
    }
}

fn place(project: &Project, item: &Item, choice: &Choice, run: &[&Clip], follow: Follow) -> Place {
    let last = run[run.len() - 1];
    let mut clip = run[0].clone();
    clip.duration = item.duration;
    clip.motion[1] = last.motion[1];
    clip.fade[1] = last.fade[1];
    clip.label = choice.name.clone().unwrap_or_default();
    let size = clip
        .content
        .asset()
        .and_then(|id| project.asset(id))
        .and_then(|a| a.media.size());
    let framing = size.and_then(|size| framing(&clip.content, size, project.size.pixels()));
    let room = match clip.content {
        // Its lines break where its box ends.
        Content::Text { ref style, .. } if style.width.is_some() => None,
        Content::Text { x, .. } => {
            let across = project.size.pixels()[0] as f32;
            Some((2.0 * x.min(across - x) * AIR).max(0.0))
        }
        _ => None,
    };
    clip.content.set_text("");
    match &mut clip.content {
        Content::Image { asset, .. } => asset.clear(),
        Content::Video { asset, from, .. } | Content::Audio { asset, from, .. } => {
            asset.clear();
            *from = 0;
        }
        _ => {}
    }
    Place {
        clip,
        follow,
        framing,
        room,
    }
}

fn framing(content: &Content, size: [u32; 2], frame: [u32; 2]) -> Option<Framing> {
    let (Content::Image {
        x,
        y,
        width,
        height,
        ..
    }
    | Content::Video {
        x,
        y,
        width,
        height,
        ..
    }) = *content
    else {
        return None;
    };
    let [across, down] = frame.map(|n| n as f32);
    if covers(content, frame) && width > 0.0 && height > 0.0 {
        let [w, h] = size.map(|n| n.max(1) as f32);
        let least = (across / w).max(down / h);
        return Some(Framing::Cover {
            focus: [(across / 2.0 - x) / width, (down / 2.0 - y) / height],
            zoom: (width / w / least).max(1.0),
        });
    }
    // The largest that fits, as it is put there on import: the next one may use all of the frame.
    let near = |a: f32, b: f32| (a - b).abs() <= NEAR;
    let centred = near(x * 2.0 + width, across) && near(y * 2.0 + height, down);
    let whole = centred && (near(width, across) || near(height, down));
    Some(Framing::Inside(match whole {
        true => [0.0, 0.0, across, down],
        false => [x, y, width, height],
    }))
}

/// Finds how short the main footage can be, and what gets in the way of longer footage.
fn range(template: &mut Template, report: &mut Report) {
    let Some(main) = template.main() else {
        return;
    };
    let main = &main.places[0].clip;
    let (length, total) = (i64::from(main.duration), i64::from(template.duration));
    let mut all: Vec<(&Clip, Follow)> = template.kept.iter().map(|k| (&k.clip, k.follow)).collect();
    let places = template.slots.iter().flat_map(|s| &s.places);
    all.extend(places.map(|p| (&p.clip, p.follow)));
    all.sort_by_key(|(c, _)| c.start);
    let mut least = 1 - length;
    for (n, (a, follow)) in all.iter().enumerate() {
        least = least.max(match follow {
            Follow::Start => i64::from(a.end()) - total,
            Follow::End => -i64::from(a.start),
            Follow::Stretch => 1 - i64::from(a.duration),
        });
        for (b, after) in &all[n + 1..] {
            if a.track != b.track || a.end() > b.start {
                continue;
            }
            let gap = i64::from(b.start) - i64::from(a.end());
            let grows = *follow != Follow::Start;
            match (*after == Follow::End, grows) {
                (true, false) => least = least.max(-gap),
                // Twice as long has to work: nobody knows the next footage.
                (false, true) if gap < length => report.add(
                    Code::ClipsMeet,
                    "",
                    format!(
                        "with longer footage {:?} runs into {:?} at {}: let the second follow the end, or give the first another track",
                        called(a),
                        called(b),
                        clock(b.start, template.fps),
                    ),
                ),
                _ => {}
            }
        }
    }
    template.shortest = (length + least).max(1) as u32;
}

/// Puts the old footage back and names what does not return as it was.
fn rehearse(
    project: &Project,
    items: &[Item],
    plan: &Plan,
    template: &Template,
    old: &Values,
    report: &mut Report,
) {
    let mut base = project.clone();
    base.clips.clear();
    base.groups.clear();
    base.tracks.clear();
    // Scenes stay out of it: the template has to bring its own.
    base.scenes.clear();
    let (again, tried) = fill(&base, template, old);
    // What the old video looked like is not news. A slot has to be filled even here.
    let news = |c: Code| c.stops() || c == Code::MusicShort;
    report
        .problems
        .extend(tried.problems.into_iter().filter(|p| news(p.code)));
    report.left = tried.left;
    report.look = tried.look;
    let Some(again) = again else {
        return;
    };
    report.duration = again.duration;
    report.clips = again.clips.len();
    for item in items {
        if plan.items[&item.id].role == Role::Remake {
            continue;
        }
        let run = item
            .clips
            .iter()
            .filter_map(|id| project.clips.iter().find(|c| &c.id == id));
        let mut lost = BTreeSet::new();
        let mut count = 0;
        for clip in run {
            let back = again
                .clips
                .iter()
                .filter(|c| c.track == clip.track && c.start == clip.start)
                .map(|c| differences(clip, c))
                .min_by_key(Vec::len)
                .unwrap_or_else(|| vec!["time"]);
            count += usize::from(!back.is_empty());
            lost.extend(back);
        }
        if count > 0 {
            let lost: Vec<_> = lost.into_iter().collect();
            report.add(
                Code::NotTheSame,
                &item.id,
                format!(
                    "{count} of {} pieces of {:?} do not return as they were: {}",
                    item.clips.len(),
                    item.name,
                    lost.join(", ")
                ),
            );
        }
    }
}

/// How `b` differs from `a`, apart from its name.
pub(super) fn differences(a: &Clip, b: &Clip) -> Vec<&'static str> {
    let boxed = |c: &Content| match *c {
        Content::Image {
            x,
            y,
            width,
            height,
            ..
        }
        | Content::Video {
            x,
            y,
            width,
            height,
            ..
        } => Some([x, y, width, height]),
        _ => None,
    };
    let mut found = Vec::new();
    if a.duration != b.duration || a.content.from() != b.content.from() {
        found.push("time");
    }
    match (boxed(&a.content), boxed(&b.content)) {
        (Some(a), Some(b)) => {
            if a.iter().zip(b).any(|(a, b)| (a - b).abs() > NEAR) {
                found.push("framing");
            }
        }
        _ if a.content != b.content && a.content.text() != b.content.text() => found.push("words"),
        _ if a.content != b.content && a.content.asset().is_none() => found.push("look"),
        _ => {}
    }
    if a.content.asset() != b.content.asset() {
        found.push("file");
    }
    if a.content.volume() != b.content.volume() {
        found.push("volume");
    }
    if a.motion != b.motion {
        found.push("movement");
    }
    if a.fade != b.fade {
        found.push("fades");
    }
    found
}
