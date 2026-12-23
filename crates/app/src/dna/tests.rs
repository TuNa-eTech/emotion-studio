use super::references::*;
use super::*;
use emotion_library::dna::resolve;
use emotion_project::{Content, Project};

#[test]
fn a_new_industry_needs_no_schema_change() {
    let mut p = Profile {
        id: uid(),
        name: "料理".into(),
        ..Default::default()
    };
    p.groups.push(Group {
        id: uid(),
        name: "Dấu hiệu món đã chín".into(),
        rules: vec![Rule {
            id: uid(),
            instruction: "Coat a spoon".into(),
            when: conditions("dish=sauce\naspect=9:16").unwrap(),
            ..Default::default()
        }],
    });
    p.validate().unwrap();
    assert_eq!(
        resolve(&p, &context("dish=sauce, aspect=9:16").unwrap())
            .matched
            .len(),
        1
    );
    assert_eq!(
        resolve(&p, &context("dish=bread, aspect=9:16").unwrap())
            .skipped
            .len(),
        1
    );
    assert_eq!(
        resolve(&p, &context("dish=sauce").unwrap()).missing.len(),
        1
    );
    assert!(conditions("no value").is_err());
    assert!(context("language=ja, language=en").is_err());
}

#[test]
fn partial_review_does_not_drop_a_locked_rule_or_apply_unchecked_changes() {
    let mut before = Profile {
        id: uid(),
        name: "原作".into(),
        ..Default::default()
    };
    before.groups.push(Group {
        id: uid(),
        name: "Art".into(),
        rules: vec![Rule {
            id: "keep".into(),
            instruction: "Warm".into(),
            locked: true,
            ..Default::default()
        }],
    });
    let mut proposal = Proposal {
        before: before.clone(),
        after: before.clone(),
        reason: "Try".into(),
        variant: false,
    };
    proposal.after.name = "New".into();
    for id in ["first", "second"] {
        proposal.after.groups[0].rules.push(Rule {
            id: id.into(),
            instruction: id.into(),
            ..Default::default()
        });
    }
    let edited = proposal.partial(&["second".to_owned()].into()).unwrap();
    assert_eq!(edited.groups[0].rules.len(), 2);
    assert_eq!(edited.groups[0].rules[1].id, "first");
    proposal.after.groups[0].rules[0].locked = false;
    assert!(proposal.partial(&Default::default()).is_err());
    proposal.after = before;
    proposal.after.draft += 1;
    assert!(proposal.partial(&Default::default()).is_err());
}

#[test]
fn a_project_observation_never_includes_script_and_a_fix_is_one_undo() {
    let p = Project::demo();
    let facts = timeline(&p, 0..p.duration);
    let r = facts.iter().find(|r| r.key == "font_size").unwrap();
    let selected = facts
        .iter()
        .filter(|r| r.key == "font_size")
        .collect::<Vec<_>>();
    assert!(!selected.is_empty());
    let mut target = (*r).clone();
    target.value = "46".into();
    let check = audit(&p, 0..p.duration, &target);
    assert!(!check.edits.is_empty());
    let mut history = emotion_project::History::new(std::sync::Arc::new(p.clone()));
    history
        .edit("Review", emotion_project::Author::You, check.edits)
        .unwrap();
    assert_ne!(**history.project(), p);
    assert!(history.undo());
    assert_eq!(**history.project(), p);
    let mut locked = p.clone();
    for t in &mut locked.tracks {
        t.locked = true;
    }
    assert!(audit(&locked, 0..locked.duration, &target).edits.is_empty());
    let mut next = p.clone();
    let c = next
        .clips
        .iter_mut()
        .find(|c| matches!(c.content, Content::Text { .. }))
        .unwrap();
    c.content.set_text("PRIVATE");
    c.content.set_font_size(31.);
    let lessons = observations(&p, &next);
    assert!(lessons.iter().any(|r| r.value == "31"));
    assert!(!format!("{lessons:?}{facts:?}").contains("PRIVATE"));
}
#[test]
fn excluding_either_end_of_a_move_preserves_the_original() {
    let before = Profile {
        id: uid(),
        name: "Kitchen".into(),
        groups: vec![
            Group {
                id: "a".into(),
                name: "General".into(),
                rules: vec![Rule {
                    id: "r".into(),
                    instruction: "Keep ambience".into(),
                    ..Default::default()
                }],
            },
            Group {
                id: "b".into(),
                name: "Sound".into(),
                rules: vec![],
            },
        ],
        ..Default::default()
    };
    let mut after = before.clone();
    after.groups[1].rules = std::mem::take(&mut after.groups[0].rules);
    let mut p = Proposal {
        before: before.clone(),
        after,
        reason: String::new(),
        variant: false,
    };
    for id in ["a", "b", "r"] {
        assert_eq!(p.partial(&[id.to_string()].into()).unwrap(), before);
    }
    p.after.groups.remove(0);
    assert!(p.partial(&["b".to_string()].into()).is_err());
}

#[test]
fn saved_case_changes_validate_before_replacing_and_preserve_other_cases() {
    let mut profile = Profile {
        briefs: vec!["dish=sauce".into(), "dish=cake".into()],
        ..Default::default()
    };
    for bad in ["", ",", "oops", "dish=cake", "dish=bread\ncountry=vn"] {
        assert!(replace_case(&mut profile, 0, bad).is_err());
        assert_eq!(profile.briefs[0], "dish=sauce");
    }
    replace_case(&mut profile, 0, "dish=bread, language=vi").unwrap();
    assert_eq!(profile.briefs, ["dish=bread, language=vi", "dish=cake"]);
}

#[test]
fn observations_keep_distinct_unstructured_notes() {
    let first = observation("", "", "Keep room tone", "Director");
    let second = observation("", "", "Start with a question", "Director");
    assert!(!same_observation(&first, &second));
    assert!(same_observation(&first, &first));
    let a = observation("color", "#222222", "Caption", "Local");
    let b = observation("color", "#222222", "Text", "Remote");
    assert!(same_observation(&a, &b));
}

#[test]
fn chat_retains_the_values_of_similarly_named_notes() {
    let a = observation("color", "#FFCC00", "Title", "Manual note");
    let b = observation("color", "#222222", "Title", "Manual note");
    assert_ne!(observation_text(&a), observation_text(&b));
    assert!(observation_text(&a).contains("color=#FFCC00"));
    let invalid = observation("color", "", "Title", "Manual note");
    assert!(invalid.validate_fields().is_err());
}
