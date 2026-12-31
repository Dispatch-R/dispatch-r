//! These tests keep the database of a made-up layout open and look at the list
//! that the browser gets. Each layout is in a new folder.

#[path = "../../dispatchrr-equipment-server/tests/common/changes.rs"]
mod changes;
#[path = "common/layout_database.rs"]
mod layout_database;
#[path = "common/open_database.rs"]
mod open_database;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::num::NonZeroU8;
use std::path::Path;
use std::pin::Pin;

use changes::{add, change};
use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{
    ChangeProblem, CommonDetails, CopyForm, DccRecord, EquipmentRecord, LabelCodes, LayoutSettings,
    ModelDetails, Place, PlaceSettings, RecordType, Role,
};
use dispatchrr_equipment_server::{InventoryRecords, item_key};
use dispatchrr_inventory::ItemList;
use dispatchrr_jmri_storage::JmriStorage;
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, SavedChange};
use dispatchrr_server::car_requests::{Answer, Refusal};
use dispatchrr_server::inventory::Inventory;
use dispatchrr_server_shell::layout_access::LayoutAccess;
use dispatchrr_server_shell::layout_saver::{RunningSaver, new_id_maker};
use dispatchrr_server_shell::open_layout::DatabaseFolders;
use dispatchrr_server_shell::prepared_answer::prepared_answer;
use dispatchrr_server_shell::shared_database::SharedDatabase;
use http::Request;
use http_body_util::BodyExt;
use layout_database::{LAYOUT_ID, set_up_layout, set_up_layout_with_facts};
use open_database::open_database;
use serde_json::{Value, json};
use tower::ServiceExt;

type TestResult<T = ()> = Result<T, Box<dyn Error + Send + Sync>>;

const NEW_CAR: &str = "3m2vhd6pcfs2e";
const OTHER_CAR: &str = "3m2vhd6pcfs2f";
const PERSON: &str = "3m2vhb7w5jq2e";
const FIRST: &str = "3mbq2x5kz7c2a";
const SECOND: &str = "3mbq2x5kz7c2b";

// The label code is the last four digits of a road number such as `100-0042`.
fn settings() -> LayoutSettings {
    LayoutSettings {
        label_codes: LabelCodes::AfterRoadNumber(NonZeroU8::MIN.saturating_add(3)),
        copy_form: CopyForm::Plain,
        places: BTreeMap::new(),
    }
}

fn request(id: &str, changes: &Value) -> Value {
    json!({ "id": id, "layout": LAYOUT_ID, "changes": changes })
}

