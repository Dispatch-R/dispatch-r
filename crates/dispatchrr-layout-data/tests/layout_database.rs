//! See section 7 of `docs/architecture/0007-saving-changes-to-a-layout.md` for
//! the rules that these tests check.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use dispatchrr_core::PermanentId;
use dispatchrr_layout_data::{LayoutDatabase, OpenError};
use rusqlite::Connection;
use tempfile::{TempDir, tempdir};

type TestResult = Result<(), Box<dyn Error>>;

const ID: &str = "3jzfcijpj2z2a";
const OTHER_ID: &str = "3jzfcijpj2z2b";

fn file_in(folder: &TempDir) -> PathBuf {
    folder.path().join("layout.sqlite3")
}

fn setting(file: &Path, name: &str) -> rusqlite::Result<i64> {
    Connection::open(file)?.pragma_query_value(None, name, |row| row.get(0))
}

#[test]
fn a_new_database_can_be_opened_again() -> TestResult {
    let folder = tempdir()?;
    let file = file_in(&folder);
    LayoutDatabase::create(&file, ID.parse()?)?.close()?;
    LayoutDatabase::open(&file, ID.parse()?)?.close()?;
    LayoutDatabase::create(&file, ID.parse()?)?;
    Ok(())
}

#[test]
fn a_missing_database_is_an_error() -> TestResult {
    let folder = tempdir()?;
    let file = file_in(&folder);
    let answer = LayoutDatabase::open(&file, ID.parse()?);
    assert!(matches!(answer, Err(OpenError::Database(_))), "{answer:?}");
    assert!(!file.exists());
    Ok(())
}

#[test]
fn the_database_of_another_layout_stays_as_it_is() -> TestResult {
    let folder = tempdir()?;
    let file = file_in(&folder);
    LayoutDatabase::create(&file, OTHER_ID.parse()?)?.close()?;
    // This database has no write-ahead log. If `create` turned the log on, the
    // file would change.
    let other = Connection::open(&file)?;
    other.pragma_update(None, "journal_mode", "DELETE")?;
    other.close().map_err(|(_, error)| error)?;
    let before = fs::read(&file)?;

    let id: PermanentId = OTHER_ID.parse()?;

    for answer in [
        LayoutDatabase::create(&file, ID.parse()?),
        LayoutDatabase::open(&file, ID.parse()?),
    ] {
        assert!(
            matches!(answer, Err(OpenError::OtherLayout(found)) if found == id),
            "{answer:?}"
        );
    }

    assert!(fs::read(&file)? == before, "the file has changed");
    Ok(())
}

// Dispatch-R can stop after it makes the file and before it saves the ID.
#[test]
fn a_database_that_was_made_only_partway_is_finished() -> TestResult {
    let folder = tempdir()?;
    let file = file_in(&folder);
    let id: PermanentId = ID.parse()?;
    fs::write(&file, "")?;
    let answer = LayoutDatabase::open(&file, ID.parse()?);
    assert!(matches!(answer, Err(OpenError::NoLayout)), "{answer:?}");
    LayoutDatabase::create(&file, id)?;
    Ok(())
}

#[test]
fn the_database_of_a_newer_program_is_refused_and_stays_the_same() -> TestResult {
    let folder = tempdir()?;
    let file = file_in(&folder);
    let newer = Connection::open(&file)?;
    newer.execute_batch("CREATE TABLE trains (name TEXT); PRAGMA user_version = 1000;")?;
    newer.close().map_err(|(_, error)| error)?;
    let before = fs::read(&file)?;

    let answer = LayoutDatabase::open(&file, ID.parse()?);
    assert!(matches!(answer, Err(OpenError::NewerProgram)), "{answer:?}");
    let answer = LayoutDatabase::create(&file, ID.parse()?);
    assert!(matches!(answer, Err(OpenError::NewerProgram)), "{answer:?}");

    assert_eq!(fs::read(&file)?, before);
    Ok(())
}

#[test]
fn a_file_that_is_no_database_is_refused_and_stays_the_same() -> TestResult {
    let folder = tempdir()?;
    let file = file_in(&folder);
    let text = "This file is a list of trains. ".repeat(100);
    fs::write(&file, &text)?;
    let answer = LayoutDatabase::create(&file, ID.parse()?);
    assert!(matches!(answer, Err(OpenError::Database(_))), "{answer:?}");
    assert_eq!(fs::read_to_string(&file)?, text);
    Ok(())
}

