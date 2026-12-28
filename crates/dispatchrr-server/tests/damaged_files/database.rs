//! When Dispatch-R opens a layout, it opens the database with `open_copy`.
//! Dispatch-R opens the copy in the layout's folder with the same function.
//! These tests give damaged files to that function. They do not damage the
//! write-ahead log that SQLite can keep beside a database.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use dispatchrr_core::{PermanentId, RequestStamp};
use dispatchrr_layout_data::{
    LayoutDatabase, OpenError, RequestSender, SaveMark, SavedChange, SavedRequest,
};
use proptest::collection::vec;
use proptest::prelude::*;
use serde_json::json;
use tempfile::tempdir;
use time::UtcDateTime;

use crate::damage::{Damage, damaged};
use crate::settings;

/// The layout, its car, and the saved request all have this ID.
const ID: &str = "3lzy4tq2wsk2b";

static EXAMPLE: LazyLock<Result<Vec<u8>, String>> =
    LazyLock::new(|| example().map_err(|error| error.to_string()));

/// Returns the contents of a database that holds one saved request.
fn example() -> Result<Vec<u8>, Box<dyn Error>> {
    let folder = tempdir()?;
    let id: PermanentId = ID.parse()?;
    let values = json!({ "place": "3m2vhcx4n7k2e" });
    let request = SavedRequest {
        stamp: RequestStamp::of(&json!({ "id": ID }))?,
        sender: RequestSender::Join,
        saved_at: UtcDateTime::UNIX_EPOCH,
        save_mark: SaveMark([1; 16]),
        changes: vec![SavedChange {
            type_name: "equipment/change_item".to_owned(),
            record: id,
            was: None,
            now: Some(values.clone()),
            is_waiting: true,
        }],
        facts: BTreeMap::from([(id, BTreeMap::from([("car".to_owned(), values)]))]),
    };

    let mut database = LayoutDatabase::create(&folder.path().join("layout.sqlite3"), id)?;
    database.save(&request)?;
    let copy = folder.path().join("copy.sqlite3");
    database.copy_into(&copy, 0)?;
    Ok(fs::read(copy)?)
}

fn open_and_read(file: &Path, id: PermanentId) -> Result<(), OpenError> {
    let database = LayoutDatabase::open_copy(file, id)?;
    database.save_mark()?;
    database.last_saved_at()?;
    database.facts(id)?;
    database.changes_of(id)?;
    database.waiting_changes()?;
    database.close()
}

#[test]
fn the_example_can_be_read() -> Result<(), Box<dyn Error>> {
    let folder = tempdir()?;
    let file = folder.path().join("copy.sqlite3");
    fs::write(&file, EXAMPLE.clone()?)?;
    Ok(open_and_read(&file, ID.parse()?)?)
}

proptest! {
    #![proptest_config(settings(500))]

    // If a damaged database gave the error `InUse`, a person would look for
    // another program that has the database open.
    //
    // This test does not compare the values. SQLite checks only the structure
    // of the file. If the damage turns a saved value into another value that
    // Dispatch-R can read, nothing reports the wrong value.
    #[test]
    fn a_damaged_database_never_gives_a_misleading_error(damage in vec(any::<Damage>(), 1..4)) {
        let example = EXAMPLE.clone().map_err(TestCaseError::fail)?;
        let folder = tempdir()?;
        let file = folder.path().join("copy.sqlite3");
        fs::write(&file, damaged(&example, &damage))?;

        let answer = open_and_read(&file, ID.parse()?);

        prop_assert!(
            matches!(
                answer,
                Ok(())
                    | Err(OpenError::Damaged(_)
                        | OpenError::WrongTables
                        | OpenError::Tables(_)
                        | OpenError::NewerProgram
                        | OpenError::OtherLayout(_)
                        | OpenError::NoLayout
                        | OpenError::LayoutId(_))
            ),
            "{:?}",
            answer
        );
    }
}
