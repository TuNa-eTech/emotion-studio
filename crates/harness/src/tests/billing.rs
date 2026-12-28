use super::*;

#[test]
fn recovery_by_billing_and_key() {
    for (error, fates, count, same) in [
        (refused(Code::BadRequest), vec![], 1, false),
        (refused(Code::TurnBudgetExhausted), vec![], 1, false),
        (busy(Code::ProviderBusy, false), vec![], 2, false),
        (busy(Code::ProviderFailed, true), vec![], 1, false),
        (Trouble::Lost, vec![None], 2, true),
        (
            Trouble::Lost,
            vec![Some((State::Running, false)), Some((State::Failed, false))],
            2,
            false,
        ),
        (Trouble::Lost, vec![Some((State::Failed, true))], 1, false),
        (Trouble::Lost, vec![Some((State::Done, false))], 1, false),
        (
            Trouble::Lost,
            vec![Some((State::Running, false)); 21],
            1,
            false,
        ),
    ] {
        let c = Case::new(Project::new("Before"));
        let n = fates.len();
        let r = c.play(
            Script {
                replies: vec![Err(error)].into(),
                fates: fates.into(),
                ..Script::default()
            },
            c.request(),
        );
        assert_eq!(r.log.keys.len(), count);
        assert_eq!(r.log.lookups, n);
        if count > 1 {
            assert_eq!(r.log.keys[0] == r.log.keys[1], same)
        }
    }
    let c = Case::new(Project::new("Before"));
    let mut script = Script::new(vec![vec![title("Spring")]]);
    for _ in 0..2 {
        script
            .replies
            .push_back(Err(busy(Code::ContextTooLong, false)))
    }
    let r = c.play(script, c.request());
    assert_eq!(r.log.calls.len(), 3);
    assert!(r.results(2)[0].contains("omitted"));
    let r = c.play(
        Script {
            replies: (0..4)
                .map(|_| Err(busy(Code::ProviderBusy, false)))
                .collect(),
            ..Script::default()
        },
        c.request(),
    );
    assert_eq!(r.log.calls.len(), 3);
}

#[test]
fn finish_error_keeps_the_conversation_result() {
    let case = Case::new(sample(1));
    let mut model = Script::new(vec![vec![title("Spring")]]);
    model.finish_error = true;
    let report = case.play(model, case.request());
    assert_eq!(report.log.finishes, [Outcome::Completed]);
    assert_eq!(report.disk.title, "Spring");
    assert_eq!(report.events.last(), Some(&Event::Ended(Ok(()))));

    let model = Script {
        finish_error: true,
        replies: [Err(refused(Code::Unauthorized))].into(),
        ..Default::default()
    };
    let report = case.play(model, case.request());
    assert_eq!(report.log.finishes, [Outcome::Failed]);
    assert_eq!(
        report.events.last(),
        Some(&Event::Ended(Err(Failure::SignedOut)))
    );
}

#[test]
fn lost_lookup_polls_the_same_call_before_deciding_whether_to_retry() {
    for (fate, count) in [(None, 2), (Some((State::Done, true)), 1)] {
        let case = Case::new(sample(1));
        let model = Script {
            replies: [Err(Trouble::Lost)].into(),
            lost_lookups: 2,
            fates: [Some((State::Running, false)), fate].into(),
            ..Default::default()
        };
        let report = case.play(model, case.request());
        assert_eq!(report.log.lookups, 4);
        assert_eq!(report.log.keys.len(), count);
        assert_eq!(report.log.keys.first(), report.log.keys.last());
    }
}

#[test]
fn lost_lookup_and_running_share_a_poll_limit() {
    let case = Case::new(sample(1));
    let model = Script {
        replies: [Err(Trouble::Lost)].into(),
        lost_lookups: 2,
        fates: [Some((State::Running, false)), None].into(),
        ..Default::default()
    };
    let mut request = case.request();
    request.limits.polls = 2;
    let report = case.play(model, request);
    assert_eq!(report.log.lookups, 3);
    assert_eq!(report.log.keys.len(), 1);
    assert_eq!(report.log.finishes, [Outcome::Failed]);
}

