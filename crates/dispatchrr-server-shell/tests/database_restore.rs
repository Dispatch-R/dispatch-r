//! These tests restore the database of a made-up layout from its copies. See
//! section 7 of `docs/architecture/0007-saving-changes-to-a-layout.md` for the
//! rules that they check.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use dispatchrr_core::{PermanentId, RequestStamp};
use dispatchrr_layout_data::{LayoutDatabase, OpenError, RequestSender, SaveMark, SavedRequest};
use dispatchrr_server_shell::database_restore::{RestoreError, RestoredCopy, restore_database};
use dispatchrr_server_shell::layout_access::LayoutAccess;
use serde_json::json;
use tempfile::{TempDir, tempdir};
use time::UtcDateTime;
use time::macros::utc_datetime;

type TestResult = Result<(), Box<dyn Error>>;

const LAYOUT_ID: &str = "3lzy4tq2wsk2b";
const OTHER_LAYOUT_ID: &str = "3lzy4tq2wsk2z";
const REQUEST_ID: &str = "3lzy4tq2wsk2c";
const OLDER: UtcDateTime = utc_datetime!(2026-12-24 18:00);
const NEWER: UtcDateTime = utc_datetime!(2026-12-24 19:00);

/// `Club.jmri` is the layout's folder, and `data` is Dispatch-R's data folder.
struct Computer {
    folder: TempDir,
    layout_id: PermanentId,
}

impl Computer {
    fn new() -> Result<Self, Box<dyn Error>> {
        let folder = tempdir()?;
        fs::create_dir(folder.path().join("data"))?;
        fs::create_dir_all(folder.path().join("Club.jmri/dispatch-r"))?;
        let layout_id = LAYOUT_ID.parse()?;
        Ok(Self { folder, layout_id })
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn extras(&self, name: &str) -> PathBuf {
        self.path("Club.jmri/dispatch-r").join(name)
    }

    // `minute` is the time of the backup.
    fn backup(&self, minute: u8, name: &str) -> Result<PathBuf, Box<dyn Error>> {
        let folder = format!("backups/2026-12-24T18-{minute:02}-00Z.{REQUEST_ID}/dispatch-r");
        let folder = self.extras(&folder);
        fs::create_dir_all(&folder)?;
        Ok(folder.join(name))
    }

    fn write_copy(&self, file: &Path, layout_id: &str, saved_at: UtcDateTime) -> TestResult {
        let work = self.path("work.sqlite3");
        let mut database = LayoutDatabase::create(&work, layout_id.parse()?)?;
        database.save(&SavedRequest {
            stamp: RequestStamp::of(&json!({ "id": REQUEST_ID }))?,
            sender: RequestSender::Person(self.layout_id),
            saved_at,
            save_mark: SaveMark([1; 16]),
            changes: vec![],
            facts: BTreeMap::new(),
        })?;
        database.copy_into(file, 0)?;
        database.close()?;
        fs::remove_file(work)?;
        Ok(())
    }

    fn restore(&self) -> Result<Option<RestoredCopy>, RestoreError> {
        let access = LayoutAccess::new(self.path("Club.jmri"), vec![]);
        let database_file = self.path("data/layout.sqlite3");
        restore_database(
            &access,
            self.layout_id,
            &database_file,
            &self.path("data/old"),
        )
    }

    fn time_in_database(&self) -> Result<Option<UtcDateTime>, Box<dyn Error>> {
        let database_file = self.path("data/layout.sqlite3");
        let database = LayoutDatabase::open(&database_file, self.layout_id)?;
        Ok(database.last_saved_at()?)
    }

    fn names_in(&self, folder: &str) -> Result<Vec<String>, Box<dyn Error>> {
        let mut names = Vec::new();

        for entry in fs::read_dir(self.path(folder))? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }

        names.sort();
        Ok(names)
    }
}

fn from_folder(saved_at: UtcDateTime) -> RestoredCopy {
    RestoredCopy {
        saved_at: Some(saved_at),
        is_from_backups: false,
    }
}

fn from_backups(saved_at: UtcDateTime) -> RestoredCopy {
    RestoredCopy {
        saved_at: Some(saved_at),
        is_from_backups: true,
    }
}

