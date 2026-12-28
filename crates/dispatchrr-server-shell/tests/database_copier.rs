//! These tests run the copier on the database of a made-up layout. See section
//! 7 of `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules
//! that they check.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use std::{fs, io};

use dispatchrr_core::{PermanentIdMaker, RequestStamp};
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, SaveMark, SavedRequest};
use dispatchrr_server_shell::database_copier::{DatabaseCopier, Pauses, Problem, RunningCopier};
use dispatchrr_server_shell::known_layouts::KnownLayout;
use dispatchrr_server_shell::layout_access::LayoutAccess;
use serde_json::json;
use tempfile::{TempDir, tempdir};
use time::UtcDateTime;
use time::macros::utc_datetime;

type TestResult = Result<(), Box<dyn Error>>;

const LAYOUT_ID: &str = "3lzy4tq2wsk2b";
const REQUEST_IDS: [&str; 3] = ["3lzy4tq2wsk2c", "3lzy4tq2wsk2d", "3lzy4tq2wsk2e"];
const LONGEST_WAIT: Duration = Duration::from_secs(30);
const NO_PAUSES: Pauses = Pauses {
    after_change: Duration::ZERO,
    after_failure: Duration::ZERO,
    between_contacts: LONGEST_WAIT,
};
/// The copier updates the time of the last contact every 10 milliseconds.
const OFTEN: Pauses = Pauses {
    between_contacts: Duration::from_millis(10),
    ..NO_PAUSES
};

/// `Club.jmri` is the layout's folder, and `data` is Dispatch-R's data folder.
struct Computer {
    folder: TempDir,
    database: Arc<Mutex<LayoutDatabase>>,
}

