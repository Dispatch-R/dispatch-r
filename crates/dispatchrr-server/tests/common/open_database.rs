//! Opens the database of a made-up layout for a test.

use std::error::Error;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use dispatchrr_server_shell::backup_report::BackupReport;
use dispatchrr_server_shell::layout_access::LayoutAccess;
use dispatchrr_server_shell::layout_saver::{LayoutSaver, RunningSaver};
use dispatchrr_server_shell::prepared_answer::prepared_answer;
use dispatchrr_server_shell::running_mark::RunningMark;
use dispatchrr_server_shell::shared_database::SharedDatabase;

const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// Opens the database of the layout in the folder `layout`. Returns when the
/// database is open.
#[expect(
    clippy::disallowed_methods,
    reason = "the thread that opens the layout tells nobody when it is done"
)]
pub fn open_database(
    data_folder: &Path,
) -> Result<(RunningSaver, SharedDatabase), Box<dyn Error + Send + Sync>> {
    let database = SharedDatabase::default();
    let saver = LayoutSaver::new(
        data_folder.to_owned(),
        LayoutAccess::new(data_folder.join("layout"), vec![]),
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

    Ok((saver, database))
}