// SQLite adds the changes in a `-wal` file to the database beside it. The
// `-wal` file of the damaged database must not stay beside the good copy.
#[test]
fn a_damaged_database_is_replaced_and_kept() -> TestResult {
    let computer = Computer::new()?;
    computer.write_copy(&computer.extras("layout-9.sqlite3"), LAYOUT_ID, OLDER)?;
    computer.write_copy(&computer.extras("layout-10.sqlite3"), LAYOUT_ID, NEWER)?;
    fs::write(computer.path("data/layout.sqlite3"), "damaged")?;
    fs::write(computer.path("data/layout.sqlite3-wal"), "log")?;

    assert_eq!(computer.restore()?, Some(from_folder(NEWER)));

    assert_eq!(computer.names_in("data")?, ["layout.sqlite3", "old"]);
    assert_eq!(computer.time_in_database()?, Some(NEWER));
    let old = fs::read_to_string(computer.path("data/old/layout.sqlite3"))?;
    assert_eq!(old, "damaged");
    let log = fs::read_to_string(computer.path("data/old/layout.sqlite3-wal"))?;
    assert_eq!(log, "log");
    Ok(())
}

#[test]
fn a_missing_database_is_replaced() -> TestResult {
    let computer = Computer::new()?;
    computer.write_copy(&computer.extras("layout-1.sqlite3"), LAYOUT_ID, NEWER)?;

    assert_eq!(computer.restore()?, Some(from_folder(NEWER)));

    assert_eq!(computer.time_in_database()?, Some(NEWER));
    assert!(!computer.path("data/old").exists());
    Ok(())
}

#[test]
fn the_newest_good_backup_is_used_if_no_copy_in_the_folder_is_good() -> TestResult {
    let computer = Computer::new()?;
    fs::write(computer.extras("layout-12.sqlite3"), "damaged")?;
    let another = computer.extras("layout-11.sqlite3");
    computer.write_copy(&another, OTHER_LAYOUT_ID, OLDER)?;
    fs::create_dir(computer.extras("layout-10.sqlite3"))?;
    computer.write_copy(&computer.backup(2, "layout-8.sqlite3")?, LAYOUT_ID, OLDER)?;
    let good = computer.backup(1, "layout-9.sqlite3")?;
    computer.write_copy(&good, LAYOUT_ID, NEWER)?;

    assert_eq!(computer.restore()?, Some(from_backups(NEWER)));

    assert_eq!(computer.time_in_database()?, Some(NEWER));
    assert!(good.exists());
    Ok(())
}

// SQLite's check of the whole file does not find any of these mistakes. The
// numbers are places in the first page (https://sqlite.org/fileformat2.html).
#[test]
fn a_copy_with_one_damaged_value_is_not_used() -> TestResult {
    let good_time = b"2026-12-24 19:00";
    let mistakes: [fn(&mut Vec<u8>, usize); 5] = [
        |contents, time| contents[time] = b'x',
        |contents, time| contents[time] = 0xFF,
        |contents, _| contents[18] = 9,
        |contents, _| contents[47] = 9,
        |contents, _| contents[60] = 0xFF,
    ];

    for add_mistake in mistakes {
        let computer = Computer::new()?;
        let damaged = computer.extras("layout-2.sqlite3");
        computer.write_copy(&damaged, LAYOUT_ID, NEWER)?;
        let mut contents = fs::read(&damaged)?;
        let mut places = contents.windows(good_time.len());
        let time = places.position(|text| text == good_time);
        add_mistake(&mut contents, time.ok_or("the time is missing")?);
        fs::write(&damaged, contents)?;

        assert_eq!(computer.restore()?, None);

        computer.write_copy(&computer.extras("layout-1.sqlite3"), LAYOUT_ID, OLDER)?;
        assert_eq!(computer.restore()?, Some(from_folder(OLDER)));
    }

    Ok(())
}

// A copy that cannot be read may still be good.
#[test]
fn a_copy_that_cannot_be_read_is_an_error_if_no_other_copy_is_good() -> TestResult {
    let computer = Computer::new()?;
    fs::create_dir(computer.extras("layout-2.sqlite3"))?;
    fs::write(computer.extras("layout-1.sqlite3"), "damaged")?;

    let error = computer.restore().unwrap_err();

    assert!(error.to_string().contains("layout-2.sqlite3"), "{error}");
    Ok(())
}

// A person may have to plug in a drive or start the file server first.
#[test]
fn a_missing_layout_folder_is_an_error() -> TestResult {
    let computer = Computer::new()?;
    fs::remove_dir_all(computer.path("Club.jmri"))?;

    let error = computer.restore().unwrap_err();

    assert!(matches!(error, RestoreError::LayoutFolder(_)), "{error}");
    Ok(())
}

#[test]
fn nothing_changes_if_no_copy_is_good() -> TestResult {
    let computer = Computer::new()?;
    fs::write(computer.extras("layout-2.sqlite3"), "damaged")?;
    fs::write(computer.path("data/layout.sqlite3"), "damaged too")?;

    assert_eq!(computer.restore()?, None);

    assert_eq!(computer.names_in("data")?, ["layout.sqlite3"]);
    let database = fs::read_to_string(computer.path("data/layout.sqlite3"))?;
    assert_eq!(database, "damaged too");
    Ok(())
}

