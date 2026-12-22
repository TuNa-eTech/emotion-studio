//! Read-only totals from the local audio journal. No provider calls on view.
use super::*;
use emotion_ai_runtime::{Job, State};
use std::collections::BTreeMap;

#[derive(Default)]
struct Totals {
    sent: usize,
    queued: usize,
    running: usize,
    uncertain: usize,
    completed: usize,
    reused: usize,
    duration_ms: u64,
    units: BTreeMap<String, u64>,
}

impl Totals {
    fn add(&mut self, job: &Job) {
        if job.reused.is_some() {
            self.reused += 1;
            return;
        }
        if job.state == State::Queued {
            self.queued += 1;
        }
        if !job.submitted {
            return;
        }
        self.sent += 1;
        self.running += usize::from(job.state == State::Running);
        self.uncertain += usize::from(job.state == State::Unknown);
        self.completed += usize::from(job.state == State::Ready);
        if let Some(out) = &job.output {
            self.duration_ms += u64::from(out.duration_ms);
            for (unit, amount) in &out.usage {
                let sum = self.units.entry(unit.clone()).or_default();
                *sum = sum.saturating_add(*amount);
            }
        }
    }
}

#[derive(Default)]
struct Usage<'a> {
    total: Totals,
    accounts: BTreeMap<(&'a str, &'a str), Totals>,
    tasks: BTreeMap<Task, usize>,
    undated: usize,
}

fn aggregate<'a>(data: &'a Data, project: Option<&str>, since: Option<u64>) -> Usage<'a> {
    let mut usage = Usage::default();
    for job in &data.jobs {
        if project.is_some_and(|p| job.project != p) || (!job.reserved() && job.reused.is_none()) {
            continue;
        }
        if job.activity_at.is_none() {
            usage.undated += 1;
        }
        if since.is_some_and(|start| job.activity_at.is_none_or(|time| time < start)) {
            continue;
        }
        usage.total.add(job);
        usage
            .accounts
            .entry((&job.request.target.provider, job.connection()))
            .or_default()
            .add(job);
        if job.submitted {
            *usage.tasks.entry(job.request.capability).or_default() += 1;
        }
    }
    usage
}

