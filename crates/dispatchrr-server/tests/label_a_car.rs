//! These tests label a car, move a car, and add a car. Each test runs the real
//! server program, stops it without a warning, and looks for the change after
//! the next start.

#[path = "common/browser.rs"]
mod browser;
mod common;
#[path = "../../dispatchrr-server-shell/tests/common/folder_contents.rs"]
mod folder_contents;
#[path = "common/server.rs"]
mod server;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use browser::{item_list, list_with_ids, port, send};
use common::copy_layout;
use dispatchrr_core::{PermanentId, RequestStamp};
use dispatchrr_equipment::InventoryItem;
use dispatchrr_inventory::ItemList;
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, RequestState};
use dispatchrr_server_shell::known_layouts::KnownLayout;
use folder_contents::contents;
use serde_json::{Value, json};
use server::{Server, TestResult, start, write_install_settings};

// After a sudden stop, the server first waits to see if another computer has
// the layout open.
const LONGEST_OPENING: Duration = Duration::from_secs(60);

const REQUESTS: &str = "POST /api/v0/requests";

const SETTINGS: &str = "label_codes = { after_road_number = 4 }\ncopy_numbers = 'plain'";

// Starts the server, and waits until it can take a request. The result has the
// server, its port, and the list of cars.
async fn start_and_list(data_folder: &Path) -> TestResult<(Server, u16, ItemList)> {
    let mut server = start(data_folder)?;
    let port = port(&mut server).await?;
    server
        .wait_at_most(LONGEST_OPENING, "the layout is open for changes")
        .await?;
    let list = list_with_ids(port).await?;
    Ok((server, port, list))
}

fn item(list: &ItemList, id: PermanentId) -> Option<&InventoryItem> {
    let mut items = list.items.iter().flatten();
    items.find(|item| item.id == Some(id))
}

fn count(list: &ItemList) -> Option<usize> {
    list.items.as_ref().map(Vec::len)
}

fn prepare(data_folder: &Path) -> TestResult<PathBuf> {
    write_install_settings(data_folder)?;
    fs::write(data_folder.join("layout.toml"), SETTINGS)?;
    let layout = data_folder.join("layout");
    copy_layout("sample.jmri", &layout)?;
    Ok(layout)
}

