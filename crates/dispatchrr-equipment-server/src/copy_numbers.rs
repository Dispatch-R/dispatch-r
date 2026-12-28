//! Gives a car a copy number if another item has the same road and number. See
//! section 4 of `docs/architecture/0005-inventory.md` for the rules.

use std::collections::BTreeMap;

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{CopyForm, RecordType, RoadNumber, RoadNumberSettings};

use crate::ListedItem;
use crate::check_codes::joined_name;

/// If another item has the car's new road and number, with or without a copy
/// number, the car gets the lowest free copy number from 2 up. If the car's
/// number already ends in a label code or a copy number, nothing changes.
//
// TODO: Save which copy numbers Dispatch-R chose. INV-44 keeps those copies
// pointed out until a person marks them.
//
// TODO: Offer to give an item with the plain number the copy number 1. INV-14
// lets Dispatch-R change that number only if the person agrees.
pub(crate) fn with_copy_number(
    items: &BTreeMap<PermanentId, ListedItem>,
    copy_form: CopyForm,
    id: PermanentId,
    car: ListedItem,
) -> ListedItem {
    let number = car.full_road_number();
    let others = || {
        let others = items.iter().filter(|(other, _)| **other != id);
        others.map(|(_, item)| item)
    };
    let is_same_road = |other: &ListedItem| {
        other.item_type != RecordType::Dcc && other.values.road_name == car.values.road_name
    };

    // The other item can have a label code after its copy number. For example,
    // `3150-2-0042` uses the copy number 2.
    let is_used = |copy: &ListedItem| {
        others().any(|other| {
            joined_name(other) == joined_name(copy)
                || (is_same_road(other) && other.values.road_number == copy.values.road_number)
        })
    };
    let is_copy = |other: &ListedItem| {
        let other = read_number(&other.values.road_number, copy_form);
        other.copy_number.is_some() && other.base == number
    };

    let name = joined_name(&car);
    let is_new_name = items.get(&id).and_then(joined_name) != name;
    let has_twin = others()
        .any(|other| is_same_road(other) && (other.full_road_number() == number || is_copy(other)));

    // The end of the full road number can be a label code, or a copy number
    // that a person typed.
    let has_ending =
        number != car.values.road_number || read_number(&number, copy_form).copy_number.is_some();

    if name.is_none() || !is_new_name || !has_twin || has_ending {
        return car;
    }

    // Each other item uses at most one copy number of this road number. At
    // least one of the numbers that the search tries is free.
    let copies = (2_u32..).take(items.len() + 1).map(|copy| {
        let mut car = car.clone();
        car.values.road_number = match copy_form {
            CopyForm::Plain => format!("{number}-{copy}"),
            CopyForm::Parentheses => format!("{number}-({copy})"),
        };
        car
    });
    let mut free = copies.filter(|copy| !is_used(copy));
    free.next().unwrap_or(car)
}

/// Finds out whether a change only takes the copy number off a car's road
/// number, such as the `-2` in `3150-2`.
pub(crate) fn loses_copy_number(
    before: Option<&ListedItem>,
    after: &ListedItem,
    copy_form: CopyForm,
) -> bool {
    before.is_some_and(|before| {
        let old = read_number(&before.values.road_number, copy_form);
        old.copy_number.is_some()
            && old.base == after.full_road_number()
            && before.values.road_name == after.values.road_name
    })
}

// Both callers look for label codes themselves.
fn read_number(number: &str, copy_form: CopyForm) -> RoadNumber {
    let settings = RoadNumberSettings {
        code_digits: None,
        copy_form,
    };
    RoadNumber::read(number, settings)
}