impl Computer {
    fn new() -> Result<Self, Box<dyn Error>> {
        let folder = tempdir()?;
        fs::create_dir(folder.path().join("data"))?;
        fs::create_dir(folder.path().join("Club.jmri"))?;
        let file = folder.path().join("data/layout.sqlite3");
        let database = LayoutDatabase::create(&file, LAYOUT_ID.parse()?)?;
        let database = Arc::new(Mutex::new(database));
        Ok(Self { folder, database })
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn known(&self) -> io::Result<KnownLayout> {
        let id = LAYOUT_ID.parse().map_err(io::Error::other)?;
        KnownLayout::open_at(&self.path("data"), id, &self.path("Club.jmri"))
    }

    fn start_copier(&self, pauses: Pauses) -> io::Result<RunningCopier> {
        self.start_with_check(pauses, || Ok(()))
    }

    fn start_with_check(
        &self,
        pauses: Pauses,
        check: impl Fn() -> Result<(), Problem> + Send + 'static,
    ) -> io::Result<RunningCopier> {
        let copier = DatabaseCopier {
            database: Arc::clone(&self.database),
            access: LayoutAccess::new(self.path("Club.jmri"), vec![]),
            known: self.known()?,
            temporary_file: self.path("data/layout.sqlite3.copy"),
            ids: PermanentIdMaker::new(7),
            pauses,
        };
        copier.start(check)
    }

    fn save(&self, request_id: &str, mark: SaveMark) -> TestResult {
        let request = SavedRequest {
            stamp: RequestStamp::of(&json!({ "id": request_id }))?,
            sender: RequestSender::Person(LAYOUT_ID.parse()?),
            saved_at: utc_datetime!(2026-12-24 18:00),
            save_mark: mark,
            changes: vec![],
            facts: BTreeMap::new(),
        };
        let database = self.database.lock();
        let mut database = database.map_err(|error| error.to_string())?;
        database.save(&request)?;
        Ok(())
    }

    fn copies(&self) -> Result<BTreeSet<String>, Box<dyn Error>> {
        let mut names = BTreeSet::new();

        for entry in fs::read_dir(self.path("Club.jmri/dispatch-r"))? {
            let name = entry?.file_name().to_string_lossy().into_owned();

            if name.ends_with(".sqlite3") {
                names.insert(name);
            }
        }

        Ok(names)
    }

    fn wait_for_copy(&self, name: &str) -> TestResult {
        let copy = self.path("Club.jmri/dispatch-r").join(name);
        let end = Instant::now() + LONGEST_WAIT;

        while !copy.exists() {
            if Instant::now() > end {
                return Err(format!("{name} is missing").into());
            }

            thread::yield_now();
        }

        Ok(())
    }

    // Each save puts its mark in the database. The mark in a copy shows the
    // last save that is in the copy.
    fn mark_in_copy(&self, name: &str) -> Result<Option<SaveMark>, Box<dyn Error>> {
        let copy = self.path("data/read.sqlite3");
        fs::copy(self.path("Club.jmri/dispatch-r").join(name), &copy)?;
        let database = LayoutDatabase::open_copy(&copy, LAYOUT_ID.parse()?)?;
        Ok(database.save_mark()?)
    }
}

// If the copier never stops, the test fails instead of waiting forever.
fn finish(copier: RunningCopier) -> TestResult {
    let (sender, answer) = channel();
    thread::spawn(move || sender.send(copier.finish()));
    let answer = answer.recv_timeout(LONGEST_WAIT)?;
    answer.map_err(|problem| problem.to_string().into())
}

fn names<const COUNT: usize>(names: [&str; COUNT]) -> BTreeSet<String> {
    names.map(str::to_owned).into()
}

#[test]
fn the_copier_copies_a_change_soon_after_the_save() -> TestResult {
    let computer = Computer::new()?;
    let copier = computer.start_copier(NO_PAUSES)?;
    computer.wait_for_copy("layout-1.sqlite3")?;

    computer.save(REQUEST_IDS[0], SaveMark([1; 16]))?;
    copier.database_changed();
    computer.wait_for_copy("layout-2.sqlite3")?;

    let mark = computer.mark_in_copy("layout-2.sqlite3")?;
    assert_eq!(mark, Some(SaveMark([1; 16])));
    finish(copier)
}

// The copier waits five seconds after a change. The changes in this test are
// much closer together.
#[test]
fn changes_soon_after_each_other_go_into_one_copy_when_dispatch_r_quits() -> TestResult {
    let computer = Computer::new()?;
    let copier = computer.start_copier(Pauses::default())?;

    for (id, mark) in REQUEST_IDS.into_iter().zip(1..) {
        computer.save(id, SaveMark([mark; 16]))?;
        copier.database_changed();
    }

    finish(copier)?;

    assert_eq!(computer.copies()?, names(["layout-1.sqlite3"]));
    let mark = computer.mark_in_copy("layout-1.sqlite3")?;
    assert_eq!(mark, Some(SaveMark([3; 16])));
    Ok(())
}

#[test]
fn no_copy_is_made_if_nothing_changed_since_the_last_copy() -> TestResult {
    let computer = Computer::new()?;
    let copier = computer.start_copier(NO_PAUSES)?;
    computer.wait_for_copy("layout-1.sqlite3")?;

    finish(copier)?;

    assert_eq!(computer.copies()?, names(["layout-1.sqlite3"]));
    Ok(())
}

#[test]
fn the_last_copy_fails_if_the_folder_cannot_be_written() -> TestResult {
    let computer = Computer::new()?;
    fs::remove_dir(computer.path("Club.jmri"))?;
    fs::write(computer.path("Club.jmri"), "not a folder")?;

    let copier = computer.start_copier(NO_PAUSES)?;

    let problem = finish(copier).unwrap_err().to_string();
    assert!(problem.contains("Club.jmri"), "{problem}");
    Ok(())
}

// Nobody changes the database in this test. The check fails twice, as if a
// network share were not connected.
#[test]
fn a_failed_copy_is_made_later_without_a_new_change() -> TestResult {
    let computer = Computer::new()?;
    let failures = AtomicU8::new(2);
    let check = move || {
        let left = failures.load(Ordering::Relaxed);

        if left == 0 {
            return Ok(());
        }

        failures.store(left - 1, Ordering::Relaxed);
        Err("the share is not connected".into())
    };

    let copier = computer.start_with_check(NO_PAUSES, check)?;

    computer.wait_for_copy("layout-1.sqlite3")?;
    finish(copier)
}

// After a computer was asleep, another program can have the data folder and the
// layout.
#[test]
fn nothing_changes_if_the_check_fails() -> TestResult {
    let computer = Computer::new()?;
    finish(computer.start_copier(NO_PAUSES)?)?;
    let check = || Err("another program has the layout".into());

    let copier = computer.start_with_check(NO_PAUSES, check)?;
    copier.database_changed();
    let problem = finish(copier).unwrap_err().to_string();

    assert_eq!(problem, "another program has the layout");
    assert_eq!(computer.copies()?, names(["layout-1.sqlite3"]));
    // A copy also changes a number in the database.
    finish(computer.start_copier(NO_PAUSES)?)?;
    assert_eq!(computer.copies()?, names(["layout-2.sqlite3"]));
    Ok(())
}

// A file named `backups` stands where the folder has to be. The older copy
// cannot be moved.
#[test]
fn a_saved_copy_is_not_made_again_if_an_older_copy_cannot_be_moved() -> TestResult {
    let computer = Computer::new()?;
    fs::create_dir(computer.path("Club.jmri/dispatch-r"))?;
    fs::write(computer.path("Club.jmri/dispatch-r/backups"), "")?;
    fs::write(computer.path("Club.jmri/dispatch-r/layout-1.sqlite3"), "")?;
    let copier = computer.start_copier(NO_PAUSES)?;
    computer.wait_for_copy("layout-2.sqlite3")?;

    finish(copier)?;

    let expected = names(["layout-1.sqlite3", "layout-2.sqlite3"]);
    assert_eq!(computer.copies()?, expected);
    Ok(())
}

#[test]
fn no_temporary_file_stays_in_the_data_folder() -> TestResult {
    let computer = Computer::new()?;

    finish(computer.start_copier(NO_PAUSES)?)?;

    assert_eq!(computer.copies()?, names(["layout-1.sqlite3"]));

    for entry in fs::read_dir(computer.path("data"))? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        assert!(!name.starts_with("layout.sqlite3.copy"), "{name}");
    }

