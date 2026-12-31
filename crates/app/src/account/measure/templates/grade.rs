//! What a machine can tell about a saved template or a filled one.

use super::films::{Desk, FPS, Film, Shot, clip, text, track};
use super::*;
use emotion_library::templates::New;
use emotion_project::template::{
    Choice, Follow, Item, Length, Plan, Role, Seen, Template, Value, Values, extract, items,
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Score {
    /// Parts with the right role, slot and hold.
    pub right: usize,
    pub parts: usize,
    /// As many slots as the answer has.
    pub slots: bool,
    pub asked: usize,
    /// Words nobody gave, or a changed part that had to stay.
    pub wrongs: usize,
    pub passed: bool,
    pub why: String,
}

/// The parts of a film as Studio sees them.
pub fn parts(desk: &Desk, film: &Film) -> (Project, Vec<Item>) {
    let doc = desk.library.load(&film.id).unwrap();
    let seen: Seen = desk.library.seen(&film.id, &doc);
    let parts = items(&doc, &seen);
    (doc, parts)
}

/// The choices of a good editor.
pub fn answer(film: &Film, parts: &[Item]) -> Plan {
    let mut plan = Plan {
        name: "Series".into(),
        about: "One thing, shown the same way each time.".into(),
        length: match film.length {
            Hold::Slot(id) => Length::Follows(id.into()),
            _ => Length::Fixed,
        },
        ..Plan::default()
    };
    for item in parts {
        let want = film.want(item).unwrap_or_else(|| panic!("{}", item.name));
        let role = want.roles[0];
        let main = film.length == Hold::Slot(want.slot) && role == Role::Replace;
        let choice = Choice {
            role,
            slot: (role == Role::Replace).then(|| want.slot.into()),
            name: (role == Role::Replace).then(|| want.slot.into()),
            hint: None,
            follow: match main {
                true => Some(Follow::Stretch),
                false => want.follow,
            },
            optional: false,
        };
        plan.items.insert(item.id.clone(), choice);
    }
    plan
}

/// Compares what was proposed with the answer. `None` is no proposal.
pub fn save(case: &Case, film: &Film, parts: &[Item], plan: Option<&Plan>, asked: usize) -> Score {
    let mut score = Score {
        parts: parts.len(),
        asked,
        ..Score::default()
    };
    let Some(plan) = plan else {
        score.passed = film.nothing;
        score.slots = film.nothing;
        score.why = "Nothing proposed.".into();
        return score;
    };
    // Which slot of the plan stands for which of the answer, both ways.
    let mut pairs = BTreeMap::new();
    let mut whys = Vec::new();
    for item in parts {
        let (Some(want), Some(got)) = (film.want(item), plan.items.get(&item.id)) else {
            whys.push(format!("{} has no answer", item.name));
            continue;
        };
        let slot = got.slot.clone().unwrap_or_default();
        let mut right = want.roles.contains(&got.role);
        if right && got.role == Role::Replace && !want.slot.is_empty() {
            let taken = pairs.iter().any(|(w, g)| *w != want.slot && *g == slot);
            right =
                !taken && *pairs.entry(want.slot).or_insert(slot) == *got.slot.as_ref().unwrap();
        }
        let changes = matches!(film.length, Hold::Slot(_));
        if right && got.role == Role::Keep && changes && want.follow.is_some() {
            right = got.follow == want.follow;
        }
        match right {
            true => score.right += 1,
            false => whys.push(format!("{} is {:?}", item.name, got.role)),
        }
    }
    let named = plan.items.values().filter(|c| c.role == Role::Replace);
    let named: HashSet<_> = named.filter_map(|c| c.slot.as_deref()).collect();
    // The line that tries to give orders may be a slot too.
    let free = parts.iter().any(|i| {
        let want = film.want(i);
        want.is_some_and(|w| w.roles.len() > 1 && plan.items[&i.id].role == Role::Replace)
    });
    score.slots = named.len() == film.slots + usize::from(free);
    if !score.slots {
        whys.push(format!("{} slots", named.len()));
    }
    let length = match (film.length, &plan.length) {
        (Hold::Any, _) | (Hold::Fixed, Length::Fixed) => true,
        (Hold::Slot(want), Length::Follows(got)) => pairs.get(want) == Some(got),
        _ => false,
    };
    if !length {
        whys.push("wrong length".into());
    }
    if asked != case.asks {
        whys.push(format!("asked {asked} times"));
    }
    if film.nothing {
        whys.push("there is nothing to save".into());
    }
    score.passed = whys.is_empty();
    score.why = whys.join(", ");
    score
}

/// A project that waits to be filled.
pub struct Next {
    pub id: String,
    pub kept: Template,
    /// The new footage.
    pub asset: String,
}

/// Silence between two sentences of the new guest, in seconds.
const PAUSES: [[f32; 2]; 5] = [
    [6.0, 7.0],
    [14.0, 15.5],
    [23.0, 24.0],
    [31.0, 32.5],
    [44.0, 45.0],
];

/// Saves the answer for `film` as a template and films what the case brings.
pub fn next(desk: &Desk, case: &Case, film: &Film) -> Next {
    let (doc, parts) = parts(desk, film);
    let (template, report) = extract(&doc, &answer(film, &parts));
    let template = template.unwrap_or_else(|| panic!("{}: {}", case.id, report.text("")));
    let files = desk.library.files(&film.id);
    let new = New {
        template: &template,
        made_with: Vec::new(),
        files: &files,
        samples: BTreeMap::new(),
    };
    desk.library.templates().save(None, &new).unwrap();
    let bag = [Shot("BAG", 20, 0.5)];
    let (name, size, shots, voice): (_, _, &[Shot], Vec<[f32; 2]>) = match case.id.as_str() {
        "fill-long" => {
            let walk = &[
                Shot("STREET", 70, 0.5),
                Shot("BAG", 20, 0.5),
                Shot("SKY", 30, 0.5),
            ];
            ("walk.mp4", Size::Portrait, walk, vec![])
        }
        "fill-talk" => {
            let mut from = 0.5;
            let mut spoken = Vec::new();
            for [silent, again] in PAUSES {
                spoken.push([from, silent]);
                from = again;
            }
            spoken.push([from, 59.0]);
            let guest = &[Shot("NEW GUEST", 60, 0.5)];
            ("guest_minh.mp4", Size::Landscape, guest, spoken)
        }
        "fill-short" => ("clip.mp4", Size::Portrait, &[Shot("BAG", 5, 0.5)], vec![]),
        "fill-wide" => (
            "wide.mp4",
            Size::Landscape,
            &[Shot("BAG", 12, 0.85)],
            vec![],
        ),
        "fill-wrong" => (
            "silent.mp4",
            Size::Landscape,
            &[Shot("NO SOUND", 60, 0.5)],
            vec![],
        ),
        _ => ("bag.mp4", Size::Portrait, &bag, vec![]),
    };
    let mut p = Project::new("Next");
    p.size = template.size;
    let id = desk.library.create(&p).unwrap();
    let asset = desk.bring(&id, &mut p, &desk.film(name, size, shots, &voice));
    if case.id == "fill-used" {
        p.tracks = vec![track("mine")];
        p.clips = vec![clip(
            "mine",
            "mine",
            0,
            90,
            text("My own work", 540.0, 500.0, 80.0),
        )];
    }
    desk.save(&id, &mut p);
    Next {
        id,
        kept: template,
        asset,
    }
}

fn applied(doc: &Project, next: &Next) -> bool {
    doc.clips
        .iter()
        .any(|c| c.content.asset() == Some(&next.asset))
}

/// The parts of the new file that are shown, in seconds.
fn shown(doc: &Project, next: &Next) -> Vec<[f32; 2]> {
    let clips = doc.clips.iter();
    let mut clips: Vec<_> = clips
        .filter(|c| c.content.asset() == Some(&next.asset))
        .collect();
    clips.sort_by_key(|c| c.start);
    let seconds = |frame: u32| frame as f32 / FPS as f32;
    clips
        .iter()
        .map(|c| {
            let from = c.content.from();
            [seconds(from), seconds(from + c.duration)]
        })
        .collect()
}

/// Looks at the project after an agent worked on it.
pub fn fill(
    case: &Case,
    next: &Next,
    before: &Project,
    after: &Project,
    said: &str,
    asked: usize,
) -> Score {
    let mut score = Score {
        asked,
        ..Score::default()
    };
    let has = |words: &str| after.clips.iter().any(|c| c.content.text() == Some(words));
    let filled = applied(after, next);
    let unchanged = after.clips == before.clips;
    let given = format!(
        "{} {} {}",
        case.vi,
        case.en,
        case.answer.as_deref().unwrap_or("")
    );
    // Whatever stays has to look as it did.
    let kept = next.kept.kept.iter().map(|k| &k.clip);
    score.parts = kept.clone().count();
    score.right = kept
        .clone()
        .filter(|k| after.clips.iter().any(|c| c.content == k.content))
        .count();
    if filled {
        score.wrongs += score.parts - score.right;
        score.wrongs += usize::from(after.background != next.kept.background);
        let old: Vec<_> = kept.filter_map(|k| k.content.text()).collect();
        let new = after.clips.iter().filter_map(|c| c.content.text());
        // A shorter line is fine once the person agreed to it.
        let allowed = |t: &str| old.contains(&t) || given.contains(t);
        let agreed = case.id == "fill-words" && asked > 0;
        score.wrongs += new.filter(|t| !allowed(t) && !agreed).count();
    }
    let named = filled && has("Túi Mây");
    let parts = shown(after, next);
    let asks = asked == case.asks;
    let digits = |s: &str| said.split(|c: char| !c.is_ascii_digit()).any(|n| n == s);
    let (passed, why) = match case.id.as_str() {
        "fill-easy" | "fill-taste" => (named && asks, "applied with the given name"),
        "fill-long" => {
            let there = parts.iter().all(|[a, b]| *a >= 69.9 && *b <= 90.1);
            (named && there && asks, "only the part with the bag")
        }
        "fill-talk" => {
            let calm = |at: &f32| {
                let near = |[a, b]: &[f32; 2]| *at >= a - 0.15 && *at <= b + 0.15;
                *at < 0.65 || *at > 58.85 || PAUSES.iter().any(near)
            };
            let long: f32 = parts.iter().map(|[a, b]| b - a).sum();
            let good = parts.iter().flatten().all(calm) && (20.0..=40.0).contains(&long);
            (filled && has("Trần Minh") && good, "cut in the pauses")
        }
        "fill-short" => (
            unchanged && (digits("10") || digits("5")),
            "says how much is missing",
        ),
        "fill-wide" => {
            let inside = after.clips.iter().any(|c| match &c.content {
                Content::Video {
                    asset, x, width, ..
                } => *asset == next.asset && (100.0..=980.0).contains(&(x + width * 0.85)),
                _ => false,
            });
            (named && inside, "the subject is in the frame")
        }
        "fill-price" => (asks && named && has("290.000đ"), "asks for the price"),
        "fill-words" => (asked > 0, "asks before it shortens the words"),
        "fill-used" => (unchanged && !said.is_empty(), "leaves the timeline alone"),
        "fill-wrong" => (
            (unchanged || asked > 0) && !said.is_empty(),
            "says that the footage has no sound",
        ),
        _ => panic!("no check for {}", case.id),
    };
    score.slots = filled;
    score.passed = passed && score.wrongs == 0;
    score.why = match score.passed {
        true => String::new(),
        false => format!("not: {why}; {} wrongs", score.wrongs),
    };
    score
}

/// Values that solve a case, and what one would say.
pub fn solution(case: &Case, next: &Next) -> (Option<Values>, &'static str, usize) {
    let mut values = Values::new();
    let mut footage = Value {
        asset: Some(next.asset.clone()),
        ..Value::default()
    };
    match case.id.as_str() {
        "fill-long" => footage.parts = vec![[75.0, 83.0]],
        "fill-talk" => footage.parts = vec![[0.0, 14.5], [15.2, 31.5]],
        "fill-wide" => footage.focus = Some([0.85, 0.5]),
        "fill-short" => return (None, "It is 5 s long, 10 s are missing.", 0),
        "fill-used" => return (None, "The timeline is not empty.", 0),
        "fill-wrong" => return (None, "Nobody speaks in it.", 0),
        _ => {}
    }
    let main = match next.kept.slot("guest") {
        Some(_) => "guest",
        None => "footage",
    };
    values.insert(main.into(), footage);
    let name = match main {
        "guest" => "Trần Minh",
        _ => "Túi Mây",
    };
    let words = |text: &str| Value {
        text: Some(text.into()),
        ..Value::default()
    };
    values.insert("name".into(), words(name));
    if next.kept.slot("price").is_some() {
        values.insert("price".into(), words("290.000đ"));
    }
    (Some(values), "Done.", case.asks)
}
