//! Checks the label code and the road number of a car. See INV-6 to INV-14 in
//! `docs/requirements/inventory.md` and sections 1 and 4 of
//! `docs/architecture/0005-inventory.md` for the rules.

use std::collections::BTreeMap;

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{
    ChangeProblem, ItemEntry, LabelCodes, LayoutSettings, RecordType, code_in_comment,
};

use crate::ListedItem;

/// Checks only the values that differ from `before`. The layout's program can
/// already have two items with the same label code.
pub(crate) fn check_codes(
    items: &BTreeMap<PermanentId, ListedItem>,
    settings: &LayoutSettings,
    id: PermanentId,
    before: Option<&ListedItem>,
    after: &ListedItem,
) -> Result<(), ChangeProblem> {
    let find_other = |is_match: &dyn Fn(&ListedItem) -> bool| {
        let mut others = items.iter().filter(|(other, _)| **other != id);
        others.find(|(_, item)| is_match(item)).map(|(id, _)| *id)
    };

    check_new_label_code(settings, before, after)?;

    let code = &after.values.label_code;
    let is_new_code = before.is_none_or(|before| before.values.label_code != *code);
    let has_code = |other: &ListedItem| {
        other.values.label_code == *code || has_second_code(other, settings, code)
    };

    if is_new_code
        && !code.is_empty()
        && let Some(item) = find_other(&has_code)
    {
        return Err(ChangeProblem::CodeInUse { item });
    }

    let name = joined_name(after);
    let has_name = |other: &ListedItem| name.is_some() && joined_name(other) == name;

    if before.and_then(joined_name) != name
        && let Some(item) = find_other(&has_name)
    {
        return Err(ChangeProblem::RoadNumberInUse { item });
    }

    Ok(())
}

// If a car has the road number `12345-0042` and the comment `0043 red`, the
// list shows only one of the two codes. Another car must not get the code that
// the list leaves out.
fn has_second_code(item: &ListedItem, settings: &LayoutSettings, code: &str) -> bool {
    let values = &item.values;

    if !values.road_number.contains(code) && !values.comment.contains(code) {
        return false;
    }

    let entry = ItemEntry {
        place: None,
        road_number: &item.full_road_number(),
        comment: &item.full_comment(),
    };
    settings.finds_code(&entry, code)
}

/// If the change gives the car a new road number, label code, or comment,
/// checks the label code that Dispatch-R reads for the car.
pub(crate) fn check_new_label_code(
    settings: &LayoutSettings,
    before: Option<&ListedItem>,
    after: &ListedItem,
) -> Result<(), ChangeProblem> {
    if before.map(code_fields) == Some(code_fields(after)) {
        return Ok(());
    }

    check_label_code(after, settings)
}

// The fields that decide which label code Dispatch-R reads for a car.
fn code_fields(item: &ListedItem) -> [&str; 3] {
    let values = &item.values;
    [&values.road_number, &values.label_code, &values.comment]
}

// Joins an item's road and full road number into one name. INV-14 describes a
// program that finds an item by this name. The program keeps only one item of
// each name. The program skips an item without a road number. Dispatch-R uses
// the same rule for every layout.
pub(crate) fn joined_name(item: &ListedItem) -> Option<String> {
    let number = item.full_road_number();
    let is_listed = item.item_type != RecordType::Dcc && !number.is_empty();
    is_listed.then(|| format!("{}{number}", item.values.road_name))
}

fn check_label_code(car: &ListedItem, settings: &LayoutSettings) -> Result<(), ChangeProblem> {
    let code = &car.values.label_code;

    match car.label_codes {
        _ if code.is_empty() => {}
        LabelCodes::Unused => return Err(ChangeProblem::LabelCodesNotUsed),
        LabelCodes::AfterRoadNumber(digits) | LabelCodes::InComment(digits) => {
            if code_in_comment(code, digits) != Some(code) {
                return Err(ChangeProblem::BadLabelCode { digits });
            }
        }
    }

    // Dispatch-R tries every setting on the layout when it lists the cars. In a
    // road number such as `12-0043`, one of them could find the wrong code.
    let comment = car.full_comment();
    let entry = ItemEntry {
        place: None,
        road_number: &car.full_road_number(),
        comment: comment.trim_start(),
    };
    let (number, read_code) = settings.read_code(&entry, car.label_codes);
    let has_same_item =
        code.is_empty() || number.item_number.unwrap_or_default() == car.item_number;
    let finds_other_code = settings.finds_other_code(&entry, code);

    if read_code.unwrap_or_default() != *code || !has_same_item || finds_other_code {
        return Err(ChangeProblem::ReadsAsLabelCode);
    }

    Ok(())
}
