//! These tests label a car, move a car, and add a car. Each test runs the real
//! server program, stops it without a warning, and looks for the change after
//! the next start.

#[path = "common/browser.rs"]
mod browser;
#[path = "common/car_layout.rs"]
mod car_layout;
mod common;
#[path = "../../dispatchrr-server-shell/tests/common/folder_contents.rs"]
mod folder_contents;
#[path = "common/items.rs"]
mod items;
#[path = "common/requests.rs"]
mod requests;
#[path = "common/restarted.rs"]
mod restarted;
#[path = "common/server.rs"]
mod server;
#[path = "common/started.rs"]
mod started;

use std::fs;

use browser::{item_list, port, send};
use car_layout::prepare;
use dispatchrr_core::{PermanentId, RequestStamp};
use dispatchrr_inventory::ItemList;
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, RequestState};
use dispatchrr_server_shell::known_layouts::KnownLayout;
use folder_contents::contents;
use items::item;
use requests::{REQUESTS, save};
use restarted::{other_files, stop_and_start};
use serde_json::json;
use server::{TestResult, start};
use started::start_and_list;

fn count(list: &ItemList) -> Option<usize> {
    list.items.as_ref().map(Vec::len)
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