fn bad_request(answer: &Answer) -> bool {
    matches!(answer, Answer::Refused(Refusal::BadRequest { .. }))
}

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
        Self::with_settings(data_folder, Some(settings()))
    }

    fn with_settings(data_folder: &Path, settings: Option<LayoutSettings>) -> TestResult<Self> {
        let (saver, database) = open_database(data_folder)?;
        let (inventory, ask_for_list) =
            inventory_and_list(data_folder, settings, database.clone())?;
        Ok(Self {
            saver,
            inventory,
            database,
            ask_for_list,
        })
    }

    fn send(&self, request: &Value) -> TestResult<Answer> {
        let sender = RequestSender::Person(PERSON.parse()?);
        Ok(self.inventory.carry_out(request, sender))
    }

    fn change_count(&self) -> TestResult<usize> {
        Ok(self.changes()?.len())
    }

    fn changes(&self) -> TestResult<Vec<SavedChange>> {
        let waiting = self
            .database
            .with(|open| open.read(LayoutDatabase::waiting_changes));
        let waiting = waiting.ok_or("the layout is not open")??;
        Ok(waiting.into_iter().map(|waiting| waiting.change).collect())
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

fn inventory_and_list(
    data_folder: &Path,
    settings: Option<LayoutSettings>,
    database: SharedDatabase,
) -> TestResult<(Inventory, AskForList)> {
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
    let folders = DatabaseFolders {
        data_folder: data_folder.to_owned(),
        access: LayoutAccess::new(data_folder.join("layout"), vec![]),
    };
    let ids = new_id_maker()?;
    let inventory = Inventory::new(settings, limits, folders, database, list, ids);
    Ok((inventory, ask_for_list))
}

async fn list(ask_for_list: &AskForList) -> TestResult<ItemList> {
    Ok(serde_json::from_slice(&ask_for_list().await?)?)
}

// Returns the key and the road number of each car in the list.
async fn listed(ask_for_list: &AskForList) -> TestResult<Vec<(String, String)>> {
    let items = list(ask_for_list).await?.items;
    let items = items.ok_or("the server has no list")?;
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

#[tokio::test]
async fn the_list_has_the_ids_that_a_request_needs() -> TestResult {
    let folder = tempfile::tempdir()?;
    let mut added = new_car()?;
    added.record = OTHER_CAR.parse()?;
    layout(folder.path(), vec![added])?;
    let server = Server::start(folder.path())?;
    let problems = server.inventory.replace(Some(cars(&["100"])), vec![]);
    assert_eq!(problems, Vec::<String>::new());

    let list = list(&server.ask_for_list).await?;
    assert_eq!(list.layout, Some(LAYOUT_ID.parse()?));
    let saved = server.car_ids()?;
    let items = list.items.ok_or("the server has no list")?;
    let ids: Vec<_> = items.iter().map(|item| item.id).collect();
    let expected = [saved.keys().next().copied(), Some(OTHER_CAR.parse()?)];
    assert_eq!(ids, expected);
    server.saver.finish()?;
    Ok(())
}

fn place(key: &str, name: &str, inside: Option<&str>) -> Place {
    Place {
        key: key.to_owned(),
        name: name.to_owned(),
        inside: inside.map(str::to_owned),
        track_type: None,
    }
}

// Somebody renames Drawer 1 and removes Drawer 2 in the other program.
#[tokio::test]
async fn a_place_keeps_its_id_after_a_new_name_and_a_restart() -> TestResult {
    let folder = tempfile::tempdir()?;
    layout(folder.path(), vec![])?;
    let mut settings = settings();
    let storage = PlaceSettings {
        role: Some(Role::Storage),
        ..PlaceSettings::default()
    };
    settings.places.insert("4".to_owned(), storage);
    let server = Server::with_settings(folder.path(), Some(settings.clone()))?;
    let mut records = cars(&["100"]);
    records.places = vec![
        place("4", "Cabinet", None),
        place("4s1", "Drawer 1", Some("4")),
        place("4s2", "Drawer 2", Some("4")),
        place("5", "Barstow", None),
        // In a damaged file, two places can have the same key.
        place("5", "Winslow", None),
    ];
    server.inventory.replace(Some(records.clone()), vec![]);
    let first = list(&server.ask_for_list).await?.places;
    assert_eq!(first[4].id, None);
    let ids: BTreeSet<_> = first.iter().filter_map(|place| place.id).collect();
    assert_eq!(ids.len(), 4);
    let roles: Vec<_> = first.iter().map(|place| place.role).collect();
    let storage = Some(Role::Storage);
    assert_eq!(roles, [storage, storage, storage, None, None]);
    assert_eq!(first[1].inside.as_deref(), Some("4"));
    server.saver.finish()?;

    let server = Server::with_settings(folder.path(), Some(settings))?;
    records.places = vec![
        place("4", "Cabinet", None),
        place("4s1", "Top drawer", Some("4")),
    ];
    server.inventory.replace(Some(records), vec![]);
    let second = list(&server.ask_for_list).await?.places;
    assert_eq!(second.len(), 2);
    assert_eq!(second[1].name, "Top drawer");
    let old: Vec<_> = first.iter().take(2).map(|place| place.id).collect();
    let new: Vec<_> = second.iter().map(|place| place.id).collect();
    assert_eq!(new, old);

    let gone = server.facts("equipment/is_gone")?;
    let gone: Vec<_> = gone.into_keys().map(Some).collect();
    assert_eq!(gone, [first[2].id, first[3].id]);
    server.saver.finish()?;
    Ok(())
}

// The roster is on a drive that is not connected.
#[tokio::test]
async fn a_new_place_gets_an_id_without_the_dcc_records() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &["100"])?;
    let cars_before = server.car_ids()?;
    let mut records = cars(&["200"]);
    records.places = vec![place("4", "Cabinet", None)];
    records.dcc = None;

    for _ in 0..2 {
        server.inventory.replace(Some(records.clone()), vec![]);
        let places = list(&server.ask_for_list).await?.places;
        let saved = server.facts("equipment/place_key")?;
        let saved: Vec<_> = saved.into_keys().map(Some).collect();
        assert_eq!(saved, [places[0].id]);
    }

    assert_eq!(server.car_ids()?, cars_before);
    assert_eq!(server.facts("equipment/is_gone")?, BTreeMap::new());
    server.saver.finish()?;
    Ok(())
}

