//! Makes the database of a made-up layout in a data folder, so that a test can
//! start with saved changes in it.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use dispatchrr_core::{PermanentId, RequestStamp};
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, SaveMark, SavedChange, SavedRequest};
use dispatchrr_server_shell::known_layouts::KnownLayout;
use serde_json::{Value, json};
use time::macros::utc_datetime;

pub const LAYOUT_ID: &str = "3lzy4tq2wsk2b";

/// Lets the server save changes. Call this function after
/// `write_install_settings`.
pub fn allow_changes(data_folder: &Path) -> Result<(), Box<dyn Error>> {
    let file = data_folder.join("install.toml");
    let settings = fs::read_to_string(&file).unwrap_or_default();
    fs::write(file, format!("{settings}\nhome_network_may_change = true"))?;
    Ok(())
}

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
    allow_changes(data_folder)?;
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
