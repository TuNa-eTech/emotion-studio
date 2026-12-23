//! Acceptance is an observation made by the reviewer, never inferred from green CI.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn percent(a: u64, b: u64) -> Value {
    if b == 0 {
        Value::Null
    } else {
        json!((1000.0 * a as f64 / b as f64).round() / 10.0)
    }
}

fn summarize(input: &str) -> Result<Value> {
    let mut ids = BTreeSet::new();
    let (mut first, mut rework, mut regression, mut early, mut late, mut eligible, mut tested) =
        (0, 0, 0, 0u64, 0u64, 0, 0);
    let mut durations = vec![];
    for line in input.lines().filter(|line| !line.trim().is_empty()) {
        let row: Value = serde_json::from_str(line)?;
        let id = row["task"].as_str().context("task ID")?;
        ensure!(
            !id.trim().is_empty() && ids.insert(id.to_string()),
            "blank or duplicate task ID: {id}"
        );
        let flag = |key: &str| {
            row[key]
                .as_bool()
                .with_context(|| format!("{id}: missing boolean {key}"))
        };
        first += u64::from(flag("first_pass")?);
        rework += u64::from(flag("ai_rework")?);
        regression += u64::from(flag("regression")?);
        for (key, total) in [("early", &mut early), ("late", &mut late)] {
            *total = total
                .checked_add(
                    row[key]
                        .as_u64()
                        .with_context(|| format!("{id}: invalid {key}"))?,
                )
                .context("defect count overflow")?;
        }
        match row
            .get("regression_test")
            .context("regression_test: true, false or null")?
        {
            Value::Bool(has_test) => {
                eligible += 1;
                tested += u64::from(*has_test);
            }
            Value::Null => {}
            _ => anyhow::bail!("invalid regression_test for {id}"),
        }
        if let Some(t) = row.get("quick_ms") {
            durations.push(t.as_u64().context("quick_ms must be an unsigned integer")?);
        }
    }
    let n = ids.len() as u64;
    ensure!(n > 0, "empty acceptance ledger");
    durations.sort_unstable();
    let mid = durations.len() / 2;
    let median = if durations.is_empty() {
        Value::Null
    } else {
        json!((durations[mid] as f64 + durations[(durations.len() - 1) / 2] as f64) / 2.)
    };
    Ok(json!({
        "tasks":n,"first_pass_pct":percent(first,n),"ai_rework_pct":percent(rework,n),
        "regression_pct":percent(regression,n),"early_detection_pct":percent(early,early.checked_add(late).context("defect count overflow")?),
        "eligible_fixes":eligible,"regression_test_pct":percent(tested,eligible),
        "quick_samples":durations.len(),"median_quick_ms":median
    }))
}

pub fn run(args: &[String]) -> Result<()> {
    let [path] = args else {
        anyhow::bail!("usage: cargo xtask metrics <accepted-tasks.jsonl>")
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&summarize(&std::fs::read_to_string(path)?)?)?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinct_tasks_and_denominators() {
        let a = r#"{"task":"a","first_pass":true,"ai_rework":false,"regression":false,"early":0,"late":0,"regression_test":null,"quick_ms":10}"#;
        let b = r#"{"task":"b","first_pass":false,"ai_rework":true,"regression":true,"early":3,"late":1,"regression_test":true,"quick_ms":20}"#;
        assert!(summarize(&format!("{a}\n{a}")).is_err());
        assert!(summarize(a).unwrap()["regression_test_pct"].is_null());
        let result = summarize(&format!("{a}\n{b}")).unwrap();
        assert_eq!(result["first_pass_pct"], 50.);
        assert_eq!(result["early_detection_pct"], 75.);
        assert_eq!(result["median_quick_ms"], 15.);
        assert_eq!(result["regression_test_pct"], 100.);
    }
}