// A person puts the car on the repair track of the yard. Then somebody moves
// the car from the yard to the cabinet in the other program.
#[tokio::test]
async fn a_later_move_in_the_other_program_is_in_the_list() -> TestResult {
    let folder = tempfile::tempdir()?;
    layout(folder.path(), vec![])?;
    let mut settings = settings();

    for (key, role) in [("5", Role::Layout), ("5s1", Role::Fault)] {
        let role = PlaceSettings {
            role: Some(role),
            ..PlaceSettings::default()
        };
        settings.places.insert(key.to_owned(), role);
    }

    let server = Server::with_settings(folder.path(), Some(settings))?;
    let mut records = cars(&["100"]);
    records.places = vec![
        place("4", "Cabinet", None),
        place("5", "Barstow", None),
        place("5s1", "Repair", Some("5")),
    ];
    records.cars[0].place = Some("5".to_owned());
    server.inventory.replace(Some(records.clone()), vec![]);
    let first = list(&server.ask_for_list).await?;
    let change = json!({
        "type": "equipment/change_item",
        "record": first.items.ok_or("no list")?[0].id,
        "was": { "shop_track": null },
        "now": { "shop_track": first.places[2].id },
    });
    let answer = server.send(&request(FIRST, &json!([change])))?;
    assert!(matches!(answer, Answer::Saved(_)), "{answer:?}");
    let [_, yard, repair] = &first.places[..] else {
        return Err("a place is missing".into());
    };
    let saved = &server.changes()?[0];
    let was = json!({ "place": yard.id, "shop_track": null });
    let now = json!({ "place": yard.id, "shop_track": repair.id });
    assert_eq!((&saved.was, &saved.now), (&Some(was), &Some(now)));

    records.cars[0].place = Some("4".to_owned());
    server.inventory.replace(Some(records), vec![]);
    let items = list(&server.ask_for_list).await?.items;
    let items = items.ok_or("no list")?;
    let found = items[0].place.as_ref().ok_or("no place")?;
    assert_eq!(found.place.name, "Cabinet");
    server.saver.finish()?;
    Ok(())
}

fn new_code(record: &str, was: &str, now: &str) -> TestResult<SavedChange> {
    Ok(SavedChange {
        type_name: "equipment/change_item".to_owned(),
        record: record.parse()?,
        was: Some(json!({ "label_code": was })),
        now: Some(json!({ "label_code": now })),
        is_waiting: true,
    })
}

// Car 200 has the code 0051 in its comment. The files no longer have the car
// with the saved code 0052. That car had the codes 0053, 0054, and 0090 before.
// One of them may still be on a printed label. While one computer replaced 0053
// with 0054, another computer replaced 0053 with 0090.
#[tokio::test]
async fn the_next_code_is_on_no_other_car() -> TestResult {
    let folder = tempfile::tempdir()?;
    let changes = vec![
        new_code(NEW_CAR, "0053", "0054")?,
        new_code(NEW_CAR, "0053", "0090")?,
        new_code(NEW_CAR, "0090", "0052")?,
    ];
    layout(folder.path(), changes)?;
    let server = Server::start(folder.path())?;
    let mut records = cars(&["100-0050", "200"]);
    "0051".clone_into(&mut records.cars[1].details.common.comment);
    server.inventory.replace(Some(records.clone()), vec![]);
    let next = list(&server.ask_for_list).await?.next_code;
    assert_eq!(next.as_deref(), Some("0055"));

    // A DCC record that nobody can read may have the code 0055.
    records.dcc = None;
    let problems = server.inventory.replace(Some(records), vec![]);
    assert_eq!(problems.len(), 1);
    assert_eq!(list(&server.ask_for_list).await?.next_code, None);
    server.saver.finish()?;
    Ok(())
}