fn time(ms: u64) -> String {
    let seconds = (ms + 500) / 1000;
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn metric(title: &str, number: impl ToString, k: &Kit) -> El {
    col()
        .grow(1.)
        .min_w(0.)
        .gap(5.)
        .child(small(title, k).wrap())
        .child(
            text(number.to_string())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .wrap_anywhere(),
        )
}

fn pair(name: impl Into<String>, value: impl Into<String>, k: &Kit) -> El {
    buttons()
        .child(small(name, k).min_w(0.).grow(1.).wrap().wrap_anywhere())
        .child(text(value.into()).font(k.ty.ui_medium).color(k.c.text_base))
}

fn limit(used: usize, cap: u32) -> String {
    if cap == 0 {
        format!("{used} · unlimited")
    } else {
        format!("{used} / {cap}")
    }
}

pub(super) fn view(s: &Studio, d: &Data, project: &str, k: &Kit) -> Vec<El> {
    let ai = &s.ai;
    let days = ai.usage_days;
    let since = (days > 0).then(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .saturating_sub(u64::from(days) * 86400)
    });
    let usage = aggregate(d, ai.usage_project.then_some(project), since);
    let total = &usage.total;
    let mut summary = card_body()
        .child(select(
            "usage-scope",
            "Projects",
            vec![
                ("all".into(), "All projects".into()),
                ("current".into(), "Current project".into()),
            ],
            if ai.usage_project { "current" } else { "all" },
            k,
            |s, v| s.ai.usage_project = v == "current",
        ))
        .child(select(
            "usage-period",
            "Period",
            vec![
                ("0".into(), "All time".into()),
                ("7".into(), "Last 7 days".into()),
                ("30".into(), "Last 30 days".into()),
            ],
            &days.to_string(),
            k,
            |s, v| s.ai.usage_days = v.parse().unwrap_or_default(),
        ))
        .child(el().w_full().h(1.).fill(k.c.border_muted))
        .child(
            buttons()
                .child(metric("Requests sent", total.sent, k))
                .child(metric("Audio generated", time(total.duration_ms), k))
                .child(metric("Reused", total.reused, k)),
        )
        .child(label(
            format!(
                "{} completed · {} running · {} queued · {} uncertain",
                total.completed, total.running, total.queued, total.uncertain
            ),
            k,
        ));
    if usage.undated > 0 && since.is_some() {
        summary = summary.child(label(
            format!(
                "{} older entries without dates appear under All time.",
                usage.undated
            ),
            k,
        ));
    }
    let mut rows = vec![anchor(
        s,
        "Usage",
        group("Audio usage", vec![summary], k),
        k,
    )];
    let mut accounts = Vec::new();
    for ((provider, id), totals) in usage.accounts {
        let provider = match provider {
            "elevenlabs" => "ElevenLabs",
            "gemini" => "Gemini",
            name => name,
        };
        let account = d.config.account(id);
        let name = account.map_or_else(
            || {
                format!(
                    "Removed account · {}",
                    id.chars().take(6).collect::<String>()
                )
            },
            |a| a.label.clone(),
        );
        let mut body = card_body()
            .child(
                text(format!("{provider}  ·  {name}"))
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .wrap()
                    .wrap_anywhere(),
            )
            .child(pair(
                format!(
                    "{} sent · {} queued · {} reused",
                    totals.sent, totals.queued, totals.reused
                ),
                time(totals.duration_ms),
                k,
            ));
        for (unit, amount) in totals.units {
            let title = match unit.as_str() {
                "character-cost" => "Character cost",
                "total_tokens" => "Total tokens",
                "total_input_tokens" => "Input tokens",
                "total_output_tokens" => "Output tokens",
                other => other,
            };
            body = body.child(pair(title, amount.to_string(), k));
        }
        accounts.push(body);
    }
    if accounts.is_empty() {
        accounts.push(card_body().child(label("No audio requests in this selection.", k)));
    }
    rows.push(group("By account", accounts, k));
    if !usage.tasks.is_empty() {
        let mut body = card_body();
        for (task, count) in usage.tasks {
            body = body.child(pair(task.title(), count.to_string(), k));
        }
        rows.push(group("Requests by task", vec![body], k));
    }
    let mut caps = card_body();
    if !project.is_empty() {
        caps = caps.child(pair(
            "Current project",
            limit(d.counts("", project).1, d.config.project_limit),
            k,
        ));
    }
    for a in &d.config.accounts {
        caps = caps.child(pair(
            format!("{} · {}", a.label, a.provider),
            limit(d.counts(&a.id, project).0, a.request_limit),
            k,
        ));
    }
    caps = caps.child(label(
        "Caps include queued and uncertain requests across all dates. Edit limits in Accounts.",
        k,
    ));
    rows.push(group("Request limits · all time", vec![caps], k));
    rows.push(label("Based on the local audio journal. Reused results add no requests. Provider units appear only when reported. Audio duration is shown in hours, minutes and seconds.",k));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use emotion_ai_runtime::ResultInfo;
    use serde_json::json;

    fn sent(project: &str, provider: &str, unit: &str) -> Job {
        let mut job: Job = serde_json::from_value(json!({
            "id":1,"plan":1,"project":project,"request":{
                "capability":"speech.generate.v1","input":{"text":"Test","voice":"A"},
                "target":{"provider":provider,"connection":"one"}
            },
            "revision":"a","source":"","fingerprint":"test","state":"Ready","reason":"",
            "submitted":true
        }))
        .unwrap();
        job.output = Some(ResultInfo {
            usage: [(unit.to_owned(), 9)].into(),
            duration_ms: 1200,
            ..Default::default()
        });
        job
    }

    #[test]
    fn totals_keep_provider_units_separate_and_ignore_unsubmitted_work() {
        let a = sent("film", "gemini", "total_tokens");
        assert_eq!(a.activity_at, None);
        let mut b = sent("trailer", "elevenlabs", "character-cost");
        b.activity_at = Some(200);
        let mut reused = b.clone();
        reused.submitted = false;
        reused.reused = Some(1);
        let mut pending = b.clone();
        pending.state = State::Queued;
        pending.submitted = false;
        pending.output = None;
        let mut draft = pending.clone();
        draft.state = State::Review;
        let mut failed = pending.clone();
        failed.state = State::Failed;
        let mut unknown = pending.clone();
        unknown.state = State::Unknown;
        unknown.submitted = true;
        let d = Data {
            jobs: vec![a, b, reused, pending, draft, failed, unknown],
            ..Default::default()
        };
        let u = aggregate(&d, None, None);
        assert_eq!(
            (u.total.sent, u.total.completed, u.total.uncertain),
            (3, 2, 1)
        );
        assert_eq!(
            (u.total.queued, u.total.reused, u.total.duration_ms),
            (1, 1, 2400)
        );
        assert_eq!(u.tasks[&Task::Speech], 3);
        assert_eq!(u.accounts[&("gemini", "one")].units["total_tokens"], 9);
        assert_eq!(
            u.accounts[&("elevenlabs", "one")].units["character-cost"],
            9
        );
        assert_eq!(aggregate(&d, Some("film"), None).total.sent, 1);
        assert_eq!(aggregate(&d, None, Some(200)).total.sent, 2);
        assert_eq!(aggregate(&d, None, Some(201)).total.sent, 0);
        assert_eq!(aggregate(&d, Some("film"), Some(100)).undated, 1);
    }
}
