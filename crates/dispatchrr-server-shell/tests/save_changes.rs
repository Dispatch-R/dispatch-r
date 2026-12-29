//! This test saves a change while the database of a made-up layout is open.

#[path = "../../dispatchrr-server/tests/common/layout_database.rs"]
mod layout_database;
#[path = "../../dispatchrr-server/tests/common/open_database.rs"]
mod open_database;

use std::error::Error;
use std::fs;

use dispatchrr_core::RequestStamp;
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, SavedChange};
use layout_database::{LAYOUT_ID, set_up_layout};
use open_database::open_database;
use serde_json::json;

#[test]
fn a_saved_change_is_in_the_database() -> Result<(), Box<dyn Error + Send + Sync>> {
    let folder = tempfile::tempdir()?;
    let data_folder = folder.path();
    fs::create_dir(data_folder.join("layout"))?;
    set_up_layout(data_folder, vec![]).map_err(|error| error.to_string())?;
    let (saver, database) = open_database(data_folder)?;
    let change = SavedChange {
        type_name: "equipment/add_car".to_owned(),
        record: LAYOUT_ID.parse()?,
        was: None,
        now: Some(json!({ "road_number": "300" })),
        is_waiting: true,
    };
    let stamp = RequestStamp::of(&json!({ "id": "3mbq2x5kz7c2a" }))?;
    let waiting = database.with(|open| {
        open.save_changes(stamp, RequestSender::NewItems, vec![change.clone()])?;
        Ok::<_, Box<dyn Error + Send + Sync>>(open.read(LayoutDatabase::waiting_changes)?)
    });
    let waiting = waiting.ok_or("the layout is not open")??;
    let changes: Vec<_> = waiting.into_iter().map(|waiting| waiting.change).collect();
    assert_eq!(changes, [change]);
    saver.finish()?;
    Ok(())
}
