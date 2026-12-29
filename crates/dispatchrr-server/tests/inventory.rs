//! These tests keep the database of a made-up layout open and look at the list
//! that the browser gets. Each layout is in a new folder.

#[path = "common/layout_database.rs"]
mod layout_database;
#[path = "common/open_database.rs"]
mod open_database;

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::pin::Pin;

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{CommonDetails, DccRecord, EquipmentRecord, ModelDetails};
use dispatchrr_equipment_server::{InventoryRecords, item_key};
use dispatchrr_inventory::ItemList;
use dispatchrr_jmri_storage::JmriStorage;
use dispatchrr_layout_data::SavedChange;
use dispatchrr_server::inventory::Inventory;
use dispatchrr_server_shell::layout_saver::{RunningSaver, new_id_maker};
use dispatchrr_server_shell::prepared_answer::prepared_answer;
use dispatchrr_server_shell::shared_database::SharedDatabase;
use http::Request;
use http_body_util::BodyExt;
use layout_database::{set_up_layout, set_up_layout_with_facts};
use open_database::open_database;
use serde_json::{Value, json};
use tower::ServiceExt;

type TestResult<T = ()> = Result<T, Box<dyn Error + Send + Sync>>;

const NEW_CAR: &str = "3m2vhd6pcfs2e";

fn open_layout(folder: &Path, numbers: &[&str]) -> TestResult<Server> {
    layout(folder, vec![])?;
    let server = Server::start(folder)?;
    server.inventory.replace(Some(cars(numbers)), vec![]);
    Ok(server)
}

// The server answers with this JSON when the browser asks for the list.
type ListJson = Pin<Box<dyn Future<Output = TestResult<Vec<u8>>>>>;
type AskForList = Box<dyn Fn() -> ListJson>;

struct Server {
    saver: RunningSaver,
    inventory: Inventory,
    database: SharedDatabase,
    ask_for_list: AskForList,
}

impl Server {
    fn start(data_folder: &Path) -> TestResult<Self> {
        let (saver, database) = open_database(data_folder)?;
        let (list, pages) = prepared_answer("/items");
        let ask_for_list = Box::new(move || -> ListJson {
            let pages = pages.clone();
            Box::pin(async move {
                let request = Request::get("/items").body(String::new())?;
                let answer = pages.oneshot(request).await?;
                Ok(answer.into_body().collect().await?.to_bytes().to_vec())
            })
        });
        let limits = Box::new(JmriStorage::default());
        let inventory = Inventory::new(None, limits, database.clone(), list, new_id_maker()?);
        Ok(Self {
            saver,
            inventory,
            database,
            ask_for_list,
        })
    }

    fn car_ids(&self) -> TestResult<BTreeMap<PermanentId, Value>> {
        self.facts("equipment/car_key")
    }

    fn facts(&self, name: &str) -> TestResult<BTreeMap<PermanentId, Value>> {
        let facts = self
            .database
            .with(|open| open.read(|database| database.facts_named(name)));
        Ok(facts.ok_or("the layout is not open")??)
    }
}

// Returns the key and the road number of each car in the list.
async fn listed(ask_for_list: &AskForList) -> TestResult<Vec<(String, String)>> {
    let json = ask_for_list().await?;
    let list: ItemList = serde_json::from_slice(&json)?;
    let items = list.items.ok_or("the server has no list")?;
    let cars = items.iter().map(|item| {
        let (_, key) = item_key(&item.keys);
        (key, item.details.common.full_road_number.clone())
    });
    Ok(cars.collect())
}

fn layout(data_folder: &Path, changes: Vec<SavedChange>) -> TestResult {
    fs::create_dir(data_folder.join("layout"))?;
    set_up_layout(data_folder, changes).map_err(|error| error.to_string())?;
    Ok(())
}

