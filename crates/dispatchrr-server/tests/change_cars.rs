//! A person changes cars with requests to the real server program, and reads
//! the list of cars afterward. The rules are in sections 2 to 4 of
//! `docs/architecture/0012-the-public-interface.md`.

#[path = "common/browser.rs"]
mod browser;
#[path = "common/car_layout.rs"]
mod car_layout;
#[path = "common/cars.rs"]
mod cars;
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

use std::path::Path;

use browser::{item_list, request_text};
use car_layout::{prepare, prepare_with_places};
use cars::car_id;
use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{InventoryItem, ShopState};
use dispatchrr_inventory::ItemList;
use folder_contents::contents;
use items::item;
use requests::{REQUESTS, answer_to, request, save};
use restarted::{other_files, stop_and_start};
use serde_json::{Value, json};
use server::{Server, TestResult};
use started::start_and_list;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

fn change(record: PermanentId, was: &Value, now: &Value) -> Value {
    json!({ "type": "equipment/change_item", "record": record, "was": was, "now": now })
}

fn car(list: &ItemList, id: PermanentId) -> TestResult<&InventoryItem> {
    Ok(item(list, id).ok_or("the car is gone")?)
}

fn color(list: &ItemList, id: PermanentId) -> TestResult<&str> {
    Ok(&car(list, id)?.details.color)
}

// The ID of the place that has this key in the layout's files.
fn place_id(list: &ItemList, key: &str) -> TestResult<PermanentId> {
    let place = list.places.iter().find(|place| place.key == key);
    let id = place.and_then(|place| place.id);
    Ok(id.ok_or_else(|| format!("no place {key} has an ID"))?)
}

// The answer can put a value at any depth. This function finds the first field
// that has this name.
fn field<'a>(answer: &'a Value, name: &str) -> Option<&'a Value> {
    match answer {
        Value::Object(fields) => fields
            .get(name)
            .or_else(|| fields.values().find_map(|value| field(value, name))),
        Value::Array(values) => values.iter().find_map(|value| field(value, name)),
        _ => None,
    }
}

// Starts the server, and finds the cars PHW 200 and PHW 201.
async fn start_with_two_cars(
    data_folder: &Path,
) -> TestResult<(Server, u16, ItemList, [PermanentId; 2])> {
    prepare(data_folder)?;
    let (server, port, list) = start_and_list(data_folder).await?;
    let cars = [car_id(&list, "200")?, car_id(&list, "201")?];
    Ok((server, port, list, cars))
}

#[tokio::test]
async fn a_person_corrects_the_facts_about_a_car() -> TestResult {
    let folder = tempfile::tempdir()?;
    let layout = prepare(folder.path())?;
    let before = contents(&layout)?;
    let (server, port, first) = start_and_list(folder.path()).await?;
    let id = car_id(&first, "200")?;
    // The car file has the car PHW 200, which is red and has no owner and no
    // comment.
    let was = json!({
        "road_name": "PHW", "road_number": "200", "color": "Red", "owner": "", "comment": "",
    });
    let now = json!({
        "road_name": "C&E", "road_number": "205", "color": "Green", "owner": "Kim",
        "comment": "Has metal wheels",
    });
    save(port, "3m2vhd6pcfs2e", &first, &change(id, &was, &now)).await?;
    let check = |list: &ItemList| -> TestResult {
        let details = &car(list, id)?.details;
        assert_eq!(details.common.road_name, "C&E");
        assert_eq!(details.common.full_road_number, "205");
        assert_eq!(details.color, "Green");
        assert_eq!(details.common.owner, "Kim");
        assert_eq!(details.common.comment, "Has metal wheels");
        Ok(())
    };
    check(&item_list(port).await?)?;

    let (_server, _, second) = stop_and_start(server, folder.path()).await?;
    check(&second)?;
    assert_eq!(other_files(&layout)?, before);
    Ok(())
}

// The location file has the track `1s2` in the location `1`, and the car file
// puts the car PHW 200 at the location `5`.
#[tokio::test]
async fn a_person_sends_a_car_to_the_shop_and_back() -> TestResult {
    let folder = tempfile::tempdir()?;
    prepare_with_places(folder.path(), "[places.1s2]\nrole = 'fault'")?;
    let (_server, port, first) = start_and_list(folder.path()).await?;
    let id = car_id(&first, "200")?;
    assert_eq!(car(&first, id)?.shop, None);
    let workbench = place_id(&first, "5")?;
    let fault = place_id(&first, "1s2")?;
    let send = change(
        id,
        &json!({ "place": workbench, "shop_track": null }),
        &json!({ "shop_track": fault }),
    );
    save(port, "3m2vhd6pcfs2e", &first, &send).await?;

    let second = item_list(port).await?;
    let shop = &car(&second, id)?.shop;
    let on_track = matches!(shop, Some(ShopState::Fault(shop)) if shop.place.key == "1s2");
    assert!(on_track, "{shop:?}");

    // The next request gives the car the place that the list shows for it.
    let shown = car(&second, id)?.place.as_ref();
    let shown = place_id(&second, &shown.ok_or("the car has no place")?.place.key)?;
    let bring_back = change(
        id,
        &json!({ "place": shown, "shop_track": fault }),
        &json!({ "place": workbench, "shop_track": null }),
    );
    save(port, "3m2vhd6pcfs2f", &second, &bring_back).await?;

    let third = item_list(port).await?;
    let car = car(&third, id)?;
    assert_eq!(car.shop, None);
    let place = car.place.as_ref().ok_or("the car has no place")?;
    assert_eq!(place.place.key, "5");
    Ok(())
}