#[test]
fn long_retry_after_reports_busy_without_waiting_or_retrying() {
    let case = Case::new(sample(1));
    let mut problem = busy(Code::ProviderTimeout, false);
    let Trouble::Stream(error) = &mut problem else {
        unreachable!()
    };
    error.error.retry_after_ms = Some(30_001);
    let model = Script {
        replies: [Err(problem)].into(),
        ..Default::default()
    };
    let mut request = case.request();
    request.limits.duration = Duration::from_millis(500);
    let report = case.play(model, request);
    assert_eq!(report.log.keys.len(), 1);
    assert!(
        matches!(report.events.last(), Some(Event::Ended(Err(Failure::Other(words)))) if words.contains("busy"))
    );
}

thread_local! {
    static CLOCK: std::cell::Cell<Instant> = std::cell::Cell::new(Instant::now());
}

pub(super) fn now() -> Instant {
    CLOCK.with(|clock| clock.get())
}

pub(super) fn advance_clock(duration: Duration) {
    CLOCK.with(|clock| clock.set(clock.get() + duration));
}

#[test]
fn time_spent_on_silent_lookups_counts_toward_forty_seconds() {
    let case = Case::new(sample(1));
    let model = Script {
        replies: [Err(Trouble::Lost)].into(),
        lost_lookups: 1,
        lookup_duration: Duration::from_secs(20),
        fates: [Some((State::Running, false)), None].into(),
        ..Default::default()
    };
    let mut request = case.request();
    request.limits.now = || CLOCK.with(|clock| clock.get());
    let report = case.play(model, request);
    assert_eq!(report.log.lookups, 2);
    assert_eq!(report.log.keys.len(), 1);
    assert_eq!(report.log.finishes, [Outcome::Failed]);
}

#[test]
fn refusal_keeps_amounts_and_dates_and_tolerates_future_codes() {
    let envelope: Refusal = serde_json::from_value(json!({"error":{
        "code":"insufficient_credit","message":"credits", "requiredCredits":80,
        "availableCredits":45, "shortfallCredits":35, "resetsAt":"2027-01-01"
    }}))
    .unwrap();
    let problem = Trouble::Refused(envelope.error);
    assert!(!problem.may_be_billed());
    let Trouble::Refused(reason) = problem else {
        unreachable!()
    };
    assert_eq!(reason.code, Code::InsufficientCredit);
    assert_eq!(reason.details["requiredCredits"], 80);
    assert_eq!(reason.details["availableCredits"], 45);
    assert_eq!(reason.details["shortfallCredits"], 35);
    assert_eq!(reason.details["resetsAt"], "2027-01-01");

    let reason: Reason =
        serde_json::from_value(json!({"code":"future_code","message":"new"})).unwrap();
    assert_eq!(reason.code, Code::Unknown);
    assert_eq!(
        recovery::failure(Trouble::Refused(reason)),
        recovery::failure(refused(Code::ProviderFailed))
    );
}

#[test]
fn trial_quota_may_have_no_reset_date() {
    for date in [None, Some("2027-01-01")] {
        let models: Models =
            serde_json::from_value(json!({"status":"ready", "models":[], "quota":{
                "kind":"chat","limit":50,"used":4,"held":1,"resetsAt":date
            }}))
            .unwrap();
        assert_eq!(models.quota.unwrap().resets_at.as_deref(), date);
    }
}

#[test]
fn fresh_keys_are_distinct_random_uuids() {
    let first = uuid::Uuid::parse_str(&key()).unwrap();
    let second = uuid::Uuid::parse_str(&key()).unwrap();
    assert_eq!(first.get_version(), Some(uuid::Version::Random));
    assert_eq!(first.get_variant(), uuid::Variant::RFC4122);
    assert_ne!(first, second);
}

#[test]
fn failed_record_is_not_a_limit_or_a_retry() {
    let case = Case::new(sample(1));
    let report = case.play(
        Script {
            replies: [Err(Trouble::Record)].into(),
            ..Default::default()
        },
        case.request(),
    );
    assert_eq!(report.log.finishes, [Outcome::Failed]);
    assert_eq!(report.log.calls.len(), 1);
    assert!(!report.log.interrupted);
    assert!(
        matches!(report.events.last(),Some(Event::Ended(Err(Failure::Other(words)))) if words=="Couldn't save the message record. Check disk space and permissions.")
    );
}