// Dispatch-R gave the car a code, and the change waits. Then somebody wrote
// another code on the car in the other program.
#[tokio::test]
async fn a_code_in_the_files_is_not_offered_if_a_saved_code_hides_it() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &["200-0042"])?;
    let id = *server.car_ids()?.keys().next().ok_or("no car")?;
    let change = json!({
        "type": "equipment/change_item",
        "record": id,
        "was": { "label_code": "0042" },
        "now": { "label_code": "0043" },
    });
    let answer = server.send(&request(FIRST, &json!([change])))?;
    assert!(matches!(answer, Answer::Saved(_)), "{answer:?}");

    let mut records = cars(&["200-0044"]);
    "PHW200-0042".clone_into(&mut records.cars[0].key);
    server.inventory.replace(Some(records), vec![]);
    let list = list(&server.ask_for_list).await?;
    let items = list.items.ok_or("the server has no list")?;
    assert_eq!(items[0].label_code.as_deref(), Some("0043"));
    assert_eq!(list.next_code.as_deref(), Some("0045"));
    server.saver.finish()?;
    Ok(())
}

// A saved change may have a code that is not in the layout's files.
#[tokio::test]
async fn no_code_is_offered_if_a_database_exists_and_is_closed() -> TestResult {
    let folder = tempfile::tempdir()?;
    fs::create_dir(folder.path().join("layout"))?;
    fs::write(folder.path().join("layout/cars.xml"), "")?;
    let closed = SharedDatabase::default();
    let (inventory, ask_for_list) = inventory_and_list(folder.path(), Some(settings()), closed)?;
    inventory.replace(Some(cars(&["100-0050"])), vec![]);
    let next = list(&ask_for_list).await?.next_code;
    assert_eq!(next.as_deref(), Some("0051"));

    set_up_layout(folder.path(), vec![]).map_err(|error| error.to_string())?;
    inventory.replace(Some(cars(&["100-0050"])), vec![]);
    assert_eq!(list(&ask_for_list).await?.next_code, None);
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
#[tokio::test]
async fn a_repeated_roster_entry_keeps_its_id() -> TestResult {
    let entry = DccRecord {
        key: "Old 10".to_owned(),
        common: CommonDetails::default(),
    };
    let mut only_entries = cars(&[]);
    only_entries.dcc = Some(vec![entry.clone(), entry]);
    let mut linked = only_entries.clone();
    linked.locomotives = cars(&["10"]).cars;
    linked.locomotives[0].dcc_key = Some("Old 10".to_owned());

    let cases = [(only_entries, [true, false]), (linked, [true, true])];

    for (records, expected) in cases {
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
        let items = list(&server.ask_for_list).await?.items;
        let items = items.ok_or("the server has no list")?;
        let has_id: Vec<_> = items.iter().map(|item| item.id.is_some()).collect();
        assert_eq!(has_id, expected);
        assert_ne!(items[0].id, items[1].id);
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
    let expected = "cannot read the saved cars or give IDs to new cars and places: ";
    assert!(problems[0].starts_with(expected));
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
    let folder = tempfile::tempdir()?;
    let (inventory, ask_for_list) =
        inventory_and_list(folder.path(), None, SharedDatabase::default())?;
    let problems = inventory.replace(Some(cars(&["100"])), vec![]);
    assert_eq!(problems, Vec::<String>::new());
    let list = list(&ask_for_list).await?;
    assert_eq!(list.items.map(|items| items.len()), Some(1));
    Ok(())
}

// A drive that is not connected closes the database.
#[tokio::test]
async fn the_list_keeps_a_saved_car_while_the_database_is_closed() -> TestResult {
    let folder = tempfile::tempdir()?;
    layout(folder.path(), vec![new_car()?])?;
    let server = Server::start(folder.path())?;
    let records = cars(&["100-0050"]);
    server.inventory.replace(Some(records.clone()), vec![]);
    let next = list(&server.ask_for_list).await?.next_code;
    assert_eq!(next.as_deref(), Some("0051"));
    server.saver.finish()?;
    assert!(server.database.with(|_| ()).is_none());

    server.inventory.replace(Some(records), vec![]);
    let expected = [pair("PHW100-0050", "100-0050"), pair(NEW_CAR, "300")];
    assert_eq!(listed(&server.ask_for_list).await?, expected);
    // Another install may use the layout now and give a car the code 0051.
    assert_eq!(list(&server.ask_for_list).await?.next_code, None);
    Ok(())
}

#[tokio::test]
async fn a_car_that_a_person_adds_is_still_there_after_a_restart() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &["100"])?;
    let now = json!({ "road_name": "ATSF", "road_number": "300", "label_code": "0042" });
    let answer = server.send(&request(FIRST, &json!([add(NEW_CAR, &now)])))?;
    let Answer::Saved(saved) = answer else {
        return Err(format!("{answer:?}").into());
    };
    assert_eq!(
        saved,
        BTreeMap::from([(NEW_CAR.parse()?, serde_json::from_value(now)?)])
    );
    let expected = [pair("PHW100", "100"), pair(NEW_CAR, "300-0042")];
    // The list has the car before the server reads the files again.
    assert_eq!(listed(&server.ask_for_list).await?, expected);
    let Server { saver, .. } = server;
    saver.finish()?;

    let server = Server::start(folder.path())?;
    server.inventory.replace(Some(cars(&["100"])), vec![]);
    assert_eq!(listed(&server.ask_for_list).await?, expected);
    server.saver.finish()?;
    Ok(())
}