fn cars(numbers: &[&str]) -> InventoryRecords {
    let cars = numbers.iter().map(|number| EquipmentRecord {
        key: format!("PHW{number}"),
        details: ModelDetails {
            common: CommonDetails {
                full_road_number: (*number).to_owned(),
                ..CommonDetails::default()
            },
            ..ModelDetails::default()
        },
        dcc_key: None,
        place: None,
    });
    InventoryRecords {
        places: vec![],
        cars: cars.collect(),
        locomotives: vec![],
        dcc: Some(vec![]),
        dcc_was_read: true,
    }
}

fn new_car() -> TestResult<SavedChange> {
    Ok(SavedChange {
        type_name: "equipment/add_car".to_owned(),
        record: NEW_CAR.parse()?,
        was: None,
        now: Some(json!({ "road_name": "PHW", "road_number": "300" })),
        is_waiting: true,
    })
}

fn pair(key: &str, number: &str) -> (String, String) {
    (key.to_owned(), number.to_owned())
}

#[tokio::test]
async fn a_saved_car_is_in_the_list_after_every_start() -> TestResult {
    let folder = tempfile::tempdir()?;
    layout(folder.path(), vec![new_car()?])?;
    let mut ids = vec![];

    for _ in 0..2 {
        let server = Server::start(folder.path())?;
        assert_eq!(
            server
                .inventory
                .replace(Some(cars(&["100", "200"])), vec![]),
            Vec::<String>::new()
        );
        let expected = [
            pair("PHW100", "100"),
            pair("PHW200", "200"),
            pair(NEW_CAR, "300"),
        ];
        assert_eq!(listed(&server.ask_for_list).await?, expected);
        ids.push(server.car_ids()?);
        server.saver.finish()?;
    }

    // The server saved the IDs at the first start and found them again at the
    // second start.
    let keys: Vec<_> = ids[0].values().collect();
    assert_eq!(keys, [&json!("PHW100"), &json!("PHW200")]);
    assert_eq!(ids[0], ids[1]);
    Ok(())
}

// A person changes the number of a car from 200 to 201 in the other program and
// adds PHW 202. The server cannot tell if PHW 201 is the old car. The test
// checks that both cars get an ID and that the old car is gone.
#[test]
fn a_car_with_a_new_number_is_a_new_car() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &["100", "200"])?;
    let before = server.car_ids()?;
    let problems = server
        .inventory
        .replace(Some(cars(&["100", "201", "202"])), vec![]);
    assert_eq!(problems, Vec::<String>::new());

    let after = server.car_ids()?;
    let keys: Vec<_> = after.values().collect();
    let expected = ["PHW100", "PHW200", "PHW201", "PHW202"].map(|key| json!(key));
    assert_eq!(keys, expected.iter().collect::<Vec<_>>());
    assert!(before.iter().all(|(id, key)| after.get(id) == Some(key)));
    let old = before.keys().nth(1).ok_or("no second car")?;
    let gone = server.facts("equipment/is_gone")?;
    assert_eq!(gone, BTreeMap::from([(*old, json!(true))]));
    server.saver.finish()?;
    Ok(())
}

// A locomotive with two records keeps its ID while it has one of them. If the
// server has never read the DCC records, nothing is saved.
#[test]
fn a_locomotive_keeps_its_id_when_a_record_goes_away() -> TestResult {
    let folder = tempfile::tempdir()?;
    layout(folder.path(), vec![])?;
    let server = Server::start(folder.path())?;
    let mut both = cars(&[]);
    both.dcc = Some(vec![DccRecord {
        key: "Old 10".to_owned(),
        common: CommonDetails::default(),
    }]);
    let only_dcc = both.clone();
    both.locomotives = cars(&["10"]).cars;
    both.locomotives[0].dcc_key = Some("Old 10".to_owned());
    let mut unreadable = cars(&["100"]);
    unreadable.dcc = None;
    let mut ids = vec![];
    let mut equipment = vec![];

    for records in [&only_dcc, &both, &unreadable, &only_dcc] {
        let problems = server.inventory.replace(Some(records.clone()), vec![]);
        assert_eq!(problems, Vec::<String>::new());
        ids.push(server.facts("equipment/dcc_key")?);
        equipment.push(server.facts("equipment/locomotive_key")?);
    }

    assert_eq!(ids[0].len(), 1);
    let sizes: Vec<_> = equipment.iter().map(BTreeMap::len).collect();
    assert_eq!(sizes, [0, 1, 1, 0]);
    assert_eq!(equipment[1].keys().next(), ids[0].keys().next());
    assert!(ids.iter().all(|later| *later == ids[0]));
    assert_eq!(server.facts("equipment/car_key")?, BTreeMap::new());
    assert_eq!(server.facts("equipment/is_gone")?, BTreeMap::new());
    server.saver.finish()?;
    Ok(())
}

