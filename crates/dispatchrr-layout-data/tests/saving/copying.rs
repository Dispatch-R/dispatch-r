//! Tests for copying the database into one file.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::PathBuf;

use dispatchrr_layout_data::{CopyError, LayoutDatabase, SaveMark};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};

use crate::made_up_request::{
    CAR, FIRST, LAYOUT, SECOND, TestResult, damage_the_last_place, database, move_car, place_of_car,
};

fn note(text: Value) -> BTreeMap<String, Value> {
    BTreeMap::from([("note".to_owned(), text)])
}

fn copy_file(folder: &TempDir) -> PathBuf {
    folder.path().join("copy.sqlite3")
}

#[test]
fn a_copy_has_everything_that_was_saved() -> TestResult {
    let folder = tempdir()?;
    let mut original = database(&folder)?;
    original.save(&move_car(FIRST, "yard", 1)?)?;

    original.copy_into(&copy_file(&folder), 0)?;
    let copy = LayoutDatabase::open(&copy_file(&folder), LAYOUT.parse()?)?;

    assert_eq!(copy.save_mark()?, Some(SaveMark([1; 16])));
    assert_eq!(place_of_car(&copy)?, Some(json!("yard")));
    assert_eq!(copy.waiting_changes()?.len(), 1);
    assert_eq!(copy.waiting_changes()?, original.waiting_changes()?);
    Ok(())
}

// SQLite leaves the bytes of a deleted row in the database file. This test
// deletes a note and looks for its bytes in the copy. The change log keeps the
// old value of each change that a request lists. The requests in this test do
// not list the deleted note.
#[test]
fn a_copy_leaves_out_the_bytes_of_deleted_rows() -> TestResult {
    let folder = tempdir()?;
    let mut original = database(&folder)?;
    let mut lend = move_car(FIRST, "yard", 1)?;
    let mut take_back = move_car(SECOND, "yard", 2)?;
    lend.facts = BTreeMap::from([(CAR.parse()?, note(json!("lent to a friend")))]);
    take_back.facts = BTreeMap::from([(CAR.parse()?, note(Value::Null))]);
    original.save(&lend)?;
    original.save(&take_back)?;

    original.copy_into(&copy_file(&folder), 0)?;

    let words = b"lent to a friend";
    let contents = fs::read(copy_file(&folder))?;
    let found = contents.windows(words.len()).any(|part| part == words);
    assert!(!found, "the copy still has the bytes of the deleted row");
    Ok(())
}

// In an SQLite file, the bytes at 18 and 19 are 1 if the file has no
// write-ahead log (https://sqlite.org/fileformat.html). A program can then read
// the copy without making other files beside it.
#[test]
fn a_copy_needs_no_other_files() -> TestResult {
    let folder = tempdir()?;
    database(&folder)?.copy_into(&copy_file(&folder), 0)?;
    assert_eq!(fs::read(copy_file(&folder))?[18..20], [1, 1]);
    Ok(())
}

#[test]
fn the_number_of_a_copy_goes_up_even_after_a_restart() -> TestResult {
    let folder = tempdir()?;
    let mut first = database(&folder)?;
    assert_eq!(first.copy_into(&folder.path().join("one"), 0)?, 1);
    assert_eq!(first.copy_into(&folder.path().join("two"), 0)?, 2);
    first.close()?;

    let mut second = database(&folder)?;
    assert_eq!(second.copy_into(&folder.path().join("three"), 0)?, 3);
    Ok(())
}

#[test]
fn the_number_of_a_copy_is_higher_than_the_numbers_in_the_folder() -> TestResult {
    let folder = tempdir()?;
    let mut original = database(&folder)?;
    assert_eq!(original.copy_into(&folder.path().join("one"), 40)?, 41);
    assert_eq!(original.copy_into(&folder.path().join("two"), 40)?, 42);
    Ok(())
}

#[test]
fn a_copy_has_its_own_number_in_it() -> TestResult {
    let folder = tempdir()?;
    database(&folder)?.copy_into(&copy_file(&folder), 40)?;
    let mut copy = LayoutDatabase::open(&copy_file(&folder), LAYOUT.parse()?)?;
    assert_eq!(copy.copy_into(&folder.path().join("next"), 0)?, 42);
    Ok(())
}

#[test]
fn a_number_that_is_too_high_does_not_stop_the_next_copy() -> TestResult {
    let folder = tempdir()?;
    let mut original = database(&folder)?;

    let answer = original.copy_into(&copy_file(&folder), u32::MAX);

    assert!(matches!(answer, Err(CopyError::Database(_))), "{answer:?}");
    // The failed call does not use up any number.
    assert_eq!(original.copy_into(&copy_file(&folder), 0)?, 1);
    Ok(())
}

// If `copy_into` accepted the damaged value, a wrong copy would replace the
// good copy in the layout's folder.
#[test]
fn a_database_that_was_damaged_is_not_copied() -> TestResult {
    let folder = tempdir()?;
    let mut original = database(&folder)?;
    original.save(&move_car(FIRST, "yard", 1)?)?;
    original.close()?;
    let file = folder.path().join("layout.sqlite3");
    damage_the_last_place(&file)?;
    let mut damaged = LayoutDatabase::open(&file, LAYOUT.parse()?)?;

    let answer = damaged.copy_into(&copy_file(&folder), 0);

    assert!(matches!(answer, Err(CopyError::Damaged(_))), "{answer:?}");
    Ok(())
}

#[test]
fn a_file_that_has_contents_is_not_replaced() -> TestResult {
    let folder = tempdir()?;
    fs::write(copy_file(&folder), "another file")?;

    let answer = database(&folder)?.copy_into(&copy_file(&folder), 0);

    let error = answer.err().ok_or("the file was replaced")?;
    let reason = error.source().ok_or("the error has no source")?;
    assert!(error.to_string().ends_with(&reason.to_string()));
    assert_eq!(fs::read_to_string(copy_file(&folder))?, "another file");
    Ok(())
}

// On Linux, the name of a folder can have bytes that are not UTF-8.
#[cfg(target_os = "linux")]
#[test]
fn the_name_of_the_folder_can_have_any_bytes() -> TestResult {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let folder = tempdir()?;
    let odd_folder = folder.path().join(OsStr::from_bytes(b"club\xe9"));
    fs::create_dir(&odd_folder)?;
    let copy = odd_folder.join("copy.sqlite3");

    database(&folder)?.copy_into(&copy, 0)?;

    LayoutDatabase::open(&copy, LAYOUT.parse()?)?;
    Ok(())
}
