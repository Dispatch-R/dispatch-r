//! Tests for undoing a saved change. The rules are in section 5 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` and in section 3 of
//! `docs/architecture/0012-the-public-interface.md`.

use dispatchrr_layout_data::{SavedChange, UndoValues};
use serde_json::{Value, json};
use tempfile::tempdir;

use crate::made_up_request::{CAR, FIRST, SECOND, TestResult, database, move_car};

fn change(
    was: Option<Value>,
    now: Option<Value>,
) -> Result<SavedChange, Box<dyn std::error::Error>> {
    Ok(SavedChange {
        type_name: "equipment/change_item".to_owned(),
        record: CAR.parse()?,
        was,
        now,
        is_waiting: false,
    })
}

#[test]
fn the_log_returns_the_changes_of_one_request_in_order() -> TestResult {
    let folder = tempdir()?;
    let mut database = database(&folder)?;
    let mut request = move_car(FIRST, "shelf 3", 1)?;
    request.changes.push(change(
        Some(json!({ "comment": null })),
        Some(json!({ "comment": "lent" })),
    )?);
    database.save(&request)?;
    database.save(&move_car(SECOND, "shelf 4", 2)?)?;

    assert_eq!(database.changes_of(FIRST.parse()?)?, request.changes);
    Ok(())
}

#[test]
fn a_request_that_was_never_saved_has_no_changes() -> TestResult {
    let folder = tempdir()?;
    let mut database = database(&folder)?;
    database.save(&move_car(FIRST, "shelf 3", 1)?)?;
    assert_eq!(database.changes_of(SECOND.parse()?)?, []);
    Ok(())
}

// The car must still be off the shop tracks. If the car is on a shop track,
// undoing the move is a conflict. The car then keeps its fault.
#[test]
fn undoing_a_move_brings_back_the_place_and_still_depends_on_the_shop_track() -> TestResult {
    let request = move_car(FIRST, "shelf 3", 1)?;
    let expected = UndoValues {
        was: json!({ "place": "shelf 3", "shop_track": null }),
        now: json!({ "place": "3m2vhcx4n7k2e", "shop_track": null }),
    };
    assert_eq!(request.changes[0].undo(), Some(expected));
    Ok(())
}

#[test]
fn undoing_a_move_to_a_shop_track_gives_the_place_too() -> TestResult {
    let was = json!({ "place": "shelf 3", "shop_track": null });
    let now = json!({ "shop_track": "broken coupler" });
    let expected = UndoValues {
        was: json!({ "place": "shelf 3", "shop_track": "broken coupler" }),
        now: was.clone(),
    };
    assert_eq!(change(Some(was), Some(now))?.undo(), Some(expected));
    Ok(())
}

#[test]
fn a_change_without_every_old_value_cannot_be_undone() -> TestResult {
    let place = json!({ "place": "shelf 3" });
    let both = json!({ "place": "shelf 4", "comment": "lent" });
    assert_eq!(change(Some(place), Some(both))?.undo(), None);
    Ok(())
}

#[test]
fn an_addition_and_a_deletion_have_no_values_to_swap() -> TestResult {
    let car = json!({ "road": "CN" });
    assert_eq!(change(None, Some(car.clone()))?.undo(), None);
    assert_eq!(change(Some(car), None)?.undo(), None);
    Ok(())
}
