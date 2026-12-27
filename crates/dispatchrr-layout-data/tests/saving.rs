//! See section 2 of `docs/architecture/0007-saving-changes-to-a-layout.md` for
//! the rules that these tests check. The IDs and the type of the change come
//! from the example in section 2 of
//! `docs/architecture/0012-the-public-interface.md`.

use std::collections::BTreeMap;
use std::error::Error;

use dispatchrr_core::{PermanentId, RequestStamp};
use dispatchrr_layout_data::{
    LayoutDatabase, RequestSender, RequestState, SaveError, SaveMark, SavedChange, SavedRequest,
};
use rusqlite::Connection;
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use time::macros::datetime;

type TestResult = Result<(), Box<dyn Error>>;

const LAYOUT: &str = "3lzy4tq2wsk2b";
const CAR: &str = "3m2vhd6pcfs2e";
const FIRST: &str = "3mbq2x5kz7c2a";
const SECOND: &str = "3mbq2x5kz7c2b";

fn database(folder: &TempDir) -> Result<LayoutDatabase, Box<dyn Error>> {
    let file = folder.path().join("layout.sqlite3");
    Ok(LayoutDatabase::create(&file, LAYOUT.parse()?)?)
}

fn person(id: &str) -> Result<RequestSender, Box<dyn Error>> {
    Ok(RequestSender::Person(id.parse()?))
}

fn stamp(id: &str, place: &str) -> Result<RequestStamp, Box<dyn Error>> {
    let request = json!({ "id": id, "changes": [{ "now": { "place": place } }] });
    Ok(RequestStamp::of(&request)?)
}

fn move_car(id: &str, place: &str, mark: u8) -> Result<SavedRequest, Box<dyn Error>> {
    let place_name = String::from("place");
    Ok(SavedRequest {
        stamp: stamp(id, place)?,
        sender: person("3m2vhb7w5jq2e")?,
        saved_at: datetime!(2026-12-24 12:30 -6),
        save_mark: SaveMark([mark; 16]),
        changes: vec![SavedChange {
            type_name: "equipment/change_item".to_owned(),
            record: CAR.parse()?,
            was: Some(json!({ "place": "3m2vhcx4n7k2e", "shop_track": null })),
            now: Some(json!({ "place": place })),
            is_waiting: true,
        }],
        facts: BTreeMap::from([(CAR.parse()?, BTreeMap::from([(place_name, json!(place))]))]),
    })
}

fn place_of_car(database: &LayoutDatabase) -> Result<Option<Value>, Box<dyn Error>> {
    Ok(database.facts(CAR.parse()?)?.remove("place"))
}

#[test]
fn a_saved_request_is_still_there_after_a_restart() -> TestResult {
    let folder = tempdir()?;
    let request = move_car(FIRST, "shelf 3", 1)?;
    let mut database = database(&folder)?;
    database.save(&request)?;
    database.close()?;

    let database = LayoutDatabase::open(&folder.path().join("layout.sqlite3"), LAYOUT.parse()?)?;
    assert_eq!(place_of_car(&database)?, Some(json!("shelf 3")));
    assert_eq!(database.save_mark()?, Some(SaveMark([1; 16])));
    let waiting = database.waiting_changes()?;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].request, FIRST.parse::<PermanentId>()?);
    assert_eq!(waiting[0].change, request.changes[0]);
    Ok(())
}

#[test]
fn the_time_of_a_save_is_kept_in_utc() -> TestResult {
    let folder = tempdir()?;
    let mut database = database(&folder)?;
    database.save(&move_car(FIRST, "shelf 3", 1)?)?;
    database.close()?;

    let reader = Connection::open(folder.path().join("layout.sqlite3"))?;
    let time: String = reader.query_row("SELECT saved_at FROM request", [], |row| row.get(0))?;
    assert!(time.starts_with("2026-12-24 18:30:00"), "{time}");
    Ok(())
}

#[test]
fn a_new_layout_has_no_save_mark_and_no_waiting_changes() -> TestResult {
    let folder = tempdir()?;
    let database = database(&folder)?;
    assert_eq!(database.save_mark()?, None);
    assert_eq!(database.waiting_changes()?.len(), 0);
    assert_eq!(place_of_car(&database)?, None);
    Ok(())
}

#[test]
fn a_request_that_is_sent_twice_is_saved_once() -> TestResult {
    let folder = tempdir()?;
    let mut database = database(&folder)?;
    database.save(&move_car(FIRST, "shelf 3", 1)?)?;
    database.save(&move_car(SECOND, "shelf 4", 2)?)?;

    let answer = database.save(&move_car(FIRST, "shelf 3", 3)?);
    assert!(matches!(answer, Err(SaveError::AlreadySaved)), "{answer:?}");
    assert_eq!(place_of_car(&database)?, Some(json!("shelf 4")));
    assert_eq!(database.save_mark()?, Some(SaveMark([2; 16])));
    assert_eq!(database.waiting_changes()?.len(), 2);
    Ok(())
}

