//! Tests for opening a copy that comes from a layout's folder.

use std::error::Error;
use std::fs;
use std::path::PathBuf;

use dispatchrr_layout_data::{LayoutDatabase, OpenError};
use rusqlite::Connection;
use serde_json::json;
use tempfile::{TempDir, tempdir};

use crate::made_up_request::{
    CAR, FIRST, LAYOUT, SECOND, TestResult, database, move_car, place_of_car,
};

fn copy_with_one_request(folder: &TempDir) -> Result<PathBuf, Box<dyn Error>> {
    let copy = folder.path().join("copy.sqlite3");
    let mut original = database(folder)?;
    original.save(&move_car(FIRST, "yard", 1)?)?;
    original.copy_into(&copy, 0)?;
    Ok(copy)
}

fn change_copy(folder: &TempDir, sql: &str) -> Result<PathBuf, Box<dyn Error>> {
    let copy = copy_with_one_request(folder)?;
    let connection = Connection::open(&copy)?;
    connection.execute_batch(sql)?;
    connection.close().map_err(|(_, error)| error)?;
    Ok(copy)
}

#[test]
fn an_opened_copy_can_be_used_like_the_original() -> TestResult {
    let folder = tempdir()?;
    let copy = copy_with_one_request(&folder)?;

    let mut opened = LayoutDatabase::open_copy(&copy, LAYOUT.parse()?)?;

    assert_eq!(place_of_car(&opened)?, Some(json!("yard")));
    opened.save(&move_car(SECOND, "shop", 2)?)?;
    opened.close()?;
    let reopened = LayoutDatabase::open(&copy, LAYOUT.parse()?)?;
    assert_eq!(place_of_car(&reopened)?, Some(json!("shop")));
    Ok(())
}

#[test]
fn a_damaged_copy_is_refused() -> TestResult {
    let folder = tempdir()?;
    let copy = copy_with_one_request(&folder)?;
    // SQLite keeps each table and each index in pages of 4,096 bytes. The last
    // page of the file belongs to a table or an index.
    let mut contents = fs::read(&copy)?;
    let last_page = contents.len() - 4096;
    contents[last_page..].fill(0);
    fs::write(&copy, contents)?;

    let answer = LayoutDatabase::open_copy(&copy, LAYOUT.parse()?);

    assert!(matches!(answer, Err(OpenError::Damaged(_))), "{answer:?}");
    Ok(())
}

// Bytes 18 and 47 hold numbers of the file format
// (https://sqlite.org/fileformat2.html).
#[test]
fn a_copy_with_a_damaged_format_number_is_refused() -> TestResult {
    for place in [18, 47] {
        let folder = tempdir()?;
        let copy = copy_with_one_request(&folder)?;
        let mut contents = fs::read(&copy)?;
        contents[place] = 9;
        fs::write(&copy, contents)?;

        let answer = LayoutDatabase::open_copy(&copy, LAYOUT.parse()?);

        assert!(matches!(answer, Err(OpenError::Damaged(_))), "{answer:?}");
    }

    Ok(())
}

#[test]
fn a_copy_with_a_change_that_belongs_to_no_request_is_refused() -> TestResult {
    let folder = tempdir()?;
    let copy = change_copy(&folder, "PRAGMA foreign_keys = OFF; DELETE FROM request;")?;

    let answer = LayoutDatabase::open_copy(&copy, LAYOUT.parse()?);

    assert!(matches!(answer, Err(OpenError::Damaged(_))), "{answer:?}");
    Ok(())
}

// If this copy were used, SQLite would delete every fact when Dispatch-R saves
// the next request.
#[test]
fn a_copy_with_a_trigger_from_a_stranger_is_refused() -> TestResult {
    let folder = tempdir()?;
    let copy = change_copy(
        &folder,
        "CREATE TRIGGER stranger AFTER INSERT ON request BEGIN DELETE FROM fact; END;",
    )?;

    let answer = LayoutDatabase::open_copy(&copy, LAYOUT.parse()?);

    assert!(matches!(answer, Err(OpenError::WrongTables)), "{answer:?}");
    Ok(())
}

#[test]
fn a_copy_with_a_missing_table_is_refused() -> TestResult {
    let folder = tempdir()?;
    let copy = change_copy(&folder, "DROP TABLE fact;")?;

    let answer = LayoutDatabase::open_copy(&copy, LAYOUT.parse()?);

    assert!(matches!(answer, Err(OpenError::WrongTables)), "{answer:?}");
    Ok(())
}

#[test]
fn a_copy_from_a_newer_program_is_refused() -> TestResult {
    let folder = tempdir()?;
    let copy = change_copy(&folder, "DROP TABLE fact; PRAGMA user_version = 1000;")?;

    let answer = LayoutDatabase::open_copy(&copy, LAYOUT.parse()?);

    assert!(matches!(answer, Err(OpenError::NewerProgram)), "{answer:?}");
    Ok(())
}

#[test]
fn the_copy_of_another_layout_is_refused() -> TestResult {
    let folder = tempdir()?;
    let copy = copy_with_one_request(&folder)?;

    let answer = LayoutDatabase::open_copy(&copy, CAR.parse()?);

    assert!(
        matches!(answer, Err(OpenError::OtherLayout(_))),
        "{answer:?}"
    );
    Ok(())
}

#[test]
fn an_empty_file_is_not_a_copy() -> TestResult {
    let folder = tempdir()?;
    let empty = folder.path().join("copy.sqlite3");
    fs::write(&empty, "")?;

    let answer = LayoutDatabase::open_copy(&empty, LAYOUT.parse()?);

    assert!(matches!(answer, Err(OpenError::NoLayout)), "{answer:?}");
    Ok(())
}