#[tokio::test]
async fn a_change_saves_only_the_fields_that_differ() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &["100"])?;
    let ids = server.car_ids()?;
    let car = ids.keys().next().ok_or("the car has no ID")?.to_string();
    let was = json!({ "road_number": "100", "owner": "" });
    let now = json!({ "road_number": "101", "owner": "" });
    let sent = request(FIRST, &json!([change(&car, &was, &now)]));
    assert!(matches!(server.send(&sent)?, Answer::Saved(_)));
    assert_eq!(listed(&server.ask_for_list).await?, [pair("PHW100", "101")]);

    let first = FIRST.parse()?;
    let changes = server
        .database
        .with(|open| open.read(|database| database.changes_of(first)));
    let changes = changes.ok_or("the layout is not open")??;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].was, Some(json!({ "road_number": "100" })));
    assert_eq!(changes[0].now, Some(json!({ "road_number": "101" })));
    assert!(changes[0].is_waiting);

    // The second change takes back the first change.
    let (red, none) = (json!({ "color": "Red" }), json!({ "color": "" }));
    let changes = json!([change(&car, &none, &red), change(&car, &red, &none)]);
    assert_eq!(server.send(&request(SECOND, &changes))?, Answer::Done);
    assert_eq!(server.change_count()?, 1);
    server.saver.finish()?;
    Ok(())
}

// The sender got no answer the first time.
#[test]
fn a_request_that_is_sent_again_is_done_once() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &[])?;
    let sent = request(FIRST, &json!([add(NEW_CAR, &json!({ "color": "Red" }))]));
    assert!(matches!(server.send(&sent)?, Answer::Saved(_)));
    assert_eq!(server.send(&sent)?, Answer::Done);
    let other = request(FIRST, &json!([add(NEW_CAR, &json!({ "color": "Blue" }))]));
    assert_eq!(
        server.send(&other)?,
        Answer::Refused(Refusal::RequestIdInUse)
    );
    // The layout already has this car.
    let same = request(SECOND, &json!([add(NEW_CAR, &json!({ "color": "Red" }))]));
    assert_eq!(server.send(&same)?, Answer::Done);
    assert_eq!(server.change_count()?, 1);
    server.saver.finish()?;
    Ok(())
}

