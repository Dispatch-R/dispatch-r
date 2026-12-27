//! These tests copy the database of a made-up layout into the layout's folder.
//! See section 7 of `docs/architecture/0007-saving-changes-to-a-layout.md` for
//! the rules that they check.

use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use dispatchrr_layout_data::LayoutDatabase;
use dispatchrr_server_shell::database_copy::{
    DatabaseCopy, DatabaseCopyError, copy_database, delete_old_backups, newest_copy_number,
    remove_unfinished_copies, write_database_copy,
};
use dispatchrr_server_shell::layout_access::LayoutAccess;
use tempfile::{TempDir, tempdir};
use time::macros::utc_datetime;

type TestResult = Result<(), Box<dyn Error>>;

const LAYOUT_ID: &str = "3lzy4tq2wsk2b";
const TEMPORARY_FILE: &str = "data/layout.sqlite3.copy";
const BACKUPS: &str = "Club.jmri/dispatch-r/backups/2026-12-24";
const COPIES_IN_BACKUPS: &str = "Club.jmri/dispatch-r/backups/2026-12-24/dispatch-r";

/// `Club.jmri` is the layout's folder, and `data` is Dispatch-R's data folder.
struct Computer {
    folder: TempDir,
    access: LayoutAccess,
    database: LayoutDatabase,
}