// SQLite can answer with its old mode and report no error.
#[test]
fn the_database_uses_a_write_ahead_log() -> TestResult {
    let folder = tempdir()?;
    let file = file_in(&folder);
    LayoutDatabase::create(&file, ID.parse()?)?;
    let mode: String =
        Connection::open(&file)?.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    assert_eq!(mode, "wal");
    assert_eq!(setting(&file, "user_version")?, 1);
    Ok(())
}

// SQLite deletes the write-ahead log file when the last connection closes the
// database (https://sqlite.org/wal.html).
#[test]
fn a_closed_database_is_one_file() -> TestResult {
    let folder = tempdir()?;
    LayoutDatabase::create(&file_in(&folder), ID.parse()?)?.close()?;
    assert_eq!(fs::read_dir(&folder)?.count(), 1);
    Ok(())
}

// The test starts this same test again as a second program. The second program
// finds the path of the database in an environment variable.
#[test]
fn a_second_program_cannot_open_the_database() -> TestResult {
    const PATH: &str = "DATABASE_OF_THE_FIRST_PROGRAM";

    if let Some(file) = env::var_os(PATH) {
        let answer = LayoutDatabase::open(Path::new(&file), ID.parse()?);
        assert!(matches!(answer, Err(OpenError::InUse)), "{answer:?}");
        return Ok(());
    }

    let folder = tempdir()?;
    let file = file_in(&folder);
    let database = LayoutDatabase::create(&file, ID.parse()?)?;
    let second = Command::new(env::current_exe()?)
        .args(["--exact", "a_second_program_cannot_open_the_database"])
        .env(PATH, &file)
        .output()?;
    let report = String::from_utf8_lossy(&second.stdout);
    assert!(report.contains("1 passed"), "{report}");
    database.close()?;
    LayoutDatabase::open(&file, ID.parse()?)?;
    Ok(())
}

// A database in memory cannot use a write-ahead log
// (https://sqlite.org/pragma.html#pragma_journal_mode).
#[test]
fn a_database_without_a_write_ahead_log_is_refused() -> TestResult {
    let answer = LayoutDatabase::create(Path::new(":memory:"), ID.parse()?);
    assert!(
        matches!(&answer, Err(OpenError::NoWriteAheadLog(mode)) if mode == "memory"),
        "{answer:?}"
    );
    Ok(())
}

#[test]
fn an_error_names_the_cause() -> TestResult {
    let folder = tempdir()?;
    let missing = LayoutDatabase::open(&file_in(&folder), ID.parse()?).err();
    let missing = missing.ok_or("the missing file was opened")?;
    assert!(missing.to_string().contains("unable to open"), "{missing}");
    assert!(missing.source().is_some());

    let other = OpenError::OtherLayout(OTHER_ID.parse()?);
    assert!(other.to_string().contains(OTHER_ID), "{other}");
    assert!(other.source().is_none());
    Ok(())
}

// On Linux and on a Mac, an administrator can write to a write-protected file.
// If an administrator runs this test there, the test does nothing.
#[test]
fn a_write_protected_database_is_refused_and_works_again_later() -> TestResult {
    let folder = tempdir()?;
    let file = file_in(&folder);
    LayoutDatabase::create(&file, ID.parse()?)?.close()?;
    let normal = fs::metadata(&file)?.permissions();
    let mut protected = normal.clone();
    protected.set_readonly(true);
    fs::set_permissions(&file, protected)?;

    if fs::OpenOptions::new().write(true).open(&file).is_ok() {
        return Ok(());
    }

    for answer in [
        LayoutDatabase::create(&file, ID.parse()?),
        LayoutDatabase::open(&file, ID.parse()?),
    ] {
        assert!(matches!(answer, Err(OpenError::ReadOnly)), "{answer:?}");
    }

    assert_eq!(fs::read_dir(folder.path())?.count(), 1);
    fs::set_permissions(&file, normal)?;
    LayoutDatabase::open(&file, ID.parse()?)?.close()?;
    Ok(())
}
