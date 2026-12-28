//! Tests for joining the changes that two installs made to one layout.

use std::collections::BTreeMap;
use std::error::Error;
use std::path::PathBuf;

use dispatchrr_layout_data::{Clash, LayoutDatabase, OpenError, SaveMark, SavedRequest};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};

use crate::made_up_request::{
    CAR, FIRST, LAYOUT, SECOND, TestResult, after_join, database, move_car, place_of_car,
};

const THIRD: &str = "3mbq2x5kz7c2c";
const FOURTH: &str = "3mbq2x5kz7c2d";

/// A layout that is on two computers. The first request is in both databases.
struct TwoInstalls {
    folder: TempDir,
    here: LayoutDatabase,
    there: LayoutDatabase,
    copies: u8,
}

impl TwoInstalls {
    fn new() -> Result<Self, Box<dyn Error>> {
        let folder = tempdir()?;
        let mut here = database(&folder)?;
        here.save(&move_car(FIRST, "yard", 1)?)?;
        let there = folder.path().join("there.sqlite3");
        here.copy_into(&there, 0)?;
        let there = LayoutDatabase::open(&there, LAYOUT.parse()?)?;
        Ok(Self {
            folder,
            here,
            there,
            copies: 0,
        })
    }

    /// Moves the car to `shop` here and to `mine` there. Then joins the copy.
    fn with_a_clash() -> Result<Self, Box<dyn Error>> {
        let mut installs = Self::new()?;
        installs.here.save(&move_car(SECOND, "shop", 2)?)?;
        installs.there.save(&move_car(THIRD, "mine", 3)?)?;
        installs.join()?;
        Ok(installs)
    }

    /// Copies the database `there`, and joins the copy with `here`.
    fn join(&mut self) -> TestResult {
        let copy = self.next_file();
        self.there.copy_into(&copy, 0)?;
        self.here.join(&copy, &after_join(self.copies)?)?;
        Ok(())
    }

    /// Copies the database `here`, and joins the copy with `there`.
    fn join_the_other_way(&mut self) -> TestResult {
        let copy = self.next_file();
        self.here.copy_into(&copy, 0)?;
        self.there.join(&copy, &after_join(self.copies)?)?;
        Ok(())
    }

    fn next_file(&mut self) -> PathBuf {
        self.copies += 1;
        self.folder.path().join(format!("{}.sqlite3", self.copies))
    }
}

fn set_note(id: &str, note: Value, mark: u8) -> Result<SavedRequest, Box<dyn Error>> {
    let mut request = move_car(id, "yard", mark)?;
    let note = BTreeMap::from([("note".to_owned(), note)]);
    request.facts = BTreeMap::from([(CAR.parse()?, note)]);
    Ok(request)
}

fn note(database: &LayoutDatabase) -> Result<Option<Value>, Box<dyn Error>> {
    Ok(database.facts(CAR.parse()?)?.remove("note"))
}

fn clash(kept: &str, other: &str) -> Result<Clash, Box<dyn Error>> {
    Ok(Clash {
        record: CAR.parse()?,
        name: "place".to_owned(),
        kept: Some(json!(kept)),
        other: Some(json!(other)),
    })
}

fn waiting_requests(database: &LayoutDatabase) -> Result<Vec<String>, Box<dyn Error>> {
    let changes = database.waiting_changes()?;
    Ok(changes
        .iter()
        .map(|change| change.request.to_string())
        .collect())
}

#[test]
fn changes_to_different_facts_are_all_kept() -> TestResult {
    let mut installs = TwoInstalls::new()?;
    installs.here.save(&move_car(SECOND, "shop", 2)?)?;
    installs
        .there
        .save(&set_note(THIRD, json!("new wheels"), 3)?)?;

    installs.join()?;

    assert_eq!(place_of_car(&installs.here)?, Some(json!("shop")));
    assert_eq!(note(&installs.here)?, Some(json!("new wheels")));
    assert_eq!(installs.here.clashes()?, []);
    assert_eq!(waiting_requests(&installs.here)?, [FIRST, SECOND, THIRD]);
    Ok(())
}

#[test]
fn the_value_from_the_folder_stays_and_the_clash_is_listed() -> TestResult {
    let installs = TwoInstalls::with_a_clash()?;

    assert_eq!(place_of_car(&installs.here)?, Some(json!("mine")));
    assert_eq!(installs.here.clashes()?, [clash("mine", "shop")?]);
    Ok(())
}

#[test]
fn the_same_new_value_on_both_sides_is_no_clash() -> TestResult {
    let mut installs = TwoInstalls::new()?;
    installs.here.save(&move_car(SECOND, "shop", 2)?)?;
    installs.there.save(&move_car(THIRD, "shop", 3)?)?;

    installs.join()?;

    assert_eq!(place_of_car(&installs.here)?, Some(json!("shop")));
    assert_eq!(installs.here.clashes()?, []);
    Ok(())
}

#[test]
fn a_fact_that_the_other_install_removed_is_gone() -> TestResult {
    let mut installs = TwoInstalls::new()?;
    installs.here.save(&set_note(SECOND, json!("lent"), 2)?)?;
    installs.join_the_other_way()?;
    installs.there.save(&set_note(THIRD, Value::Null, 3)?)?;

    installs.join()?;

    assert_eq!(note(&installs.here)?, None);
    assert_eq!(installs.here.clashes()?, []);
    Ok(())
}

#[test]
fn a_clash_can_be_about_a_removed_fact() -> TestResult {
    let mut installs = TwoInstalls::new()?;
    installs.here.save(&set_note(SECOND, Value::Null, 2)?)?;
    installs.there.save(&set_note(THIRD, json!("lent"), 3)?)?;

    installs.join()?;

    let clash = Clash {
        record: CAR.parse()?,
        name: "note".to_owned(),
        kept: Some(json!("lent")),
        other: None,
    };
    assert_eq!(installs.here.clashes()?, [clash]);
    Ok(())
}

