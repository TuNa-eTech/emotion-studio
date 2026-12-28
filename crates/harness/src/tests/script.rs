use super::*;
use proptest::prelude::*;

fn script(code: &str) -> Value {
    tool("script", json!({"code":code}))
}

#[test]
fn the_example_edits_alternate_captions_and_reads_use_the_draft() {
    let mut project = sample(4);
    project
        .scenes
        .insert("private".into(), "fn secret() {}".into());
    let case = Case::new(project);
    let definition = tools::catalog(true)
        .into_iter()
        .find(|t| t.name == "script")
        .unwrap()
        .definition;
    let example = definition["function"]["description"]
        .as_str()
        .unwrap()
        .split_once("Example: ")
        .unwrap()
        .1;
    let report = case.play(Script::new(vec![vec![
        script(example),
        script("console.log(project.clips.length); return [project.clips[1].content.Text.size,typeof project.scenes];"),
        script("project.title='Just local'; globalThis.mark=3; return project.title;"),
        script("return [project.title,typeof mark,typeof fetch,typeof require,typeof process,typeof std,typeof os,typeof readFile,typeof setTimeout];")
    ]]),case.request());
    let results = report.results(1);
    assert_eq!(report.log.calls.len(), 2);
    assert_eq!(report.log.saves, 1);
    assert_eq!(report.log.builds, 1);
    assert_eq!(report.disk.title, "Before");
    assert_eq!(json!(report.disk.clips[0])["content"]["Text"]["size"], 72.0);
    for index in [1, 3] {
        assert!(
            json!(report.disk.clips[index])["content"]["Text"]["size"]
                .as_f64()
                .unwrap()
                > 79.0
        );
    }
    assert!(results[0].contains("on 2 clips"), "{}", results[0]);
    assert!(results[1].starts_with("4\n[79."), "{}", results[1]);
    assert!(results[1].contains("undefined"));
    assert_eq!(results[2], "Just local");
    assert_eq!(results[3].matches("undefined").count(), 8);
    assert!(results[3].contains("Before"));
    assert!(rules().contains("Use script"));
}

#[test]
fn limits_imports_and_errors_leave_a_fresh_runtime_for_the_next_tool() {
    let case = Case::new(sample(1));
    for (body, reason) in [
        ("for (;;) {}", "500 ms"),
        ("return new ArrayBuffer(128 * 1024 * 1024);", "memory"),
        ("function deep(){return deep()} return deep();", "stack"),
        ("return 'a'.repeat(1024 * 1024);", "512 KiB"),
        ("import x from 'std'; return x;", "line 1"),
        ("return import('std');", "Imports"),
        ("import('std'); return 1;", "Imports"),
        ("const n=1;\nthrow new Error('bad cut');", "line 2: bad cut"),
        ("const n=1;\nreturn @;", "line 2"),
    ] {
        let report = case.play(
            Script::new(vec![vec![script(body), script("return 6 * 7;")]]),
            case.request(),
        );
        let results = report.results(1);
        assert!(
            results[0].contains("Not applied") && results[0].contains(reason),
            "{body} => {:.200}",
            results[0]
        );
        assert_eq!(results[1], "42");
        assert_eq!(report.disk, case.base);
        assert_eq!(report.log.saves, 0);
    }
}

#[test]
fn inputs_and_console_are_bounded() {
    let case = Case::new(sample(1));
    let report = case.play(
        Script::new(vec![vec![
            script(&" ".repeat(65 * 1024)),
            script("console.log('x'.repeat(100000)); return 'answer';"),
            script(
                "console.log('changed',1); return {edits:[{op:'project',fields:{title:'New'}}]};",
            ),
        ]]),
        case.request(),
    );
    let results = report.results(1);
    assert!(results[0].contains("64 KiB"));
    assert_eq!(results[1].len(), 4096 + "answer".len());
    assert!(results[1].ends_with("answer"));
    assert!(results[2].contains("changed 1"));
    assert_eq!(report.disk.title, "New");
    let mut large = sample(1);
    large.post.description = "a".repeat(4 * 1024 * 1024);
    let case = Case::new(large);
    let report = case.play(
        Script::new(vec![vec![script("return 42;")]]),
        case.request(),
    );
    assert!(report.results(1)[0].contains("4 MiB"));
}

#[test]
fn stop_interrupts_javascript_before_its_own_deadline() {
    let case = Case::new(sample(1));
    let mut model = Script::new(vec![vec![script("while(true){}"), title("Too late")]]);
    model.mode = Mode::StopScript;
    let start = Instant::now();
    let report = case.play(model, case.request());
    assert!(start.elapsed() < Duration::from_millis(450));
    assert_eq!(report.log.finishes, [Outcome::Stopped]);
    assert_eq!(report.disk, case.base);
    assert_eq!(report.log.calls.len(), 1);
    let saved = history::load(&case.request().folder, &report.session()).unwrap();
    assert_eq!(
        saved
            .last
            .iter()
            .filter(|m| m["role"] == "tool" && m["content"].as_str().unwrap().contains("Stopped"))
            .count(),
        2
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(36))]
    #[test]
    fn scripts_and_direct_edits_have_the_same_project_or_refusal(
        changes in prop::collection::vec((0usize..4,0usize..5,-45i32..100),1..6)
    ) {
        let edits = changes.into_iter().map(|(index,field,value)|{
            let key = ["start","duration","size","x","typo"][field];
            json!({"op":"set","id":format!("c{index}"),"fields":{key:value}})
        }).collect::<Vec<_>>();
        let args = json!({"edits":edits});
        let direct = Case::new(sample(3));
        let scripted = Case::new(sample(3));
        let first = direct.play(Script::new(vec![vec![tool("edit_project",args.clone())]]),direct.request());
        let second = scripted.play(Script::new(vec![vec![script(&format!("return {args};"))]]),scripted.request());
        prop_assert_eq!(first.results(1),second.results(1));
        prop_assert_eq!(first.disk,second.disk);
        prop_assert_eq!(first.log.saves,second.log.saves);
    }
}

#[test]
fn diagnostics_preserve_console_output_for_thrown_errors_and_refused_edits() {
    let report = play(vec![vec![
        script("console.log('picked', 7);\nthrow new Error('bad selection');"),
        script("console.log('try title'); return {edits:[{op:'set',id:'missing',fields:{x:2}}]};"),
    ]]);
    let results = report.results(1);
    assert!(results[0].contains("line 2: bad selection") && results[0].contains("picked 7"));
    assert!(
        results[1].contains("Nothing in this list was applied") && results[1].contains("try title")
    );
    assert_eq!(report.log.saves, 0);
}
