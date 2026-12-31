//! When Dispatch-R opens a layout, it opens the database with `open_copy`.
//! Dispatch-R opens the copy in the layout's folder with the same function.
//! These tests give damaged files to that function. SQLite keeps the newest
//! changes in a write-ahead log beside the database. If Dispatch-R stops
//! without closing the database, that log stays. One test damages the log.

use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;
use std::sync::LazyLock;
use std::{fs, io};

use dispatchrr_core::{PermanentId, RequestStamp};
use dispatchrr_layout_data::{
    LayoutDatabase, OpenError, RequestSender, SaveMark, SavedChange, SavedRequest,
};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::Index;
use serde_json::json;
use tempfile::tempdir;
use time::UtcDateTime;

use crate::damage::{Damage, damaged};
use crate::settings;
use crate::time_limit::in_time;

/// The layout, its car, and the saved request all have this ID.
const ID: &str = "3lzy4tq2wsk2b";

static EXAMPLE: LazyLock<Result<Vec<u8>, String>> =
    LazyLock::new(|| example().map_err(|error| error.to_string()));

/// Returns the contents of a database that holds one saved request.
fn example() -> Result<Vec<u8>, Box<dyn Error>> {
    let folder = tempdir()?;
    let mut database = LayoutDatabase::create(&folder.path().join("layout.sqlite3"), ID.parse()?)?;
    database.save(&request(ID, 1)?)?;
    let copy = folder.path().join("copy.sqlite3");
    database.copy_into(&copy, 0)?;
    Ok(fs::read(copy)?)
}

fn request(request_id: &str, number: u8) -> Result<SavedRequest, Box<dyn Error>> {
    let id: PermanentId = ID.parse()?;
    let values = json!({ "place": "3m2vhcx4n7k2e", "position": number });
    Ok(SavedRequest {
        stamp: RequestStamp::of(&json!({ "id": request_id }))?,
        sender: RequestSender::Join,
        saved_at: UtcDateTime::UNIX_EPOCH,
        save_mark: SaveMark([number; 16]),
        changes: vec![SavedChange {
            type_name: "equipment/change_item".to_owned(),
            record: id,
            was: None,
            now: Some(values.clone()),
            is_waiting: true,
        }],
        facts: BTreeMap::from([(id, BTreeMap::from([("car".to_owned(), values)]))]),
    })
}

/// Opens the database and returns everything in it as text.
fn open_and_read(file: &Path) -> Result<String, OpenError> {
    let id: PermanentId = ID.parse().map_err(OpenError::LayoutId)?;
    let database = LayoutDatabase::open_copy(file, id)?;
    let text = read(&database, id)?;
    database.close()?;
    Ok(text)
}

fn read(database: &LayoutDatabase, id: PermanentId) -> Result<String, OpenError> {
    Ok(format!(
        "{:?} {:?} {:?} {:?} {:?}",
        database.save_mark()?,
        database.last_saved_at()?,
        database.facts(id)?,
        database.changes_of(id)?,
        database.waiting_changes()?
    ))
}

static EXAMPLE_TEXT: LazyLock<Result<String, String>> = LazyLock::new(|| {
    let read_example = || -> Result<String, Box<dyn Error>> {
        let folder = tempdir()?;
        let file = folder.path().join("copy.sqlite3");
        fs::write(&file, EXAMPLE.clone()?)?;
        Ok(open_and_read(&file)?)
    };
    read_example().map_err(|error| error.to_string())
});

/// The files of a database that was not closed.
#[derive(Clone)]
struct Unclosed {
    database: Vec<u8>,
    log: Vec<u8>,
    /// These texts show what the database held before the first save and after
    /// each save.
    states: Vec<String>,
}

static UNCLOSED: LazyLock<Result<Unclosed, String>> =
    LazyLock::new(|| unclosed().map_err(|error| error.to_string()));

