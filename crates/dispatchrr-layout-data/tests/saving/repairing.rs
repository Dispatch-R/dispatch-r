//! Tests for saving the good rows of a damaged database.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;

use dispatchrr_layout_data::{LayoutDatabase, LostValue, OpenError};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use time::macros::utc_datetime;

use crate::made_up_request::{
    CAR, FIRST, LAYOUT, SECOND, TestResult, after_join, database, move_car,
};

const THIRD: &str = "3mbq2x5kz7c2c";

/// A database with three requests, and a good copy with only the first request.
/// Each request moves the car and gives it a note.
struct Damage {
    folder: TempDir,
    good_copy: Vec<u8>,
    database: Vec<u8>,
}

/// The facts about the car, and the requests that have a change.
type Contents = (BTreeMap<String, Value>, Vec<String>);

type Answer = Result<Vec<LostValue>, OpenError>;

fn contents(database: &LayoutDatabase) -> Result<Contents, Box<dyn Error>> {
    let changes = database.waiting_changes()?;
    let requests = changes.iter().map(|change| change.request.to_string());
    Ok((database.facts(CAR.parse()?)?, requests.collect()))
}

impl Damage {
    fn new() -> Result<Self, Box<dyn Error>> {
        let folder = tempdir()?;
        let mut original = database(&folder)?;
        let mut copies = Vec::new();

        for (id, place, mark) in [(FIRST, "yard", 1), (SECOND, "shop", 2), (THIRD, "mine", 3)] {
            let mut request = move_car(id, place, mark)?;
            let facts = request.facts.entry(CAR.parse()?).or_default();
            facts.insert(format!("note {mark}"), json!(format!("text {mark}")));
            original.save(&request)?;
            let file = folder.path().join(format!("copy-{mark}.sqlite3"));
            original.copy_into(&file, 0)?;
            copies.push(fs::read(file)?);
        }

        Ok(Self {
            folder,
            good_copy: copies.remove(0),
            database: copies.pop().ok_or("no copy was made")?,
        })
    }

    /// Changes one bit of the byte at `place`, and repairs the database.
    fn repair(&self, place: usize, bit: u32) -> Result<(LayoutDatabase, Answer), Box<dyn Error>> {
        let mut damaged = self.database.clone();
        let byte = damaged
            .get_mut(place)
            .ok_or("the place is not in the file")?;
        *byte ^= 1 << bit;
        self.repair_file(&damaged)
    }

    fn repair_file(&self, damaged: &[u8]) -> Result<(LayoutDatabase, Answer), Box<dyn Error>> {
        let folder = tempfile::tempdir_in(self.folder.path())?.keep();
        fs::write(folder.join("damaged.sqlite3"), damaged)?;
        fs::write(folder.join("good.sqlite3"), &self.good_copy)?;
        let mut good = LayoutDatabase::open(&folder.join("good.sqlite3"), LAYOUT.parse()?)?;
        let answer = good.repair(&folder.join("damaged.sqlite3"), &after_join(0)?);
        Ok((good, answer))
    }

    fn places(&self, text: &[u8]) -> Vec<usize> {
        find(&self.database, text)
    }
}

/// Returns each place in `contents` that has `text`.
fn find(contents: &[u8], text: &[u8]) -> Vec<usize> {
    let windows = contents.windows(text.len()).enumerate();
    let found = windows.filter(|(_, bytes)| *bytes == text);
    found.map(|(place, _)| place).collect()
}

fn lost_from_second_request(name: &str) -> LostValue {
    LostValue {
        saved_at: Some(utc_datetime!(2026-12-24 18:30)),
        record: CAR.to_owned(),
        name: name.to_owned(),
    }
}

// The file has each save mark in the table and in the index of the marks.
#[test]
fn damage_in_an_old_row_loses_nothing() -> TestResult {
    let damage = Damage::new()?;
    let old_places = [damage.places(b"\"yard\""), damage.places(&[1; 16])].concat();
    assert_eq!(old_places.len(), 3);

    for place in old_places {
        let (database, answer) = damage.repair(place, 0)?;
        assert_eq!(answer?, []);
        let (facts, requests) = contents(&database)?;
        assert_eq!(facts.len(), 4);
        assert_eq!(facts["place"], json!("mine"));
        assert_eq!(requests, [FIRST, SECOND, THIRD]);
        assert_eq!(database.clashes()?, []);
    }

    Ok(())
}

