//! These tests run the copier on the database of a made-up layout. See section
//! 7 of `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules
//! that they check.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use std::{fs, io};

use dispatchrr_core::{PermanentIdMaker, RequestStamp};
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, SaveMark, SavedRequest};
use dispatchrr_server_shell::database_copier::{DatabaseCopier, Pauses, Problem, RunningCopier};
use dispatchrr_server_shell::layout_access::LayoutAccess;
use serde_json::json;
use tempfile::{TempDir, tempdir};
use time::macros::utc_datetime;

type TestResult = Result<(), Box<dyn Error>>;

const LAYOUT_ID: &str = "3lzy4tq2wsk2b";
const REQUEST_IDS: [&str; 3] = ["3lzy4tq2wsk2c", "3lzy4tq2wsk2d", "3lzy4tq2wsk2e"];
const LONGEST_WAIT: Duration = Duration::from_secs(30);
const NO_PAUSES: Pauses = Pauses {
    after_change: Duration::ZERO,
    after_failure: Duration::ZERO,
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