fn unclosed() -> Result<Unclosed, Box<dyn Error>> {
    let folder = tempdir()?;
    let file = folder.path().join("layout.sqlite3");
    fs::write(&file, EXAMPLE.clone()?)?;
    let id = ID.parse()?;
    let mut database = LayoutDatabase::open(&file, id)?;
    let mut states = vec![read(&database, id)?];

    for (request_id, number) in [("3lzy4tq2wsk2c", 2), ("3lzy4tq2wsk2d", 3)] {
        database.save(&request(request_id, number)?)?;
        states.push(read(&database, id)?);
    }

    Ok(Unclosed {
        database: fs::read(&file)?,
        log: fs::read(folder.path().join("layout.sqlite3-wal"))?,
        states,
    })
}

#[test]
fn the_examples_can_be_read() -> Result<(), Box<dyn Error>> {
    assert!(EXAMPLE_TEXT.clone()?.contains("3m2vhcx4n7k2e"));
    let unclosed = UNCLOSED.clone()?;
    let answer = open_with_log(&unclosed.database, &unclosed.log)?;
    assert_eq!(answer?, unclosed.states[2]);
    Ok(())
}

fn open_with_log(database: &[u8], log: &[u8]) -> io::Result<Result<String, OpenError>> {
    let folder = tempdir()?;
    let file = folder.path().join("layout.sqlite3");
    fs::write(&file, database)?;
    fs::write(folder.path().join("layout.sqlite3-wal"), log)?;
    Ok(open_and_read(&file))
}

fn open_contents(contents: &[u8]) -> io::Result<Result<String, OpenError>> {
    let folder = tempdir()?;
    let file = folder.path().join("copy.sqlite3");
    fs::write(&file, contents)?;
    Ok(open_and_read(&file))
}

proptest! {
    #![proptest_config(settings(500))]

    // If a damaged database gave the error `InUse`, a person would look for
    // another program that has the database open.
    #[test]
    fn a_damaged_database_is_refused_or_has_the_right_values(damage in vec(any::<Damage>(), 1..4)) {
        let example = EXAMPLE.clone().map_err(TestCaseError::fail)?;
        let text = EXAMPLE_TEXT.clone().map_err(TestCaseError::fail)?;
        let contents = damaged(&example, &damage);

        match in_time(|| open_contents(&contents))?? {
            Ok(answer) => prop_assert_eq!(answer, text),
            Err(error) => prop_assert!(says_what_is_wrong(&error), "{:?}", error),
        }
    }

    // One changed bit is the damage that is hardest to see. Most of the file is
    // zeros, so the test picks a byte that is not zero.
    #[test]
    fn one_wrong_bit_never_gives_a_wrong_value(place in any::<Index>(), bit in 0..8_u32) {
        let mut contents = EXAMPLE.clone().map_err(TestCaseError::fail)?;
        let text = EXAMPLE_TEXT.clone().map_err(TestCaseError::fail)?;
        let mut used: Vec<&mut u8> = contents.iter_mut().filter(|byte| **byte != 0).collect();
        let place = place.index(used.len());
        *used[place] ^= 1_u8 << bit;

        match in_time(|| open_contents(&contents))?? {
            Ok(answer) => prop_assert_eq!(answer, text),
            Err(error) => prop_assert!(says_what_is_wrong(&error), "{:?}", error),
        }
    }

    // SQLite ignores the damaged part of the log and everything after it. The
    // newest saves can then be missing. `open_layout` gets them from the copy
    // in the layout's folder.
    #[test]
    fn a_damaged_log_loses_only_the_newest_saves(damage in vec(any::<Damage>(), 1..4)) {
        let unclosed = UNCLOSED.clone().map_err(TestCaseError::fail)?;
        let log = damaged(&unclosed.log, &damage);

        match in_time(|| open_with_log(&unclosed.database, &log))?? {
            Ok(answer) => prop_assert!(unclosed.states.contains(&answer), "{}", answer),
            Err(error) => prop_assert!(says_what_is_wrong(&error), "{:?}", error),
        }
    }
}

fn says_what_is_wrong(error: &OpenError) -> bool {
    matches!(
        error,
        OpenError::Damaged(_)
            | OpenError::WrongTables
            | OpenError::Tables(_)
            | OpenError::NewerProgram
            | OpenError::OtherLayout(_)
            | OpenError::NoLayout
            | OpenError::LayoutId(_)
    )
}