#[test]
fn a_clash_leaves_the_list_after_a_person_picks_a_value() -> TestResult {
    let mut installs = TwoInstalls::with_a_clash()?;

    installs.here.save(&move_car(FOURTH, "shop", 4)?)?;

    assert_eq!(place_of_car(&installs.here)?, Some(json!("shop")));
    assert_eq!(installs.here.clashes()?, []);
    Ok(())
}

// The other install has not seen the clash when it saves the car's new place.
#[test]
fn a_clash_stays_if_nobody_has_picked_a_value() -> TestResult {
    for new_place in ["dock", "mine"] {
        let mut installs = TwoInstalls::with_a_clash()?;
        installs.there.save(&move_car(FOURTH, new_place, 4)?)?;

        installs.join_the_other_way()?;
        installs.join()?;

        assert_eq!(installs.there.clashes()?, [clash(new_place, "shop")?]);
        assert_eq!(installs.here.clashes()?, [clash(new_place, "shop")?]);
    }

    Ok(())
}

#[test]
fn an_answer_from_one_install_reaches_the_other() -> TestResult {
    let mut installs = TwoInstalls::with_a_clash()?;
    installs.join_the_other_way()?;
    installs.there.save(&move_car(FOURTH, "dock", 4)?)?;

    installs.join()?;

    assert_eq!(place_of_car(&installs.here)?, Some(json!("dock")));
    assert_eq!(installs.here.clashes()?, []);
    Ok(())
}

// This test gives both requests the same save mark. SQLite refuses the request
// from the copy after the join has begun.
#[test]
fn a_join_that_fails_changes_nothing() -> TestResult {
    let mut installs = TwoInstalls::new()?;
    installs.here.save(&move_car(SECOND, "shop", 2)?)?;
    installs.there.save(&move_car(THIRD, "mine", 2)?)?;

    for _ in 0..2 {
        let copy = installs.next_file();
        installs.there.copy_into(&copy, 0)?;
        let answer = installs.here.join(&copy, &after_join(1)?);
        let Err(OpenError::Database(error)) = answer else {
            return Err("the join did not fail".into());
        };
        assert!(error.to_string().contains("save_mark"), "{error}");
    }

    assert_eq!(place_of_car(&installs.here)?, Some(json!("shop")));
    assert_eq!(waiting_requests(&installs.here)?, [FIRST, SECOND]);
    Ok(())
}

// The extra request reuses the save mark of the first request. SQLite then
// refuses the extra request, which is the last step of the join.
#[test]
fn a_join_without_a_new_save_mark_changes_nothing() -> TestResult {
    let mut installs = TwoInstalls::new()?;
    installs.here.save(&move_car(SECOND, "shop", 2)?)?;
    installs.there.save(&move_car(THIRD, "mine", 3)?)?;
    let copy = installs.next_file();
    installs.there.copy_into(&copy, 0)?;
    let mut extra = after_join(1)?;
    extra.save_mark = SaveMark([1; 16]);

    let answer = installs.here.join(&copy, &extra);

    assert!(matches!(answer, Err(OpenError::Database(_))), "{answer:?}");
    assert_eq!(place_of_car(&installs.here)?, Some(json!("shop")));
    assert_eq!(installs.here.save_mark()?, Some(SaveMark([2; 16])));
    Ok(())
}

#[test]
fn a_join_of_two_changed_databases_has_a_new_save_mark() -> TestResult {
    let installs = TwoInstalls::with_a_clash()?;
    let mark = after_join(installs.copies)?.save_mark;
    assert_eq!(installs.here.save_mark()?, Some(mark));
    Ok(())
}

#[test]
fn the_other_install_gets_the_clash_too() -> TestResult {
    let mut installs = TwoInstalls::with_a_clash()?;

    installs.join_the_other_way()?;

    assert_eq!(installs.there.clashes()?.len(), 1);
    assert_eq!(installs.there.clashes()?, installs.here.clashes()?);
    Ok(())
}

#[test]
fn joining_the_same_copy_again_changes_nothing() -> TestResult {
    let mut installs = TwoInstalls::with_a_clash()?;
    let clashes = installs.here.clashes()?;

    installs.join()?;

    assert_eq!(installs.here.clashes()?, clashes);
    assert_eq!(waiting_requests(&installs.here)?, [FIRST, SECOND, THIRD]);
    Ok(())
}

// The next copy needs a higher number than every copy from either install.
#[test]
fn the_next_copy_gets_a_higher_number_than_the_joined_copy() -> TestResult {
    let mut installs = TwoInstalls::new()?;
    let copy = installs.folder.path().join("copy.sqlite3");
    let number = installs.there.copy_into(&copy, 40)?;

    installs.here.join(&copy, &after_join(1)?)?;

    let next = installs.folder.path().join("next.sqlite3");
    assert_eq!(installs.here.copy_into(&next, 0)?, number + 1);
    Ok(())
}

#[test]
fn a_copy_of_another_layout_is_not_joined() -> TestResult {
    let folder = tempdir()?;
    let mut here = database(&folder)?;
    let other = folder.path().join("other.sqlite3");
    LayoutDatabase::create(&other, CAR.parse()?)?.close()?;
    let answer = here.join(&other, &after_join(1)?);
    assert!(
        matches!(answer, Err(OpenError::OtherLayout(_))),
        "{answer:?}"
    );
    here.save(&move_car(FIRST, "yard", 1)?)?;
    Ok(())
}