// See section 1 of `docs/architecture/0001-architecture-outline.md`.
#[test]
fn a_repeat_has_the_same_id_the_same_sender_and_the_same_contents() -> TestResult {
    let folder = tempdir()?;
    let mut database = database(&folder)?;
    let (sender, other_sender) = (person("3m2vhb7w5jq2e")?, person("3m2vhb7w5jq2f")?);
    let sent = stamp(FIRST, "shelf 3")?;
    assert_eq!(database.state_of(&sent, sender)?, RequestState::New);

    database.save(&move_car(FIRST, "shelf 3", 1)?)?;
    assert_eq!(database.state_of(&sent, sender)?, RequestState::Repeat);
    assert_eq!(
        database.state_of(&sent, other_sender)?,
        RequestState::IdTaken
    );
    let other_contents = stamp(FIRST, "shelf 4")?;
    assert_eq!(
        database.state_of(&other_contents, sender)?,
        RequestState::IdTaken
    );
    let answer = database.save(&move_car(FIRST, "shelf 4", 2)?);
    assert!(matches!(answer, Err(SaveError::IdTaken)), "{answer:?}");
    assert_eq!(place_of_car(&database)?, Some(json!("shelf 3")));
    Ok(())
}

// Both requests have the same save mark. When SQLite refuses the second
// request, the facts of the second request are already in the transaction.
#[test]
fn a_request_that_fails_leaves_nothing_behind() -> TestResult {
    let folder = tempdir()?;
    let mut database = database(&folder)?;
    database.save(&move_car(FIRST, "shelf 3", 1)?)?;

    let error = database.save(&move_car(SECOND, "shelf 4", 1)?).unwrap_err();
    let cause = error.source().ok_or("the error has no cause")?.to_string();
    assert_eq!(cause, "UNIQUE constraint failed: request.save_mark");
    assert!(error.to_string().ends_with(&cause), "{error}");
    assert_eq!(place_of_car(&database)?, Some(json!("shelf 3")));
    assert_eq!(database.waiting_changes()?.len(), 1);
    let second = stamp(SECOND, "shelf 4")?;
    let state = database.state_of(&second, person("3m2vhb7w5jq2e")?)?;
    assert_eq!(state, RequestState::New);
    Ok(())
}

// A computer's clock can be set back.
#[test]
fn waiting_changes_are_listed_in_the_order_of_their_saves() -> TestResult {
    let folder = tempdir()?;
    let mut database = database(&folder)?;
    database.save(&move_car(SECOND, "shelf 3", 1)?)?;
    let mut later = move_car(FIRST, "shelf 4", 2)?;
    later.saved_at = datetime!(2020-01-01 00:00 UTC);
    let mut written = later.changes[0].clone();
    written.is_waiting = false;
    let mut last = later.changes[0].clone();
    last.type_name = "equipment/delete_item".to_owned();
    last.now = None;
    later.changes.extend([written, last]);
    database.save(&later)?;

    let waiting = database.waiting_changes()?;
    let places: Vec<_> = waiting
        .iter()
        .map(|it| (it.request.to_string(), it.position))
        .collect();
    let expected = [(SECOND, 0), (FIRST, 0), (FIRST, 2)].map(|(id, at)| (id.to_owned(), at));
    assert_eq!(places, expected);
    assert_eq!(waiting[2].change, later.changes[2]);
    assert_eq!(database.save_mark()?, Some(SaveMark([2; 16])));
    Ok(())
}

#[test]
fn a_fact_keeps_its_exact_value() -> TestResult {
    let folder = tempdir()?;
    let mut database = database(&folder)?;
    let facts = BTreeMap::from([
        ("length".to_owned(), json!(0.1 + 0.2)),
        ("size".to_owned(), json!({ "height": 0.1 + 0.2 })),
        ("largest".to_owned(), json!(u64::MAX)),
        ("digits".to_owned(), json!("0042")),
        ("stored".to_owned(), json!(true)),
    ]);
    let mut request = move_car(FIRST, "shelf 3", 1)?;
    request.facts = BTreeMap::from([(CAR.parse()?, facts.clone())]);
    database.save(&request)?;
    assert_eq!(database.facts(CAR.parse()?)?, facts);
    Ok(())
}

// In a request, `null` clears a value.
#[test]
fn a_fact_that_becomes_null_is_gone() -> TestResult {
    let folder = tempdir()?;
    let mut database = database(&folder)?;
    let mut first = move_car(FIRST, "shelf 3", 1)?;
    let facts = first.facts.entry(CAR.parse()?).or_default();
    facts.insert(
        "price".to_owned(),
        json!({ "amount": 1250, "currency": "USD" }),
    );
    database.save(&first)?;

    let mut second = move_car(SECOND, "shelf 3", 2)?;
    second.facts = BTreeMap::from([(
        CAR.parse()?,
        BTreeMap::from([("place".to_owned(), Value::Null)]),
    )]);
    database.save(&second)?;

    let left = BTreeMap::from([(
        "price".to_owned(),
        json!({ "amount": 1250, "currency": "USD" }),
    )]);
    assert_eq!(database.facts(CAR.parse()?)?, left);
    Ok(())
}
