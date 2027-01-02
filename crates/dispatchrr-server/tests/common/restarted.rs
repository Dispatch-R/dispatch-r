//! Stops the server without a warning and starts it again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dispatchrr_inventory::ItemList;

use crate::folder_contents::contents;
use crate::server::{Server, TestResult};
use crate::started::start_and_list;

/// The program stops at once, without a warning. Then it starts again.
pub async fn stop_and_start(
    mut server: Server,
    data_folder: &Path,
) -> TestResult<(Server, u16, ItemList)> {
    server.program.kill().await?;
    start_and_list(data_folder).await
}

/// Returns the layout's files. Leaves out the folder `dispatch-r`, because
/// Dispatch-R writes in it.
pub fn other_files(layout: &Path) -> TestResult<BTreeMap<PathBuf, Vec<u8>>> {
    let mut files = contents(layout)?;
    files.retain(|path, _| !path.starts_with(layout.join("dispatch-r")));
    Ok(files)
}