// The first try stopped after the database had moved. Part of an even earlier
// try is left too.
#[test]
fn a_second_try_finishes_the_work_of_the_first() -> TestResult {
    let computer = Computer::new()?;
    computer.write_copy(&computer.extras("layout-1.sqlite3"), LAYOUT_ID, NEWER)?;
    fs::write(computer.path("data/layout.sqlite3-wal"), "log")?;
    fs::write(computer.path("data/layout.sqlite3.restored"), "half")?;
    fs::write(computer.path("data/layout.sqlite3.restored-wal"), "half")?;

    assert_eq!(computer.restore()?, Some(from_folder(NEWER)));

    assert_eq!(computer.time_in_database()?, Some(NEWER));
    assert_eq!(computer.names_in("data/old")?, ["layout.sqlite3-wal"]);
    Ok(())
}

// An older copy would lose changes that a newer Dispatch-R saved.
#[test]
fn a_copy_from_a_newer_dispatch_r_is_not_skipped() -> TestResult {
    let computer = Computer::new()?;
    computer.write_copy(&computer.extras("layout-1.sqlite3"), LAYOUT_ID, OLDER)?;
    let newer = computer.extras("layout-2.sqlite3");
    computer.write_copy(&newer, LAYOUT_ID, NEWER)?;
    // Dispatch-R keeps the version of its tables in `user_version`, at byte 60
    // (https://sqlite.org/fileformat2.html#user_version_number).
    let mut contents = fs::read(&newer)?;
    contents[60..64].copy_from_slice(&1000_u32.to_be_bytes());
    fs::write(&newer, contents)?;

    let error = computer.restore().unwrap_err();

    assert!(matches!(error, RestoreError::Copy(OpenError::NewerProgram)));
    assert_eq!(
        error.to_string(),
        "the database cannot be restored: a newer Dispatch-R wrote the database"
    );
    assert!(error.source().is_some());
    Ok(())
}

#[test]
fn a_backup_in_the_data_folder_is_never_replaced() -> TestResult {
    let computer = Computer::new()?;
    computer.write_copy(&computer.extras("layout-1.sqlite3"), LAYOUT_ID, NEWER)?;
    fs::write(computer.path("data/layout.sqlite3"), "damaged")?;
    fs::create_dir(computer.path("data/old"))?;
    fs::write(computer.path("data/old/layout.sqlite3"), "an older one")?;

    let error = computer.restore().unwrap_err();

    assert!(matches!(error, RestoreError::DataFolder(_)), "{error}");
    assert!(error.to_string().contains("data folder"), "{error}");
    assert!(error.source().is_some());
    let database = fs::read_to_string(computer.path("data/layout.sqlite3"))?;
    assert_eq!(database, "damaged");
    Ok(())
}

// A folder has the name of a file that the first step has to remove.
#[test]
fn a_file_that_cannot_be_removed_is_an_error() -> TestResult {
    let computer = Computer::new()?;
    computer.write_copy(&computer.extras("layout-1.sqlite3"), LAYOUT_ID, NEWER)?;
    fs::create_dir(computer.path("data/layout.sqlite3.restored-wal"))?;

    let error = computer.restore().unwrap_err();

    assert!(matches!(error, RestoreError::DataFolder(_)), "{error}");
    Ok(())
}

// If the database is missing, the next start restores it again. If only the
// `-wal` file were missing, the next start would lose changes.
#[test]
fn the_database_moves_before_its_log() -> TestResult {
    let computer = Computer::new()?;
    computer.write_copy(&computer.extras("layout-1.sqlite3"), LAYOUT_ID, NEWER)?;
    fs::write(computer.path("data/layout.sqlite3"), "damaged")?;
    fs::write(computer.path("data/layout.sqlite3-wal"), "log")?;
    fs::create_dir(computer.path("data/old"))?;
    fs::write(computer.path("data/old/layout.sqlite3-wal"), "an older one")?;

    assert!(computer.restore().is_err());

    assert!(!computer.path("data/layout.sqlite3").exists());
    assert!(computer.path("data/layout.sqlite3-wal").exists());
    Ok(())
}

#[test]
fn a_folder_that_cannot_be_read_is_an_error() -> TestResult {
    let computer = Computer::new()?;
    fs::remove_dir(computer.extras(""))?;
    fs::write(computer.path("Club.jmri/dispatch-r"), "not a folder")?;

    let error = computer.restore().unwrap_err();

    assert!(matches!(error, RestoreError::LayoutFolder(_)), "{error}");
    assert!(error.to_string().contains("dispatch-r"), "{error}");
    assert!(error.source().is_some());
    Ok(())
}