#[test]
fn damage_in_a_new_row_loses_only_that_row() -> TestResult {
    let damage = Damage::new()?;

    let places = damage.places(b"\"shop\"");
    assert_eq!(places.len(), 1);
    let (database, answer) = damage.repair(places[0], 0)?;
    assert_eq!(answer?, [lost_from_second_request("equipment/change_item")]);
    let (facts, requests) = contents(&database)?;
    assert_eq!(facts.len(), 4);
    assert_eq!(requests, [FIRST, THIRD]);

    let places = damage.places(b"\"text 2\"");
    assert_eq!(places.len(), 1);
    let (database, answer) = damage.repair(places[0], 0)?;
    assert_eq!(answer?, [lost_from_second_request("note 2")]);
    let (facts, requests) = contents(&database)?;
    assert!(!facts.contains_key("note 2") && facts.len() == 3);
    assert_eq!(requests, [FIRST, SECOND, THIRD]);
    Ok(())
}

// The last letters of the two IDs differ in one bit.
#[test]
fn a_new_value_is_listed_if_it_seems_to_come_from_an_old_request() -> TestResult {
    let damage = Damage::new()?;
    let row = format!("place\"mine\"{THIRD}");
    let places = damage.places(row.as_bytes());
    assert_eq!(places.len(), 1);
    assert!(FIRST.ends_with('a') && THIRD.ends_with('c'));

    let (database, answer) = damage.repair(places[0] + row.len() - 1, 1)?;

    let names: Vec<String> = answer?.into_iter().map(|value| value.name).collect();
    assert_eq!(names, ["place"]);
    assert_eq!(contents(&database)?.0["place"], json!("yard"));
    Ok(())
}

// A page of 4,096 bytes starts with its type, and its fifth byte has the number
// of rows (https://sqlite.org/fileformat.html#b_tree_pages). If that number is
// too low, a row is missing, and each other row still has the right checksum.
#[test]
fn a_missing_row_is_never_hidden() -> TestResult {
    let damage = Damage::new()?;
    let mut tried = 0;

    for page in (4096..damage.database.len()).step_by(4096) {
        let rows = damage.database[page + 4];

        if damage.database[page] == 10 && rows > 0 {
            let (_, answer) = damage.repair(page + 4, rows.trailing_zeros())?;
            assert!(matches!(answer, Err(OpenError::Damaged(_))), "{answer:?}");
            tried += 1;
        }
    }

    assert!(tried >= 3);
    Ok(())
}

// After a power failure, a disk can keep the older version of a page.
#[test]
fn an_older_page_without_the_newest_row_is_found() -> TestResult {
    let damage = Damage::new()?;
    let older = fs::read(damage.folder.path().join("copy-2.sqlite3"))?;
    assert_eq!(older.len(), damage.database.len());

    for text in ["equipment/change_item", "2026-12-24"] {
        let mut damaged = damage.database.clone();
        let mut pages = damaged.chunks_mut(4096).zip(older.chunks(4096));
        let (page, older_page) = pages
            .find(|(page, _)| page[0] == 10 && !find(page, text.as_bytes()).is_empty())
            .ok_or("no page has the text")?;
        page.copy_from_slice(older_page);

        let (database, answer) = damage.repair_file(&damaged)?;

        assert!(matches!(answer, Err(OpenError::Damaged(_))), "{answer:?}");
        assert_eq!(contents(&database)?.1, [FIRST]);
    }

    Ok(())
}

