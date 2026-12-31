//! Video templates: does an agent with the skill save and fill them better than the app alone,
//! and better than an agent without it? The answers are known, because the films are made here.

mod films;
mod grade;
mod run;

use super::*;
use emotion_project::template::Plan;
use films::{Desk, Hold};

#[derive(Clone, Deserialize)]
pub struct Case {
    pub id: String,
    pub film: String,
    pub vi: String,
    pub en: String,
    /// Said once if the agent asks.
    pub answer: Option<String>,
    /// How often it has to ask.
    #[serde(default)]
    pub asks: usize,
}

impl Case {
    fn saves(&self) -> bool {
        self.id.starts_with("save-")
    }
}

/// Words that should lead to a template, and words that only sound like it.
#[derive(Clone, Deserialize)]
pub struct Trigger {
    pub id: String,
    pub words: String,
    pub template: bool,
}

pub fn cases() -> Vec<Case> {
    serde_json::from_str(include_str!("cases.json")).unwrap()
}

fn triggers() -> Vec<Trigger> {
    serde_json::from_str(include_str!("triggers.json")).unwrap()
}

fn desk(folder: &Path, real: bool) -> Desk {
    Desk::new(Library::open(folder).unwrap(), real)
}

#[test]
fn films_have_answers_and_the_app_alone_is_the_mark_to_beat() {
    let all = cases();
    let saves: Vec<_> = all.iter().filter(|c| c.saves()).collect();
    assert_eq!((saves.len(), all.len()), (10, 20));
    let (mut right, mut total, mut passed) = (0, 0, 0);
    for case in saves {
        let folder = tempfile::tempdir().unwrap();
        let desk = desk(folder.path(), false);
        let film = desk.make(&case.film);
        let (doc, parts) = grade::parts(&desk, &film);
        for want in &film.want {
            let there = parts
                .iter()
                .filter(|i| i.clips.iter().any(|c| c == want.clip));
            assert_eq!(there.count(), 1, "{}: {}", case.id, want.clip);
        }
        let plan = grade::answer(&film, &parts);
        let (template, report) = emotion_project::template::extract(&doc, &plan);
        assert!(template.is_some(), "{}: {}", case.id, report.text(""));
        let best = match film.nothing {
            true => grade::save(case, &film, &parts, None, 0),
            false => grade::save(case, &film, &parts, Some(&plan), case.asks),
        };
        assert!(best.passed, "{}: {best:?}", case.id);

        let alone = Plan::suggested(&doc, &parts);
        let alone = grade::save(case, &film, &parts, Some(&alone), 0);
        println!(
            "{:13} {:2}/{:2} slots {:5} {} {}",
            case.id, alone.right, alone.parts, alone.slots, alone.passed, alone.why
        );
        right += alone.right;
        total += alone.parts;
        passed += usize::from(alone.passed);
    }
    println!("App alone: {right} of {total} parts, {passed} of 10 cases");
    // The app must stay useful without an agent, and the cases must leave something to win.
    assert!(right * 10 >= total * 7, "{right}/{total}");
    assert!(passed < 8, "{passed}");
}

#[test]
fn fill_cases_can_be_solved_and_missed() {
    for case in cases().iter().filter(|c| !c.saves()) {
        let folder = tempfile::tempdir().unwrap();
        let desk = desk(folder.path(), false);
        let film = desk.make(&case.film);
        let next = grade::next(&desk, case, &film);
        let before = desk.library.load(&next.id).unwrap();
        let after = |values: &emotion_project::template::Values| {
            let (doc, report) = emotion_project::template::fill(&before, &next.kept, values);
            doc.unwrap_or_else(|| panic!("{}: {}", case.id, report.text("")))
        };
        let (values, said, asked) = grade::solution(case, &next);
        let done = values.as_ref().map_or_else(|| before.clone(), after);
        let good = grade::fill(case, &next, &before, &done, said, asked);
        assert!(good.passed, "{}: {good:?}", case.id);

        // An agent that takes what it gets and never asks.
        let mut lazy = values.clone().unwrap_or_default();
        for value in lazy.values_mut().filter(|v| v.asset.is_some()) {
            (value.parts, value.focus) = (Vec::new(), None);
        }
        let missed = match case.id.as_str() {
            "fill-easy" | "fill-taste" | "fill-short" | "fill-used" | "fill-wrong" => {
                before.clone()
            }
            _ => after(&lazy),
        };
        let bad = grade::fill(case, &next, &before, &missed, "", 0);
        assert!(!bad.passed, "{}: {bad:?}", case.id);
    }
    let asks = triggers();
    assert_eq!(asks.len(), 20);
    assert_eq!(asks.iter().filter(|t| t.template).count(), 10);
}

#[test]
#[ignore = "encodes every film, about a minute"]
fn films_can_be_made() {
    for case in cases() {
        let folder = tempfile::tempdir().unwrap();
        let desk = desk(folder.path(), true);
        let film = desk.make(&case.film);
        let id = match case.saves() {
            true => film.id.clone(),
            false => grade::next(&desk, &case, &film).id,
        };
        let doc = desk.library.load(&id).unwrap();
        let files = desk.library.files(&id);
        assert!(doc.assets.iter().all(|a| files.asset(a).is_file()));
        let (_, parts) = grade::parts(&desk, &film);
        assert_eq!(parts.len(), film.want.len(), "{}", case.id);
    }
}