// A copied locomotive file can put a second entry with the same name in the
// roster. Another locomotive can also use the entry.
#[test]
fn a_repeated_roster_entry_keeps_its_id() -> TestResult {
    let entry = DccRecord {
        key: "Old 10".to_owned(),
        common: CommonDetails::default(),
    };
    let mut only_entries = cars(&[]);
    only_entries.dcc = Some(vec![entry.clone(), entry]);
    let mut linked = only_entries.clone();
    linked.locomotives = cars(&["10"]).cars;
    linked.locomotives[0].dcc_key = Some("Old 10".to_owned());

    for records in [only_entries, linked] {
        let folder = tempfile::tempdir()?;
        layout(folder.path(), vec![])?;
        let server = Server::start(folder.path())?;
        let mut saved = vec![];

        for _ in 0..3 {
            let problems = server.inventory.replace(Some(records.clone()), vec![]);
            assert_eq!(problems, Vec::<String>::new());
            let locomotives = server.facts("equipment/locomotive_key")?;
            saved.push((server.facts("equipment/dcc_key")?, locomotives));
        }

        assert_eq!(saved[0].0.len(), 1);
        assert_eq!(saved[0], saved[1]);
        assert_eq!(saved[1], saved[2]);
        server.saver.finish()?;
    }

    Ok(())
}

// A key is always a text. The number here stands for a damaged fact.
#[tokio::test]
async fn a_damaged_fact_is_reported_and_the_list_stays() -> TestResult {
    let folder = tempfile::tempdir()?;
    fs::create_dir(folder.path().join("layout"))?;
    let key = BTreeMap::from([("equipment/car_key".to_owned(), json!(5))]);
    let facts = BTreeMap::from([(NEW_CAR.parse()?, key)]);
    set_up_layout_with_facts(folder.path(), vec![], facts).map_err(|error| error.to_string())?;
    let server = Server::start(folder.path())?;
    let problems = server.inventory.replace(Some(cars(&["100"])), vec![]);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].starts_with("cannot read the saved cars or give IDs to new ones: "));
    let expected = [pair("PHW100", "100")];
    assert_eq!(listed(&server.ask_for_list).await?, expected);
    server.saver.finish()?;
    Ok(())
}

// A saved change needs the car's ID to find the car in the files.
#[tokio::test]
async fn a_saved_change_of_a_car_in_the_files_is_in_the_list() -> TestResult {
    let folder = tempfile::tempdir()?;
    let car = NEW_CAR.parse()?;
    let change = SavedChange {
        type_name: "equipment/change_item".to_owned(),
        record: car,
        was: Some(json!({ "road_number": "100" })),
        now: Some(json!({ "road_number": "101" })),
        is_waiting: true,
    };
    let key = BTreeMap::from([("equipment/car_key".to_owned(), json!("PHW100"))]);
    let facts = BTreeMap::from([(car, key)]);
    fs::create_dir(folder.path().join("layout"))?;
    set_up_layout_with_facts(folder.path(), vec![change], facts)
        .map_err(|error| error.to_string())?;
    let server = Server::start(folder.path())?;
    server.inventory.replace(Some(cars(&["100"])), vec![]);
    let expected = [pair("PHW100", "101")];
    assert_eq!(listed(&server.ask_for_list).await?, expected);
    server.saver.finish()?;

    server.inventory.replace(Some(cars(&["100"])), vec![]);
    assert_eq!(listed(&server.ask_for_list).await?, expected);
    Ok(())
}

