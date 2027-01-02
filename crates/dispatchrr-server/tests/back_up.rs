//! A backup of the running server fails, and a person tries it again. The test
//! draws the page without a browser, and the page downloads from the server.

#[path = "common/browser.rs"]
mod browser;
#[path = "common/car_layout.rs"]
mod car_layout;
#[path = "common/cars.rs"]
mod cars;
mod common;
#[path = "common/download.rs"]
mod download;
#[path = "common/frame_page.rs"]
mod frame_page;
#[path = "../../dispatchrr-web-shell/tests/common/mod.rs"]
mod page_settings;
#[path = "common/requests.rs"]
mod requests;
#[path = "../../dispatchrr-inventory-screens/tests/screen/mod.rs"]
mod screen;
#[path = "common/server.rs"]
mod server;
#[path = "common/started.rs"]
mod started;

use std::fs;
use std::path::Path;
use std::time::Instant;

use browser::{send, split_answer};
use car_layout::prepare;
use cars::car_id;
use dispatchrr_core::backup::BackupState;
use dispatchrr_core::{PermanentId, RequestStamp};
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, RequestState};
use download::connect_to;
use frame_page::{TIMES, open_page};
use requests::save;
use serde_json::json;
use server::{LONGEST_WAIT, TestResult};
use started::start_and_list;

const LINE: &str = r#"class="backup-line""#;

async fn press_back_up_now(port: u16) -> TestResult {
    let line = "POST /api/v0/layout/back_up_now";
    let answer = send(port, line, "trains.example", "").await?;
    let (status, _, _) = split_answer(&answer)?;
    assert_eq!(status, 202, "{answer}");
    Ok(())
}

async fn backup_state(port: u16) -> TestResult<BackupState> {
    let line = "GET /api/v0/layout/backup";
    let answer = send(port, line, "trains.example", "").await?;
    let (_, _, body) = split_answer(&answer)?;
    Ok(serde_json::from_str(body)?)
}

// Opens the copy in the layout's folder. Each copy has a number in its name,
// and only the newest copy stays.
fn open_copy(data_folder: &Path, id: PermanentId) -> TestResult<LayoutDatabase> {
    let mut copies = Vec::new();

    for entry in fs::read_dir(data_folder.join("layout/dispatch-r"))? {
        let path = entry?.path();

        if path.extension().is_some_and(|end| end == "sqlite3") {
            copies.push(path);
        }
    }

    assert_eq!(copies.len(), 1, "{copies:?}");
    let file = data_folder.join("copy.sqlite3");
    fs::copy(copies.first().ok_or("the copy is missing")?, &file)?;
    Ok(LayoutDatabase::open_copy(&file, id)?)
}

#[tokio::test]
async fn a_person_sees_a_failed_backup_and_tries_again() -> TestResult {
    let folder = tempfile::tempdir()?;
    let layout = prepare(folder.path())?;
    // The copy cannot be written, because a folder has the name of its file.
    let block = layout.join("dispatch-r/layout-1.sqlite3.new");
    fs::create_dir_all(&block)?;
    let (_server, port, list) = start_and_list(folder.path()).await?;

    connect_to(port);
    let mut page = open_page("#home");
    page.set_state("#shop".to_owned());
    page.run_until("the list", |page| page.html().contains("PHW 200"))
        .await;
    page.type_text("PHW");
    page.click("your-settings");

    let change = json!({
        "type": "equipment/change_item",
        "record": car_id(&list, "200")?,
        "was": { "color": "Red" },
        "now": { "color": "Green" },
    });
    let request = save(port, "3m2vhd6pcfs2e", &list, &change).await?;
    let start = Instant::now();

    while !page.html().contains(LINE) {
        assert!(start.elapsed() < LONGEST_WAIT, "{}", page.html());
        press_back_up_now(port).await?;
        page.run_for(TIMES.pause * 4).await;
    }

    let failure = backup_state(port).await?.failure;
    let tries = failure.map(|failure| failure.failed_tries);
    assert!(tries >= Some(2), "{tries:?}");
    // The folder has never had a copy. The person's search and the open
    // settings stay.
    page.assert_shows(&["No backup yet", r#"value="PHW""#, "settings-panel"], &[]);

    fs::remove_dir(&block)?;
    press_back_up_now(port).await?;
    page.run_until("no line", |page| !page.html().contains(LINE))
        .await;

    let id = list.layout.ok_or("the layout has no ID")?;
    let copy = open_copy(folder.path(), id)?;
    let stamp = RequestStamp::of(&request)?;
    let state = copy.state_of(&stamp, RequestSender::HomeNetwork)?;
    assert_eq!(state, RequestState::Repeat);
    Ok(())
}