    Ok(())
}

#[test]
fn the_note_gets_the_mark_and_the_time_of_each_copy() -> TestResult {
    let computer = Computer::new()?;
    let start = UtcDateTime::now() - Duration::from_secs(1);
    finish(computer.start_copier(NO_PAUSES)?)?;
    let known = computer.known()?;
    assert_eq!(known.mark_of_last_copy(), None);
    assert!(known.last_contact().is_some_and(|time| time > start));

    computer.save(REQUEST_IDS[0], SaveMark([1; 16]))?;
    finish(computer.start_copier(NO_PAUSES)?)?;
    let known = computer.known()?;
    assert_eq!(known.mark_of_last_copy(), Some(SaveMark([1; 16])));
    Ok(())
}

// The check deletes the folder that holds the note.
#[test]
fn a_copy_is_not_made_again_if_the_note_cannot_be_written() -> TestResult {
    let computer = Computer::new()?;
    let notes = computer.path("data/layouts");
    let check = move || Ok(fs::remove_dir_all(&notes)?);

    let copier = computer.start_with_check(NO_PAUSES, check)?;

    computer.wait_for_copy("layout-1.sqlite3")?;
    finish(copier)?;
    assert_eq!(computer.copies()?, names(["layout-1.sqlite3"]));
    Ok(())
}

#[test]
fn the_time_of_the_last_contact_changes_without_a_save() -> TestResult {
    let computer = Computer::new()?;
    let copier = computer.start_copier(OFTEN)?;
    computer.wait_for_copy("layout-1.sqlite3")?;
    let copied_at = UtcDateTime::now();
    let end = Instant::now() + LONGEST_WAIT;

    // The note stores the time in whole seconds.
    while computer.known()?.last_contact() <= Some(copied_at) {
        assert!(Instant::now() < end, "the time did not change");
        thread::yield_now();
    }

    finish(copier)?;
    assert_eq!(computer.copies()?, names(["layout-1.sqlite3"]));
    Ok(())
}

// Every test in this file writes to the same log. Only this test uses the
// message `the drive was unplugged`.
#[test]
fn each_outage_is_logged_once_while_nobody_changes_the_layout() -> TestResult {
    let computer = Computer::new()?;
    let log = computer.path("log.txt");
    let log_file = Arc::new(File::create(&log)?);
    tracing_subscriber::fmt().with_writer(log_file).init();
    let (sender, checks) = channel();
    let count = AtomicU8::new(0);
    let check = move || {
        let is_connected = matches!(count.fetch_add(1, Ordering::Relaxed), 0 | 3);
        sender.send(())?;
        is_connected
            .then_some(())
            .ok_or_else(|| "the drive was unplugged".into())
    };
    let copier = computer.start_with_check(OFTEN, check)?;

    wait_for_checks(&checks, 6)?;
    finish(copier)?;
    let text = fs::read_to_string(log)?;
    assert_eq!(text.matches("the drive was unplugged").count(), 2);
    Ok(())
}

// The drive is connected only for the first copy.
#[test]
fn the_time_of_the_last_contact_stays_if_the_check_fails() -> TestResult {
    let computer = Computer::new()?;
    let (sender, checks) = channel();
    let is_connected = AtomicBool::new(true);
    let check = move || {
        sender.send(())?;
        let was_connected = is_connected.swap(false, Ordering::Relaxed);
        was_connected
            .then_some(())
            .ok_or_else(|| "the share is not connected".into())
    };
    let copier = computer.start_with_check(OFTEN, check)?;
    computer.wait_for_copy("layout-1.sqlite3")?;

    time_of_last_contact_stays(&computer, &checks)?;
    finish(copier)
}

// A file server that loses its power can bring back an older copy.
#[test]
fn the_time_of_the_last_contact_stays_if_the_last_copy_is_lost() -> TestResult {
    let computer = Computer::new()?;
    let (sender, checks) = channel();
    let copier = computer.start_with_check(OFTEN, move || Ok(sender.send(())?))?;
    wait_for_checks(&checks, 3)?;
    let extras = computer.path("Club.jmri/dispatch-r");
    let older_copy = extras.join("layout-0.sqlite3");
    fs::rename(extras.join("layout-1.sqlite3"), older_copy)?;

    time_of_last_contact_stays(&computer, &checks)?;
    finish(copier)
}

fn wait_for_checks(checks: &Receiver<()>, count: u8) -> TestResult {
    for _ in 0..count {
        checks.recv_timeout(LONGEST_WAIT)?;
    }

    Ok(())
}

// The note stores the time in whole seconds, so a new time shows after one
// second.
fn time_of_last_contact_stays(computer: &Computer, checks: &Receiver<()>) -> TestResult {
    // The copier may be writing a time now. After two new checks, it is done.
    checks.try_iter().for_each(drop);
    wait_for_checks(checks, 2)?;
    let time = computer.known()?.last_contact();
    let end = Instant::now() + Duration::from_millis(1100);

    while Instant::now() < end {
        wait_for_checks(checks, 1)?;
    }

    assert_eq!(computer.known()?.last_contact(), time);
    Ok(())
}
