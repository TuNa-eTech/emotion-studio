use super::*;

#[test]
fn startup_and_daily_refresh_respect_opt_out_and_in_flight_work() {
    let mut u = Updates::new(true, None);
    assert!(u.due(0.0).is_none());
    u.startup();
    assert!(u.due(0.0).unwrap() > 0.);
    assert_eq!(u.due(30.), Some(0.));
    u.schedule(30., false);
    assert_eq!(u.due(31.), Some(DAY - 1.));
    u.phase = Phase::Installing;
    assert_eq!(u.due(30. + DAY), None);
    u.phase = Phase::Current;
    assert_eq!(u.due(30. + DAY), Some(0.));
    u.automatic = false;
    assert_eq!(u.due(30. + DAY), None);
}

#[test]
fn automatic_failure_retries_with_backoff_not_per_frame() {
    let mut u = Updates::new(true, None);
    u.startup();
    u.schedule(5., true);
    assert_eq!(u.due(5.), Some(3600.));
}

fn release() -> Release {
    Release {
        version: "2.0.0".into(),
        filename: "test".into(),
        url: String::new(),
        size: 10,
        sha256: "a".repeat(64),
    }
}

#[test]
fn manual_check_offers_first_and_rejects_withdrawn_or_replaced_assets() {
    let mut u = Updates::new(false, None);
    u.finish(1., false, Ok(Outcome::Checked(Some(release()))));
    assert!(matches!(u.phase, Phase::Available { .. }) && u.job.is_none());
    assert!(require_current(&release(), None).is_err());
    let mut replaced = release();
    replaced.sha256 = "b".repeat(64);
    assert!(require_current(&release(), Some(replaced)).is_err());
    assert!(require_current(&release(), Some(release())).is_ok());
    u.finish(2., false, Ok(Outcome::Checked(None)));
    assert!(u.selected.is_none() && matches!(u.phase, Phase::Current));
}

#[test]
fn cancelled_download_cannot_become_installable_after_late_completion() {
    let mut u = Updates::new(true, None);
    u.selected = Some(release());
    u.phase = Phase::Downloading {
        version: "2.0.0".into(),
        received: 0,
        size: 10,
    };
    u.job = Some(Job::spawn(true, |_| Ok(Outcome::Downloaded)));
    let transfer = u.job.as_ref().unwrap().progress.clone();
    u.cancel();
    assert!(u.job.is_none() && transfer.cancel.load(Ordering::Relaxed));
    assert!(matches!(u.phase, Phase::Available { .. }));
    u.prepare();
    assert!(u.job.is_none());
}

#[cfg(unix)]
#[test]
fn update_cache_must_be_a_private_directory() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("updates");
    private_cache(&dir).unwrap();
    let link = home.path().join("link");
    std::os::unix::fs::symlink(&dir, &link).unwrap();
    assert!(private_cache(&link).is_err());
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(private_cache(&dir).is_err());
}
