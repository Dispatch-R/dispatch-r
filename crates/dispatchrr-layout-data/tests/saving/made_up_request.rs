//! Makes the database of a made-up layout and requests that change the layout.
//! The IDs and the type of the change come from the example in section 2 of
//! `docs/architecture/0012-the-public-interface.md`.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use dispatchrr_core::RequestStamp;
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, SaveMark, SavedChange, SavedRequest};
use serde_json::{Value, json};
use tempfile::TempDir;
use time::macros::utc_datetime;

pub type TestResult = Result<(), Box<dyn Error>>;

pub const LAYOUT: &str = "3lzy4tq2wsk2b";
pub const CAR: &str = "3m2vhd6pcfs2e";
pub const FIRST: &str = "3mbq2x5kz7c2a";
pub const SECOND: &str = "3mbq2x5kz7c2b";

pub fn database(folder: &TempDir) -> Result<LayoutDatabase, Box<dyn Error>> {
    let file = folder.path().join("layout.sqlite3");
    Ok(LayoutDatabase::create(&file, LAYOUT.parse()?)?)
}

pub fn person(id: &str) -> Result<RequestSender, Box<dyn Error>> {
    Ok(RequestSender::Person(id.parse()?))
}

pub fn stamp(id: &str, place: &str) -> Result<RequestStamp, Box<dyn Error>> {
    let request = json!({ "id": id, "changes": [{ "now": { "place": place } }] });
    Ok(RequestStamp::of(&request)?)
}

pub fn move_car(id: &str, place: &str, mark: u8) -> Result<SavedRequest, Box<dyn Error>> {
    let place_name = String::from("place");
    Ok(SavedRequest {
        stamp: stamp(id, place)?,
        sender: person("3m2vhb7w5jq2e")?,
        saved_at: utc_datetime!(2026-12-24 18:30),
        save_mark: SaveMark([mark; 16]),
        changes: vec![SavedChange {
            type_name: "equipment/change_item".to_owned(),
            record: CAR.parse()?,
            was: Some(json!({ "place": "3m2vhcx4n7k2e", "shop_track": null })),
            now: Some(json!({ "place": place })),
            is_waiting: true,
        }],
        facts: BTreeMap::from([(CAR.parse()?, BTreeMap::from([(place_name, json!(place))]))]),
    })
}

/// The request that `join` saves if both databases have changes. Each join in a
/// test needs its own number.
pub fn after_join(number: u8) -> Result<SavedRequest, Box<dyn Error>> {
    let id = format!("3mbq2x5kz7d2{}", char::from(b'a' + number));
    Ok(SavedRequest {
        stamp: stamp(&id, "")?,
        sender: RequestSender::Join,
        saved_at: utc_datetime!(2026-12-24 19:00),
        save_mark: SaveMark([100 + number; 16]),
        changes: vec![],
        facts: BTreeMap::new(),
    })
}

pub fn place_of_car(database: &LayoutDatabase) -> Result<Option<Value>, Box<dyn Error>> {
    Ok(database.facts(CAR.parse()?)?.remove("place"))
}

/// Damages a file. The last word `yard` in the file becomes `yarn`.
pub fn damage_the_last_place(file: &Path) -> TestResult {
    let mut contents = fs::read(file)?;
    let place = contents.windows(4).rposition(|bytes| bytes == b"yard");
    let letter = place.and_then(|start| contents.get_mut(start + 3));
    *letter.ok_or("the file does not have the word `yard`")? = b'n';
    Ok(fs::write(file, contents)?)
}