#[tokio::test]
async fn a_person_changes_several_cars_at_once() -> TestResult {
    let folder = tempfile::tempdir()?;
    let (_server, port, first, [one, two]) = start_with_two_cars(folder.path()).await?;
    let paint =
        |id, from: &str, to: &str| change(id, &json!({ "color": from }), &json!({ "color": to }));
    let both = [paint(one, "Red", "Green"), paint(two, "Red", "Green")];
    let (status, answer) = answer_to(port, &request("3m2vhd6pcfs2e", &first, &both)).await?;
    assert_eq!(
        (status, answer.get("answer")),
        (200, Some(&json!("saved"))),
        "{answer}"
    );
    let second = item_list(port).await?;
    assert_eq!([color(&second, one)?, color(&second, two)?], ["Green"; 2]);

    // No car has the ID of the second change.
    let nobody = "3m2vhd6pcfs2z".parse()?;
    let mixed = [paint(one, "Green", "Blue"), paint(nobody, "Red", "Blue")];
    let (status, answer) = answer_to(port, &request("3m2vhd6pcfs2f", &second, &mixed)).await?;
    assert_eq!(
        (status, answer.get("answer")),
        (422, Some(&json!("refused"))),
        "{answer}"
    );
    let third = item_list(port).await?;
    assert_eq!(third.items, second.items);
    Ok(())
}

#[tokio::test]
async fn the_second_person_learns_about_the_first_persons_change() -> TestResult {
    let folder = tempfile::tempdir()?;
    prepare(folder.path())?;
    let (_server, port, first) = start_and_list(folder.path()).await?;
    let id = car_id(&first, "200")?;
    let was_red = json!({ "color": "Red" });
    let green = change(id, &was_red, &json!({ "color": "Green" }));
    let blue = change(id, &was_red, &json!({ "color": "Blue" }));
    // The second person writes this change before the first person's change.
    let comment = change(
        id,
        &json!({ "comment": "" }),
        &json!({ "comment": "Needs a coupler" }),
    );
    save(port, "3m2vhd6pcfs2e", &first, &green).await?;

    let late = request("3m2vhd6pcfs2f", &first, &[blue]);
    let (status, answer) = answer_to(port, &late).await?;
    assert_eq!(
        (status, answer.get("answer")),
        (409, Some(&json!("conflict"))),
        "{answer}"
    );
    assert_eq!(field(&answer, "color"), Some(&json!("Green")), "{answer}");
    assert_eq!(color(&item_list(port).await?, id)?, "Green");

    let blue = change(
        id,
        &json!({ "color": "Green" }),
        &json!({ "color": "Blue" }),
    );
    save(port, "3m2vhd6pcfs2g", &first, &blue).await?;
    save(port, "3m2vhd6pcfs2h", &first, &comment).await?;

    let last = item_list(port).await?;
    assert_eq!(color(&last, id)?, "Blue");
    assert_eq!(car(&last, id)?.details.common.comment, "Needs a coupler");
    Ok(())
}

#[tokio::test]
async fn a_label_code_that_is_in_use_is_refused() -> TestResult {
    let folder = tempfile::tempdir()?;
    let (_server, port, first, [one, two]) = start_with_two_cars(folder.path()).await?;
    let label = |id| {
        change(
            id,
            &json!({ "label_code": "" }),
            &json!({ "label_code": first.next_code }),
        )
    };
    save(port, "3m2vhd6pcfs2e", &first, &label(one)).await?;
    let second = item_list(port).await?;

    let again = request("3m2vhd6pcfs2f", &first, &[label(two)]);
    let (status, answer) = answer_to(port, &again).await?;

    assert_eq!(
        (status, answer.get("answer")),
        (422, Some(&json!("refused"))),
        "{answer}"
    );
    assert_eq!(
        field(&answer, "reason"),
        Some(&json!("code_in_use")),
        "{answer}"
    );
    assert_eq!(field(&answer, "item"), Some(&json!(one)), "{answer}");
    assert_eq!(item_list(port).await?.items, second.items);
    Ok(())
}

// Sends a request, and closes the connection without reading the answer.
async fn send_and_hang_up(port: u16, request: &Value) -> TestResult {
    let text = request_text(REQUESTS, "trains.example", &request.to_string());
    let mut browser = TcpStream::connect(("127.0.0.1", port)).await?;
    browser.write_all(text.as_bytes()).await?;
    Ok(())
}

#[tokio::test]
async fn a_change_that_is_sent_again_is_made_once() -> TestResult {
    let folder = tempfile::tempdir()?;
    prepare(folder.path())?;
    let (_server, port, first) = start_and_list(folder.path()).await?;
    let id = car_id(&first, "200")?;
    let green = change(id, &json!({ "color": "Red" }), &json!({ "color": "Green" }));
    let green = request("3m2vhd6pcfs2e", &first, &[green]);
    send_and_hang_up(port, &green).await?;

    // The first request may or may not have reached the server.
    let (status, answer) = answer_to(port, &green).await?;
    assert_eq!(status, 200, "{answer}");
    let made = [json!("saved"), json!("done")];
    assert!(
        answer.get("answer").is_some_and(|name| made.contains(name)),
        "{answer}"
    );
    let (status, answer) = answer_to(port, &green).await?;
    assert_eq!(
        (status, answer.get("answer")),
        (200, Some(&json!("done"))),
        "{answer}"
    );
    assert_eq!(color(&item_list(port).await?, id)?, "Green");

    let blue = change(
        id,
        &json!({ "color": "Green" }),
        &json!({ "color": "Blue" }),
    );
    save(port, "3m2vhd6pcfs2f", &first, &blue).await?;
    let (status, answer) = answer_to(port, &green).await?;
    assert_eq!(
        (status, answer.get("answer")),
        (200, Some(&json!("done"))),
        "{answer}"
    );
    assert_eq!(color(&item_list(port).await?, id)?, "Blue");
    Ok(())
}
