use super::{Condition, Context, Profile, Resolution, Result, check_text};
use std::collections::BTreeMap;
use unicode_normalization::UnicodeNormalization;

/// Equality respects accents (unlike library search), and ignores case,
/// surrounding spaces and differences in Unicode representation.
fn normalized(value: &str) -> String {
    value.trim().nfc().flat_map(char::to_lowercase).collect()
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

fn bounds(s: &str) -> Option<(f64, f64)> {
    let (min, max) = s.split_once("..")?;
    let pair = (number(min)?, number(max)?);
    (pair.0 <= pair.1).then_some(pair)
}

impl Condition {
    pub(super) fn validate(&self) -> Result<()> {
        check_text(&self.key, 1024, "condition name")?;
        check_text(&self.value, 8192, "condition value")?;
        match self.op.as_str() {
            "eq" => Ok(()),
            "in" if self.value.split(',').all(|s| !s.trim().is_empty()) => Ok(()),
            "range" if bounds(&self.value).is_some() => Ok(()),
            _ => Err(
                "Use eq, in with a comma-separated list, or range with bounds like 10..20.".into(),
            ),
        }
    }

    fn accepts(&self, input: &str) -> bool {
        match self.op.as_str() {
            "eq" => normalized(&self.value) == input,
            "in" => self.value.split(',').any(|v| normalized(v) == input),
            "range" => bounds(&self.value)
                .zip(number(input))
                .is_some_and(|((a, b), n)| (a..=b).contains(&n)),
            _ => false,
        }
    }
}

/// Trial briefs and editor requests share this decision. A definite mismatch
/// wins over missing data. A missing fact never makes a rule unconditional.
pub fn resolve(profile: &Profile, context: &Context) -> Resolution {
    let mut context: Context = context
        .iter()
        .filter(|(_, value)| !value.trim().is_empty())
        .map(|(key, value)| (normalized(key), normalized(value)))
        .collect();
    if !profile.language.trim().is_empty() {
        context
            .entry("language".into())
            .or_insert_with(|| normalized(&profile.language));
    }
    let mut result = Resolution::default();
    let mut required: BTreeMap<String, &str> = BTreeMap::new();
    'rules: for rule in profile.groups.iter().flat_map(|g| &g.rules) {
        let text = &rule.instruction;
        if !rule.enabled {
            result.skipped.push(format!("Disabled · {text}"));
            continue;
        }
        let mut missing = Vec::new();
        for c in &rule.when {
            match context.get(&normalized(&c.key)) {
                None => missing.push(c.key.as_str()),
                Some(input) if !c.accepts(input) => {
                    result.skipped.push(format!(
                        "{} {} {} does not match {input} · {text}",
                        c.key, c.op, c.value
                    ));
                    continue 'rules;
                }
                _ => (),
            }
        }
        if !missing.is_empty() {
            result
                .missing
                .push(format!("Needs {} · {text}", missing.join(", ")));
            continue;
        }
        if rule.priority == "must"
            && !rule.key.trim().is_empty()
            && let Some(previous) = required.insert(normalized(&rule.key), &rule.value)
            && normalized(previous) != normalized(&rule.value)
        {
            result.conflicts.push(format!(
                "Two required values for {} · {previous} and {}",
                rule.key, rule.value
            ));
        }
        result.matched.push(rule.clone());
    }
    result
}
