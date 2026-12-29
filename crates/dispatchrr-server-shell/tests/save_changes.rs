//! This test saves a change while the database of a made-up layout is open.

#[path = "../../dispatchrr-server/tests/common/layout_database.rs"]
mod layout_database;

use std::error::Error;
use std::fs;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use dispatchrr_core::RequestStamp;
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, SavedChange};
use dispatchrr_server_shell::backup_report::BackupReport;
use dispatchrr_server_shell::layout_access::LayoutAccess;
use dispatchrr_server_shell::layout_saver::LayoutSaver;
use dispatchrr_server_shell::prepared_answer::prepared_answer;
use dispatchrr_server_shell::running_mark::RunningMark;
use dispatchrr_server_shell::shared_database::SharedDatabase;
use layout_database::{LAYOUT_ID, set_up_layout};
use serde_json::json;

const LONGEST_WAIT: Duration = Duration::from_secs(30);

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the thread that opens the layout tells nobody when it is done"
)]
fn a_saved_change_is_in_the_database() -> Result<(), Box<dyn Error + Send + Sync>> {
    let folder = tempfile::tempdir()?;
    let data_folder = folder.path();
    fs::create_dir(data_folder.join("layout"))?;
    set_up_layout(data_folder, vec![]).map_err(|error| error.to_string())?;
    let database = SharedDatabase::default();
    let saver = LayoutSaver::new(
        data_folder.to_owned(),
        LayoutAccess::new(data_folder.join("layout"), vec![]),
        true,
        Arc::new(RunningMark::claim(data_folder)?),
        database.clone(),
        BackupReport::new(prepared_answer("/backup").0),
    )?;
    let saver = saver.start()?;
    let start = Instant::now();

    while database.with(|_| ()).is_none() {
        assert!(start.elapsed() < LONGEST_WAIT, "the layout is not open");
        thread::sleep(Duration::from_millis(20));
    }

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
