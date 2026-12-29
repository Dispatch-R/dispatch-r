//! Makes the database of a made-up layout in a data folder. Dispatch-R cannot
//! set up a layout's folder yet. The tests make the database here instead.

use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;

use dispatchrr_core::{PermanentId, RequestStamp};
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, SaveMark, SavedChange, SavedRequest};
use dispatchrr_server_shell::known_layouts::KnownLayout;
use serde_json::{Value, json};
use time::macros::utc_datetime;

pub const LAYOUT_ID: &str = "3lzy4tq2wsk2b";

/// Makes the database of the layout in the folder `layout`. The database has
/// one saved request with `changes`.
pub fn set_up_layout(data_folder: &Path, changes: Vec<SavedChange>) -> Result<(), Box<dyn Error>> {
    set_up_layout_with_facts(data_folder, changes, BTreeMap::new())
}

/// Does the same as `set_up_layout`. The request also saves these facts.
pub fn set_up_layout_with_facts(
    data_folder: &Path,
    changes: Vec<SavedChange>,
    facts: BTreeMap<PermanentId, BTreeMap<String, Value>>,
) -> Result<(), Box<dyn Error>> {
    let id = LAYOUT_ID.parse()?;
    let known = KnownLayout::open_at(data_folder, id, &data_folder.join("layout"))?;
    let mut database = LayoutDatabase::create(&known.database_file(), id)?;
    database.save(&SavedRequest {
        stamp: RequestStamp::of(&json!({ "id": LAYOUT_ID }))?,
        sender: RequestSender::Person(id),
        saved_at: utc_datetime!(2026-12-24 18:00),
        save_mark: SaveMark([1; 16]),
        changes,
        facts,
    })?;
    database.close()?;
    Ok(())
}