#[test]
fn a_request_with_a_problem_changes_nothing() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &["100-0042"])?;
    let red = json!({ "color": "Red" });
    let blue = json!({ "color": "Blue" });
    let first = request(FIRST, &json!([add(NEW_CAR, &red)]));
    assert!(matches!(server.send(&first)?, Answer::Saved(_)));

    let late = change(NEW_CAR, &json!({ "color": "" }), &blue);
    let good = add(OTHER_CAR, &red);
    let answer = server.send(&request(SECOND, &json!([good, late])))?;
    let Answer::Conflict(conflicts) = answer else {
        return Err(format!("{answer:?}").into());
    };
    let current = serde_json::from_value(red.clone())?;
    let conflict = ChangeProblem::Conflict { current };
    assert_eq!(conflicts, BTreeMap::from([(1, conflict)]));

    let missing = change(OTHER_CAR, &red, &blue);
    let answer = server.send(&request(SECOND, &json!([late, missing])))?;
    let Answer::Refused(Refusal::Changes { problems, .. }) = answer else {
        return Err(format!("{answer:?}").into());
    };
    assert_eq!(problems.len(), 2);
    assert_eq!(problems.get(&1), Some(&ChangeProblem::NoSuchItem));
    assert_eq!(server.change_count()?, 1);
    server.saver.finish()?;
    Ok(())
}

// PHW 201-0042 has no ID, because the DCC records were not read yet.
#[test]
fn a_code_of_a_car_without_an_id_is_in_use() -> TestResult {
    let folder = tempfile::tempdir()?;
    layout(folder.path(), vec![])?;
    let server = Server::start(folder.path())?;
    let mut records = cars(&["201-0042"]);
    records.dcc = None;
    server.inventory.replace(Some(records), vec![]);
    let now = json!({ "road_number": "300", "label_code": "0042" });
    let answer = server.send(&request(FIRST, &json!([add(NEW_CAR, &now)])))?;
    let Answer::Refused(Refusal::Changes { problems, keys }) = answer else {
        return Err(format!("{answer:?}").into());
    };
    let Some(ChangeProblem::CodeInUse { item }) = problems.get(&0) else {
        return Err(format!("{problems:?}").into());
    };
    // The answer names the car by its key, because the ID is not saved.
    let key = (RecordType::Car, "PHW201-0042".to_owned());
    assert_eq!(keys, BTreeMap::from([(*item, key)]));
    server.saver.finish()?;
    Ok(())
}

#[test]
fn a_request_with_a_mistake_is_refused() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &[])?;
    let changes = json!([add(NEW_CAR, &json!({ "color": "Red" }))]);
    assert_eq!(
        server.send(&json!({ "layout": LAYOUT_ID }))?,
        Answer::Unreadable
    );
    assert!(bad_request(&server.send(&request(FIRST, &json!([])))?));
    let mut misspelled = request(FIRST, &changes);
    misspelled["comment"] = json!("");
    assert!(bad_request(&server.send(&misspelled)?));
    let large = json!([add(
        NEW_CAR,
        &json!({ "length": 9_007_199_254_740_992_u64 })
    )]);
    assert!(bad_request(&server.send(&request(FIRST, &large))?));

    let mut other_layout = request(FIRST, &changes);
    other_layout["layout"] = json!(PERSON);
    assert_eq!(
        server.send(&other_layout)?,
        Answer::Refused(Refusal::OtherLayout)
    );
    assert_eq!(server.change_count()?, 0);
    server.saver.finish()?;
    Ok(())
}

#[test]
fn a_layout_that_is_not_ready_accepts_no_request() -> TestResult {
    let folder = tempfile::tempdir()?;
    layout(folder.path(), vec![])?;
    let sent = request(FIRST, &json!([add(NEW_CAR, &json!({ "color": "Red" }))]));
    let server = Server::with_settings(folder.path(), None)?;
    assert_eq!(server.send(&sent)?, Answer::Refused(Refusal::NoSettings));
    let Server { saver, .. } = server;
    saver.finish()?;

    let server = Server::start(folder.path())?;
    let closed = Answer::Refused(Refusal::LayoutNotOpen);
    // The server has not read the files yet.
    assert_eq!(server.send(&sent)?, closed);
    server.inventory.replace(Some(cars(&[])), vec![]);
    server.saver.finish()?;
    let sender = RequestSender::Person(PERSON.parse()?);
    assert_eq!(server.inventory.carry_out(&sent, sender), closed);
    Ok(())
}

