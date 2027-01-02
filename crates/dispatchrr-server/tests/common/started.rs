//! Starts the server and waits until it can take a request.

use std::path::Path;
use std::time::Duration;

use dispatchrr_inventory::ItemList;

use crate::browser::{list_with_ids, port};
use crate::server::{Server, TestResult, start};

// After a sudden stop, the server first waits to see if another computer has
// the layout open.
const LONGEST_OPENING: Duration = Duration::from_secs(60);

/// Returns the server, its port, and the list of cars. The port comes from what
/// this server printed, so no other server can answer.
pub async fn start_and_list(data_folder: &Path) -> TestResult<(Server, u16, ItemList)> {
    let mut server = start(data_folder)?;
    let port = port(&mut server).await?;
    server
        .wait_at_most(LONGEST_OPENING, "the layout is open for changes")
        .await?;
    let list = list_with_ids(port).await?;
    Ok((server, port, list))
}