// Another install moved the car to the mine. No person has picked one of the
// two places yet.
#[test]
fn a_lost_value_of_a_clash_is_listed() -> TestResult {
    let folder = tempdir()?;
    let mut here = database(&folder)?;
    here.save(&move_car(FIRST, "yard", 1)?)?;
    let there = folder.path().join("there.sqlite3");
    here.copy_into(&there, 0)?;
    here.save(&move_car(SECOND, "shop", 2)?)?;
    let good_copy = folder.path().join("good.sqlite3");
    here.copy_into(&good_copy, 0)?;
    let mut other = LayoutDatabase::open(&there, LAYOUT.parse()?)?;
    other.save(&move_car(THIRD, "mine", 3)?)?;
    let copy = folder.path().join("copy.sqlite3");
    other.copy_into(&copy, 0)?;
    here.join(&copy, &after_join(0)?)?;
    let clashes = here.clashes()?;
    assert_eq!(clashes.len(), 1);

    let damaged = folder.path().join("damaged.sqlite3");
    here.copy_into(&damaged, 0)?;
    let mut contents = fs::read(&damaged)?;
    let lost_place = clashes[0].other.as_ref().ok_or("no value")?.to_string();

    let request = if lost_place == "\"shop\"" {
        SECOND
    } else {
        THIRD
    };

    // The database stores the columns of the primary key first.
    let row = [CAR, "place", request, &lost_place].concat();
    let start = contents
        .windows(row.len())
        .position(|bytes| bytes == row.as_bytes())
        .ok_or("the clash is not in the file")?;
    contents[start + row.len() - 2] ^= 1;
    fs::write(&damaged, contents)?;

    let mut good = LayoutDatabase::open(&good_copy, LAYOUT.parse()?)?;
    let lost = good.repair(&damaged, &after_join(1)?)?;

    let names: Vec<&str> = lost.iter().map(|value| value.name.as_str()).collect();
    assert_eq!(names, ["place"]);
    assert_eq!(good.clashes()?, []);
    Ok(())
}

/// The damage can change the name of one lost value. One name may differ.
fn check_each_missing_value_is_listed(
    whole: &Contents,
    after: &Contents,
    lost: &[LostValue],
    place: usize,
) {
    let mut names: Vec<&str> = lost.iter().map(|value| value.name.as_str()).collect();
    let facts = whole.0.iter();
    let facts = facts.filter(|(name, value)| after.0.get(*name) != Some(value));
    let requests = whole.1.iter().filter(|id| !after.1.contains(id));
    let missing = facts
        .map(|(name, _)| name.as_str())
        .chain(requests.map(|_| "equipment/change_item"));
    let mut without_name = 0;

    for name in missing {
        match names.iter().position(|listed| *listed == name) {
            Some(found) => _ = names.remove(found),
            None => without_name += 1,
        }
    }

    assert!(
        without_name <= 1.min(names.len()),
        "place {place}: {lost:?}"
    );
}

// The step of 13 keeps the test short. With a step of 1, the test takes about
// 20 seconds.
#[test]
fn a_repair_never_keeps_a_wrong_value_or_hides_a_loss() -> TestResult {
    let damage = Damage::new()?;
    let file = damage.folder.path().join("copy-3.sqlite3");
    let whole = contents(&LayoutDatabase::open(&file, LAYOUT.parse()?)?)?;
    let file = damage.folder.path().join("copy-1.sqlite3");
    let before = contents(&LayoutDatabase::open(&file, LAYOUT.parse()?)?)?;
    let used = (0..damage.database.len()).filter(|place| damage.database[*place] != 0);
    let mut repaired = 0;

    for place in used.step_by(13) {
        let (database, answer) = damage.repair(place, u32::try_from(place % 8)?)?;
        let after = contents(&database)?;

        let Ok(lost) = answer else {
            assert_eq!(after, before, "place {place}");
            continue;
        };

        repaired += 1;
        check_each_missing_value_is_listed(&whole, &after, &lost, place);
        assert!(after.1.iter().all(|request| whole.1.contains(request)));

        for (name, value) in &after.0 {
            let is_right = whole.0.get(name) == Some(value) || before.0.get(name) == Some(value);
            assert!(is_right, "place {place}: {name} is {value}");
        }
    }

    assert!(repaired > 80, "{repaired}");
    Ok(())
}
