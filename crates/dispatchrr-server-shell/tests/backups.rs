//! Tests how Dispatch-R names backup folders and which old versions it deletes.
//! The rules come from section 6 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md`.

use std::error::Error;
use std::fs;
use std::path::PathBuf;

use dispatchrr_server_shell::backups::{backup_folder, backup_folders, outdated};
use dispatchrr_server_shell::layout_access::LayoutAccess;
use tempfile::tempdir;
use time::macros::utc_datetime;
use time::{Duration, UtcDateTime};

type TestResult = Result<(), Box<dyn Error>>;

const SAVE: &str = "3m2vhcx4n7k2e";

/// Returns the times of the versions that stay.
fn kept_at(now: UtcDateTime, times: &[UtcDateTime]) -> Vec<UtcDateTime> {
    let file = |time: &UtcDateTime| PathBuf::from(time.to_string());
    let versions = times.iter().map(|time| (*time, file(time))).collect();
    let outdated = outdated(versions, now);
    let kept = times.iter().filter(|time| !outdated.contains(&file(time)));
    kept.copied().collect()
}

#[test]
fn a_backup_folder_has_the_time_and_the_id_of_the_save() -> TestResult {
    let layout = tempdir()?;
    let access = LayoutAccess::new(layout.path().to_owned(), vec![]);
    let time = utc_datetime!(2026-12-24 18:30:05);

    let folder = backup_folder(&access, time, SAVE.parse()?)?;

    let expected = format!("dispatch-r/backups/2026-12-24T18-30-05Z.{SAVE}");
    assert_eq!(folder, layout.path().join(expected));
    assert_eq!(backup_folders(&access)?, []);
    fs::create_dir_all(&folder)?;
    assert_eq!(backup_folders(&access)?, [(time, folder)]);
    Ok(())
}

#[test]
fn a_folder_that_a_person_made_is_not_listed() -> TestResult {
    let layout = tempdir()?;
    let access = LayoutAccess::new(layout.path().to_owned(), vec![]);
    let backups = layout.path().join("dispatch-r/backups");

    for name in [
        "before the show".to_owned(),
        "2026-12-24T18-30-05Z".to_owned(),
        "2026-12-24T18-30-05Z.old".to_owned(),
        format!("2026-12-24.{SAVE}"),
    ] {
        fs::create_dir_all(backups.join(name))?;
    }

    assert_eq!(backup_folders(&access)?, []);
    Ok(())
}

// A folder has no fixed order, so the times are mixed up.
#[test]
fn the_first_version_of_each_hour_stays_for_a_day() {
    let times = [
        utc_datetime!(2026-12-24 18:20),
        utc_datetime!(2026-12-24 17:05),
        utc_datetime!(2026-12-24 18:00),
        utc_datetime!(2026-12-24 17:40),
    ];
    let kept = kept_at(utc_datetime!(2026-12-24 18:30), &times);
    assert_eq!(kept, [times[1], times[2]]);
}

#[test]
fn after_a_day_only_the_first_version_of_each_day_stays() {
    // The version from noon is exactly a day old.
    let times = [
        utc_datetime!(2026-12-22 09:00),
        utc_datetime!(2026-12-22 10:00),
        utc_datetime!(2026-12-23 09:00),
        utc_datetime!(2026-12-23 10:00),
        utc_datetime!(2026-12-23 12:00),
    ];
    let kept = kept_at(utc_datetime!(2026-12-24 12:00), &times);
    assert_eq!(kept, [times[0], times[2], times[4]]);
}

#[test]
fn a_version_stays_for_at_most_thirty_days() {
    let now = utc_datetime!(2026-12-25 12:00);
    let limit = now - Duration::days(30);
    let times = [limit - Duration::DAY, limit];
    assert_eq!(kept_at(now, &times), [limit]);
}