impl Computer {
    fn new() -> Result<Self, Box<dyn Error>> {
        let folder = tempdir()?;
        fs::create_dir(folder.path().join("data"))?;
        fs::create_dir(folder.path().join("Club.jmri"))?;
        fs::write(folder.path().join("Club.jmri/roster.xml"), "PHW 10")?;
        let access = LayoutAccess::new(folder.path().join("Club.jmri"), vec![]);
        let file = folder.path().join("data/layout.sqlite3");
        let database = LayoutDatabase::create(&file, LAYOUT_ID.parse()?)?;
        Ok(Self {
            folder,
            access,
            database,
        })
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn copy_database(&mut self) -> Result<DatabaseCopy, DatabaseCopyError> {
        let newest = newest_copy_number(&self.access)?;
        let temporary_file = self.path(TEMPORARY_FILE);
        copy_database(&mut self.database, &temporary_file, newest)
    }

    fn write_copy(&mut self) -> Result<PathBuf, DatabaseCopyError> {
        let copy = self.copy_database()?;
        write_database_copy(&self.access, &copy, &self.path(BACKUPS))
    }

    fn put_in_extras(&self, name: &str, contents: &str) -> TestResult {
        fs::create_dir_all(self.path("Club.jmri/dispatch-r"))?;
        fs::write(self.path("Club.jmri/dispatch-r").join(name), contents)?;
        Ok(())
    }

    // The list has no folders in it.
    fn names_in(&self, folder: &str) -> Result<BTreeSet<String>, Box<dyn Error>> {
        let mut names = BTreeSet::new();

        for entry in fs::read_dir(self.path(folder))? {
            let entry = entry?;

            if entry.file_type()?.is_file() {
                names.insert(entry.file_name().to_string_lossy().into_owned());
            }
        }

        Ok(names)
    }
}

fn names<const COUNT: usize>(names: [&str; COUNT]) -> BTreeSet<String> {
    names.map(str::to_owned).into()
}

fn check_database(file: &Path) -> TestResult {
    LayoutDatabase::open(file, LAYOUT_ID.parse()?)?;
    Ok(())
}

#[test]
fn the_first_copy_goes_into_the_extras() -> TestResult {
    let mut computer = Computer::new()?;

    let copy = computer.write_copy()?;

    assert_eq!(copy, computer.path("Club.jmri/dispatch-r/layout-1.sqlite3"));
    assert_eq!(computer.names_in("Club.jmri")?, names(["roster.xml"]));
    let extras = computer.names_in("Club.jmri/dispatch-r")?;
    assert_eq!(extras, names(["layout-1.sqlite3"]));
    check_database(&copy)?;
    Ok(())
}

#[test]
fn an_older_copy_becomes_a_backup() -> TestResult {
    let mut computer = Computer::new()?;
    let first = fs::read(computer.write_copy()?)?;

    computer.write_copy()?;

    let extras = computer.names_in("Club.jmri/dispatch-r")?;
    assert_eq!(extras, names(["layout-2.sqlite3"]));
    let backup = fs::read(computer.path(COPIES_IN_BACKUPS).join("layout-1.sqlite3"))?;
    assert!(backup == first, "the backup differs from the first copy");
    Ok(())
}

// Another install can write a copy with a higher number. If Dispatch-R stops
// before the older copies have moved, several copies are left.
#[test]
fn a_new_copy_has_the_highest_number_and_every_older_copy_moves() -> TestResult {
    let mut computer = Computer::new()?;
    computer.put_in_extras("layout-9.sqlite3", "nine")?;
    computer.put_in_extras("layout-40.sqlite3", "forty")?;

    computer.write_copy()?;

    let extras = computer.names_in("Club.jmri/dispatch-r")?;
    assert_eq!(extras, names(["layout-41.sqlite3"]));
    let backups = computer.names_in(COPIES_IN_BACKUPS)?;
    assert_eq!(backups, names(["layout-9.sqlite3", "layout-40.sqlite3"]));
    Ok(())
}

// A layout can come from a stranger. A file with an odd name must not use up
// the numbers of the copies.
#[test]
fn a_file_with_a_very_high_number_does_not_stop_the_copies() -> TestResult {
    let mut computer = Computer::new()?;
    let odd_names = ["layout-4294967294.sqlite3", "layout-4294967295.sqlite3"];

    for name in odd_names {
        computer.put_in_extras(name, "not a copy")?;
    }

    computer.write_copy()?;
    computer.write_copy()?;

    let mut expected = names(odd_names);
    expected.insert("layout-2.sqlite3".to_owned());
    assert_eq!(computer.names_in("Club.jmri/dispatch-r")?, expected);
    Ok(())
}

// The first new copy gets the number 1,000,000,001. That copy still has to move
// to the backups when the second new copy is written.
#[test]
fn copies_above_the_limit_still_move_to_the_backups() -> TestResult {
    let mut computer = Computer::new()?;
    computer.put_in_extras("layout-1000000000.sqlite3", "not a copy")?;

    computer.write_copy()?;
    computer.write_copy()?;

    let extras = computer.names_in("Club.jmri/dispatch-r")?;
    assert_eq!(extras, names(["layout-1000000002.sqlite3"]));
    Ok(())
}

#[test]
fn an_unfinished_copy_above_the_limit_is_removed() -> TestResult {
    let computer = Computer::new()?;
    computer.put_in_extras("layout-1000000003.sqlite3.new", "half")?;

    remove_unfinished_copies(&computer.access)?;

    assert_eq!(computer.names_in("Club.jmri/dispatch-r")?, names([]));
    Ok(())
}

// Another install can write a newer copy between the two steps.
#[test]
fn a_newer_copy_stays() -> TestResult {
    let mut computer = Computer::new()?;
    let copy = computer.copy_database()?;
    computer.put_in_extras("layout-2.sqlite3", "two")?;

    write_database_copy(&computer.access, &copy, &computer.path(BACKUPS))?;

    let extras = computer.names_in("Club.jmri/dispatch-r")?;
    assert_eq!(extras, names(["layout-1.sqlite3", "layout-2.sqlite3"]));
    Ok(())
}

#[test]
fn other_files_in_the_extras_stay() -> TestResult {
    let mut computer = Computer::new()?;
    let others = [
        "in-use.json",
        "layout-old.sqlite3",
        "layout-007.sqlite3",
        "layout-3.sqlite3.txt",
    ];

    for name in others {
        computer.put_in_extras(name, "not a copy")?;
    }

    computer.write_copy()?;

    let mut expected = names(others);
    expected.insert("layout-1.sqlite3".to_owned());
    assert_eq!(computer.names_in("Club.jmri/dispatch-r")?, expected);
    Ok(())
}

#[test]
fn the_temporary_file_of_a_stopped_copy_is_replaced() -> TestResult {
    let mut computer = Computer::new()?;
    fs::write(computer.path(TEMPORARY_FILE), "half of an older copy")?;

    let copy = computer.write_copy()?;

    check_database(&copy)?;
    assert!(!computer.path(TEMPORARY_FILE).exists());
    Ok(())
}

#[test]
fn an_error_gives_its_reason() -> TestResult {
    let mut computer = Computer::new()?;
    fs::create_dir(computer.path(TEMPORARY_FILE))?;

    let failure = computer.write_copy().err().ok_or("the copy was written")?;

    assert!(
        matches!(failure, DatabaseCopyError::TemporaryFile(_)),
        "{failure:?}"
    );
    let reason = failure.source().ok_or("the error has no source")?;
    assert!(failure.to_string().ends_with(&reason.to_string()));
    Ok(())
}

// Each file in a backup folder keeps its path from the layout's folder.
#[test]
fn old_backups_are_deleted_and_the_newest_one_stays() -> TestResult {
    let mut computer = Computer::new()?;
    let folders = ["10", "20", "25", "30"].map(|minute| {
        format!("Club.jmri/dispatch-r/backups/2026-12-24T18-{minute}-00Z.3m2vhcx4n7k2e")
    });
    computer.write_copy()?;

    for folder in &folders {
        let copy = computer.copy_database()?;
        write_database_copy(&computer.access, &copy, &computer.path(folder))?;
    }

    fs::write(computer.path(&folders[2]).join("roster.xml"), "PHW 10")?;
    delete_old_backups(&computer.access, utc_datetime!(2026-12-24 18:30))?;

    let first = computer.names_in(&format!("{}/dispatch-r", folders[0]))?;
    assert_eq!(first, names(["layout-1.sqlite3"]));
    assert!(!computer.path(&folders[1]).exists());
    assert!(!computer.path(&folders[2]).join("dispatch-r").exists());
    assert_eq!(computer.names_in(&folders[2])?, names(["roster.xml"]));
    let last = computer.names_in(&format!("{}/dispatch-r", folders[3]))?;
    assert_eq!(last, names(["layout-4.sqlite3"]));
    Ok(())
}

// The clock was a year ahead when the older of the two copies was replaced.
#[test]
fn the_newest_backup_stays_however_old_it_is() -> TestResult {
    let mut computer = Computer::new()?;
    computer.write_copy()?;
    let folders = ["2026-12-24", "2025-12-24"]
        .map(|day| format!("Club.jmri/dispatch-r/backups/{day}T18-30-00Z.3m2vhcx4n7k2e"));

    for folder in &folders {
        let copy = computer.copy_database()?;
        write_database_copy(&computer.access, &copy, &computer.path(folder))?;
    }

    // A stranger can put a file with a high number in the backups.
    let odd_copy = computer
        .path(&folders[0])
        .join("dispatch-r/layout-4294967295.sqlite3");
    fs::write(odd_copy, "not a copy")?;
    delete_old_backups(&computer.access, utc_datetime!(2027-12-24 18:30))?;

    assert!(!computer.path(&folders[0]).exists());
    let newest = computer.names_in(&format!("{}/dispatch-r", folders[1]))?;
    assert_eq!(newest, names(["layout-2.sqlite3"]));
    Ok(())
}

#[test]
fn an_unfinished_copy_is_removed() -> TestResult {
    let computer = Computer::new()?;
    computer.put_in_extras("layout-7.sqlite3", "seven")?;
    computer.put_in_extras("layout-8.sqlite3.new", "half of eight")?;

    remove_unfinished_copies(&computer.access)?;

    let extras = computer.names_in("Club.jmri/dispatch-r")?;
    assert_eq!(extras, names(["layout-7.sqlite3"]));
    Ok(())
}

// If the disk is full, every try can leave part of a file. The next try needs
// the space that this part takes.
#[test]
fn a_new_copy_first_removes_an_unfinished_one() -> TestResult {
    let mut computer = Computer::new()?;
    computer.put_in_extras("layout-8.sqlite3.new", "half of eight")?;

    computer.write_copy()?;

    let extras = computer.names_in("Club.jmri/dispatch-r")?;
    assert_eq!(extras, names(["layout-1.sqlite3"]));
    Ok(())
}

#[test]
fn an_older_copy_stays_if_no_new_copy_can_be_written() -> TestResult {
    let mut computer = Computer::new()?;
    let first = computer.write_copy()?;
    // Dispatch-R cannot remove a folder as if it were an unfinished copy.
    fs::create_dir(computer.path("Club.jmri/dispatch-r/layout-2.sqlite3.new"))?;

    let failure = computer.write_copy().err().ok_or("the copy was written")?;

    assert!(
        matches!(failure, DatabaseCopyError::Folder(_)),
        "{failure:?}"
    );
    check_database(&first)?;
    Ok(())
}

#[test]
fn a_new_copy_stays_if_the_older_copy_cannot_move() -> TestResult {
    let mut computer = Computer::new()?;
    computer.write_copy()?;
    fs::create_dir_all(computer.path(COPIES_IN_BACKUPS))?;
    fs::write(
        computer.path(COPIES_IN_BACKUPS).join("layout-1.sqlite3"),
        "a backup",
    )?;

    let failure = computer.write_copy().err().ok_or("the copy was written")?;

    assert!(
        matches!(failure, DatabaseCopyError::OlderCopy(_)),
        "{failure:?}"
    );
    assert!(
        failure
            .to_string()
            .contains("new copy of the database is saved")
    );
    assert!(failure.source().is_some());
    let extras = computer.names_in("Club.jmri/dispatch-r")?;
    assert_eq!(extras, names(["layout-1.sqlite3", "layout-2.sqlite3"]));
    let backup = fs::read_to_string(computer.path(COPIES_IN_BACKUPS).join("layout-1.sqlite3"))?;
    assert_eq!(backup, "a backup");
    Ok(())
}

#[test]
fn a_missing_layout_folder_is_not_made() -> TestResult {
    let mut computer = Computer::new()?;
    fs::remove_dir_all(computer.path("Club.jmri"))?;

    let failure = computer.write_copy().err().ok_or("the copy was written")?;

    assert!(
        matches!(failure, DatabaseCopyError::Folder(_)),
        "{failure:?}"
    );
    assert!(!computer.path("Club.jmri").exists());
    Ok(())
}