// Sends one change, and expects the server to save it. Returns the request.
async fn save(port: u16, id: &str, list: &ItemList, change: &Value) -> TestResult<Value> {
    let request = json!({ "id": id, "layout": list.layout, "changes": [change] });
    let answer = send(port, REQUESTS, "trains.example", &request.to_string()).await?;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.contains(r#""answer":"saved""#), "{answer}");
    Ok(request)
}

// The program stops at once, without a warning. Then it starts again.
async fn stop_and_start(
    mut server: Server,
    data_folder: &Path,
) -> TestResult<(Server, u16, ItemList)> {
    server.program.kill().await?;
    start_and_list(data_folder).await
}

// Leaves out the folder `dispatch-r`, because Dispatch-R writes in it.
fn other_files(layout: &Path) -> TestResult<BTreeMap<PathBuf, Vec<u8>>> {
    let mut files = contents(layout)?;
    files.retain(|path, _| !path.starts_with(layout.join("dispatch-r")));
    Ok(files)
}

// The server cannot write in its data folder, because a folder has the name of
// the file `running.json`.
#[tokio::test]
async fn a_server_that_cannot_save_refuses_a_change() -> TestResult {
    let folder = tempfile::tempdir()?;
    prepare(folder.path())?;
    fs::create_dir(folder.path().join("running.json"))?;
    let mut server = start(folder.path())?;
    let port = port(&mut server).await?;
    server.wait_for("read 6 cars").await?;
    let list = item_list(port).await?;
    assert_eq!(list.layout, None);
    let change = json!({
        "type": "equipment/add_car",
        "record": "3m2vhd6pcfs2g",
        "now": { "road_name": "ATSF", "road_number": "12345" },
    });
    let request = json!({
        "id": "3m2vhd6pcfs2e",
        "layout": "3lzy4tq2wsk2b",
        "changes": [change],
    });
    let answer = send(port, REQUESTS, "trains.example", &request.to_string()).await?;
    assert!(answer.starts_with("HTTP/1.1 422"), "{answer}");
    assert!(answer.contains("layout_not_open"), "{answer}");
    // The checks for the web page also cover this address. The server refuses a
    // request with another host name.
    let answer = send(port, REQUESTS, "other.example", &request.to_string()).await?;
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    let after = item_list(port).await?;
    assert_eq!(count(&after), count(&list));
    Ok(())
}

#[tokio::test]
async fn a_label_is_still_there_after_a_sudden_stop() -> TestResult {
    let folder = tempfile::tempdir()?;
    let layout = prepare(folder.path())?;
    let before = contents(&layout)?;
    let (server, port, first) = start_and_list(folder.path()).await?;
    let mut items = first.items.iter().flatten();
    let car = items.find(|item| item.needs_label_code);
    let id = car.and_then(|car| car.id).ok_or("no car needs a label")?;
    let change = json!({
        "type": "equipment/change_item",
        "record": id,
        "was": { "label_code": "" },
        "now": { "label_code": first.next_code },
    });
    let request = save(port, "3m2vhd6pcfs2e", &first, &change).await?;

    let (mut server, _, second) = stop_and_start(server, folder.path()).await?;
    let car = item(&second, id).ok_or("the car is gone")?;
    assert_eq!(car.label_code, first.next_code);
    assert!(!car.needs_label_code);
    assert_eq!(count(&second), count(&first));
    assert_ne!(second.next_code, first.next_code);
    assert_eq!(other_files(&layout)?, before);

    server.program.kill().await?;
    let id = first.layout.ok_or("the layout has no ID")?;
    let known = KnownLayout::open_at(folder.path(), id, &layout)?;
    let database = LayoutDatabase::open(&known.database_file(), id)?;
    let stamp = RequestStamp::of(&request)?;
    let state = database.state_of(&stamp, RequestSender::HomeNetwork)?;
    assert_eq!(state, RequestState::Repeat);
    Ok(())
}

#[tokio::test]
async fn a_moved_car_is_still_there_after_a_sudden_stop() -> TestResult {
    let folder = tempfile::tempdir()?;
    let layout = prepare(folder.path())?;
    let before = contents(&layout)?;
    let (server, port, first) = start_and_list(folder.path()).await?;
    let id_of = |key: &str| first.places.iter().find(|place| place.key == key)?.id;
    let mut items = first.items.iter().flatten();
    let car = items.find(|item| item.id.is_some() && item.place.is_some());
    let car = car.ok_or("no car has a place")?;
    let id = car.id.ok_or("the car has no ID")?;
    let old = car.place.as_ref().map(|found| found.place.key.as_str());
    let old = old.ok_or("the car has no place")?;
    let mut others = first.places.iter();
    let new = others.find(|place| place.key != old && place.inside.is_some());
    let new = new.ok_or("the layout has only one track")?;
    let change = json!({
        "type": "equipment/change_item",
        "record": id,
        "was": { "place": id_of(old), "shop_track": null },
        "now": { "place": new.id },
    });
    save(port, "3m2vhd6pcfs2e", &first, &change).await?;

    let (_server, _, second) = stop_and_start(server, folder.path()).await?;
    let car = item(&second, id).ok_or("the car is gone")?;
    let found = car.place.as_ref().ok_or("the car has no place")?;
    assert_eq!(found.place.key, new.key);
    assert_eq!(second.places, first.places);
    assert_eq!(other_files(&layout)?, before);
    Ok(())
}

// Somebody replaces the layout's files while the server is off. The new files
// do not have the car that a person added in Dispatch-R.
#[tokio::test]
async fn a_new_car_is_still_there_after_a_stop_and_with_new_files() -> TestResult {
    let folder = tempfile::tempdir()?;
    let layout = prepare(folder.path())?;
    let before = contents(&layout)?;
    let (server, port, first) = start_and_list(folder.path()).await?;
    let id: PermanentId = "3m2vhd6pcfs2g".parse()?;
    let change = json!({
        "type": "equipment/add_car",
        "record": id,
        "now": {
            "road_name": "ATSF",
            "road_number": "12345",
            "type_name": "Boxcar",
            "color": "Red",
            "length": 40,
            "label_code": first.next_code,
        },
    });
    save(port, "3m2vhd6pcfs2f", &first, &change).await?;
    assert_eq!(other_files(&layout)?, before);

    let cars = layout.join("drive/operations/OperationsCarRoster.xml");
    let old_file = fs::read_to_string(&cars)?;
    let new_file = old_file
        .replace("PHW201", "PHW301")
        .replace("\"201\"", "\"301\"");
    assert_ne!(old_file, new_file);
    fs::write(&cars, new_file)?;

    let (_server, port, second) = stop_and_start(server, folder.path()).await?;
    let car = item(&second, id).ok_or("the new car is gone")?;
    assert_eq!(car.label_code, first.next_code);
    assert_eq!(count(&second), count(&first).map(|count| count + 1));
    assert_ne!(second.next_code, first.next_code);

    // A person can still change the car.
    let change = json!({
        "type": "equipment/change_item",
        "record": id,
        "was": { "color": "Red" },
        "now": { "color": "Blue" },
    });
    save(port, "3m2vhd6pcfs2h", &second, &change).await?;
    let third = item_list(port).await?;
    let car = item(&third, id).ok_or("the new car is gone")?;
    assert_eq!(car.details.color, "Blue");
    Ok(())
}