// While the computer was asleep, another program took the data folder.
#[tokio::test]
async fn a_save_that_fails_changes_nothing() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &["100"])?;
    let file = folder.path().join("running.json");
    let mark = fs::read_to_string(&file)?;
    let owner = mark.get(10..26).ok_or("the mark is too short")?;
    fs::write(&file, mark.replace(owner, "1111111111111111"))?;

    let sent = request(FIRST, &json!([add(NEW_CAR, &json!({ "color": "Red" }))]));
    assert_eq!(server.send(&sent)?, Answer::NotSaved);
    assert_eq!(server.change_count()?, 0);
    assert_eq!(listed(&server.ask_for_list).await?, [pair("PHW100", "100")]);
    Ok(())
}

// Both cars are PHW 100. The second car gets a copy number.
#[tokio::test]
async fn a_copy_number_is_saved() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &[])?;
    let car = json!({ "road_name": "PHW", "road_number": "100" });
    let changes = json!([add(OTHER_CAR, &car), add(NEW_CAR, &car)]);
    let answer = server.send(&request(FIRST, &changes))?;
    let Answer::Saved(saved) = answer else {
        return Err(format!("{answer:?}").into());
    };
    let new_car = NEW_CAR.parse()?;
    let number = saved.get(&new_car).map(|car| car.road_number.as_str());
    assert_eq!(number, Some("100-2"));
    server.saver.finish()?;

    let server = Server::start(folder.path())?;
    server.inventory.replace(Some(cars(&[])), vec![]);
    let mut list = listed(&server.ask_for_list).await?;
    list.sort();
    assert_eq!(list, [pair(NEW_CAR, "100-2"), pair(OTHER_CAR, "100")]);
    server.saver.finish()?;
    Ok(())
}

// The request changes the first car and changes it back.
#[test]
fn the_answer_has_only_the_cars_that_changed() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &[])?;
    let red = json!({ "color": "Red" });
    let blue = json!({ "color": "Blue" });
    let changes = json!([add(NEW_CAR, &red), add(OTHER_CAR, &red)]);
    server.send(&request(FIRST, &changes))?;

    let changes = [
        change(NEW_CAR, &red, &blue),
        change(NEW_CAR, &blue, &red),
        change(OTHER_CAR, &red, &blue),
    ];
    let answer = server.send(&request(SECOND, &json!(changes)))?;
    let Answer::Saved(saved) = answer else {
        return Err(format!("{answer:?}").into());
    };
    let expected = (OTHER_CAR.parse()?, serde_json::from_value(blue)?);
    assert_eq!(saved, BTreeMap::from([expected]));
    server.saver.finish()?;
    Ok(())
}

#[test]
fn no_car_gets_a_label_code_before_the_dcc_records_are_read() -> TestResult {
    let folder = tempfile::tempdir()?;
    layout(folder.path(), vec![])?;
    let server = Server::start(folder.path())?;
    let mut records = cars(&[]);
    records.dcc = None;
    server.inventory.replace(Some(records), vec![]);
    let with_code = json!({ "road_number": "300", "label_code": "0042" });
    let without_code = json!({ "road_number": "301" });
    let changes = [add(OTHER_CAR, &without_code), add(NEW_CAR, &with_code)];
    let refusal = Refusal::CodesNotRead(BTreeSet::from([1]));
    let answer = server.send(&request(FIRST, &json!(changes)))?;
    assert_eq!(answer, Answer::Refused(refusal));
    assert_eq!(server.change_count()?, 0);

    let without_code = json!({ "road_number": "300" });
    let sent = request(FIRST, &json!([add(NEW_CAR, &without_code)]));
    assert!(matches!(server.send(&sent)?, Answer::Saved(_)));
    server.saver.finish()?;
    Ok(())
}

// The car got its label code while the DCC records could be read.
#[test]
fn a_car_with_a_label_code_can_change_without_the_dcc_records() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = open_layout(folder.path(), &[])?;
    let car = json!({ "road_number": "300", "label_code": "0042", "color": "Red" });
    server.send(&request(FIRST, &json!([add(NEW_CAR, &car)])))?;

    let mut records = cars(&[]);
    records.dcc = None;
    server.inventory.replace(Some(records), vec![]);
    let (red, blue) = (json!({ "color": "Red" }), json!({ "color": "Blue" }));
    let sent = request(SECOND, &json!([change(NEW_CAR, &red, &blue)]));
    assert!(matches!(server.send(&sent)?, Answer::Saved(_)));
    server.saver.finish()?;
    Ok(())
}