// PHW 200 goes away and comes back.
#[test]
fn a_car_that_comes_back_is_no_longer_gone() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &["100", "200"])?;
    let ids = server.car_ids()?;
    server.inventory.replace(Some(cars(&["100"])), vec![]);
    assert_eq!(server.facts("equipment/is_gone")?.len(), 1);
    server
        .inventory
        .replace(Some(cars(&["100", "200"])), vec![]);
    assert_eq!(server.facts("equipment/is_gone")?, BTreeMap::new());
    assert_eq!(server.car_ids()?, ids);
    server.saver.finish()?;
    Ok(())
}

// In the other program, a person links the locomotive to another DCC record.
// The old DCC record stays on the layout.
#[test]
fn a_locomotive_with_another_dcc_record_keeps_its_id() -> TestResult {
    let folder = tempfile::tempdir()?;
    layout(folder.path(), vec![])?;
    let server = Server::start(folder.path())?;
    let mut records = cars(&[]);
    records.locomotives = cars(&["10"]).cars;
    let dcc = |key: &str| DccRecord {
        key: key.to_owned(),
        common: CommonDetails::default(),
    };
    records.dcc = Some(vec![dcc("Old 10")]);
    records.locomotives[0].dcc_key = Some("Old 10".to_owned());
    server.inventory.replace(Some(records.clone()), vec![]);
    let locomotives = server.facts("equipment/locomotive_key")?;
    let locomotive = locomotives.keys().next().ok_or("no ID")?;

    records.dcc = Some(vec![dcc("Old 10"), dcc("New 10")]);
    records.locomotives[0].dcc_key = Some("New 10".to_owned());
    server.inventory.replace(Some(records), vec![]);
    assert_eq!(server.facts("equipment/locomotive_key")?, locomotives);
    let mut keys = server.facts("equipment/dcc_key")?;
    assert_eq!(keys.remove(locomotive), Some(json!("New 10")));
    assert_eq!(keys.into_values().collect::<Vec<_>>(), [json!("Old 10")]);
    server.saver.finish()?;
    Ok(())
}

// Nobody has set the layout up. The browser still gets the cars.
#[tokio::test]
async fn a_layout_without_a_database_has_a_list() -> TestResult {
    let (list, pages) = prepared_answer("/items");
    let limits = Box::new(JmriStorage::default());
    let database = SharedDatabase::default();
    let inventory = Inventory::new(None, limits, database, list, new_id_maker()?);
    let problems = inventory.replace(Some(cars(&["100"])), vec![]);
    assert_eq!(problems, Vec::<String>::new());
    let request = Request::get("/items").body(String::new())?;
    let answer = pages.oneshot(request).await?;
    let json = answer.into_body().collect().await?.to_bytes();
    let list: ItemList = serde_json::from_slice(&json)?;
    assert_eq!(list.items.map(|items| items.len()), Some(1));
    Ok(())
}

// A drive that is not connected closes the database.
#[tokio::test]
async fn the_list_keeps_a_saved_car_while_the_database_is_closed() -> TestResult {
    let folder = tempfile::tempdir()?;
    layout(folder.path(), vec![new_car()?])?;
    let server = Server::start(folder.path())?;
    server.inventory.replace(Some(cars(&["100"])), vec![]);
    server.saver.finish()?;
    assert!(server.database.with(|_| ()).is_none());

    server.inventory.replace(Some(cars(&["100"])), vec![]);
    let expected = [pair("PHW100", "100"), pair(NEW_CAR, "300")];
    assert_eq!(listed(&server.ask_for_list).await?, expected);
    Ok(())
}
