//! Applies the changes in a request to a layout's cars. See sections 2 to 4 of
//! `docs/architecture/0012-the-public-interface.md` and section 4 of
//! `docs/architecture/0005-inventory.md` for the rules.

use std::collections::BTreeMap;
use std::num::NonZeroU8;

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{
    CarChange, CarLimits, CarValues, ChangeProblem, LabelCodes, RecordType,
};
use serde_json::{Map, Value};

use crate::check_codes::{check_codes, check_new_label_code};
use crate::copy_numbers::{loses_copy_number, with_copy_number};
use crate::layout_places::LayoutPlaces;

/// A car or locomotive on the layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedItem {
    /// A car, a locomotive, or a DCC record without an equipment record.
    pub item_type: RecordType,
    /// The values of the item. A locomotive never has a `weight`.
    pub values: CarValues,
    /// The setting that finds this item's label code. If the item has no code,
    /// pass the setting of its place.
    pub label_codes: LabelCodes,
    /// The item's number in a set, such as the last `1` in `12345-0042-1`.
    pub item_number: String,
}

impl ListedItem {
    pub(crate) fn new_car(values: CarValues, label_codes: LabelCodes) -> Self {
        Self {
            item_type: RecordType::Car,
            values,
            label_codes,
            item_number: String::new(),
        }
    }

    // If the layout does not use label codes any more, a saved code stays in
    // the comment. A person can then still find the car by its code.
    pub(crate) fn with_place_for_code(mut self) -> Self {
        let digits = u8::try_from(self.values.label_code.len()).ok();

        if let (LabelCodes::Unused, Some(digits)) =
            (self.label_codes, digits.and_then(NonZeroU8::new))
        {
            self.label_codes = LabelCodes::InComment(digits);
        }

        self
    }

    /// The road number as the layout's program has it, such as `12345-0042-1`.
    pub fn full_road_number(&self) -> String {
        let (number, code) = (&self.values.road_number, &self.values.label_code);
        let is_after_number = matches!(self.label_codes, LabelCodes::AfterRoadNumber(_));

        match self.item_number.as_str() {
            _ if code.is_empty() || !is_after_number => number.clone(),
            "" => format!("{number}-{code}"),
            item_number => format!("{number}-{code}-{item_number}"),
        }
    }

    /// Returns the text for the comment field of the layout's program. If the
    /// layout keeps label codes in the comment and the item has a code, the
    /// text starts with the code, such as `0042 Runs well`.
    pub fn full_comment(&self) -> String {
        let (code, comment) = (&self.values.label_code, &self.values.comment);

        match self.label_codes {
            LabelCodes::InComment(_) => format!("{code} {comment}").trim().to_owned(),
            _ => comment.clone(),
        }
    }
}

/// The result of applying a request to a layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangesResult {
    /// Holds the new values of each item that the request changes.
    Changed(BTreeMap<PermanentId, ListedItem>),
    /// The layout is already as the request asks.
    Unchanged,
    /// None of the changes can be made. The map holds each problem under the
    /// position of its change in the request. The first position is 0.
    Problems(BTreeMap<usize, ChangeProblem>),
}

/// Works out what the changes of a request do to the items on a layout. The
/// changes are applied in order.
pub fn apply_changes(
    items: &BTreeMap<PermanentId, ListedItem>,
    places: &LayoutPlaces<'_>,
    limits: &dyn CarLimits,
    changes: &[CarChange],
) -> ChangesResult {
    let mut items = items.clone();
    let mut new_items = BTreeMap::new();
    let mut problems = BTreeMap::new();

    for (position, change) in changes.iter().enumerate() {
        match apply_change(&items, places, limits, change) {
            Ok(Some((id, item))) => {
                items.insert(id, item.clone());
                new_items.insert(id, item);
            }
            Ok(None) => {}
            Err(problem) => {
                problems.insert(position, problem);
            }
        }
    }

    if !problems.is_empty() {
        ChangesResult::Problems(problems)
    } else if new_items.is_empty() {
        ChangesResult::Unchanged
    } else {
        ChangesResult::Changed(new_items)
    }
}

// If the item already has the values in the change, returns `None`.
fn apply_change(
    items: &BTreeMap<PermanentId, ListedItem>,
    places: &LayoutPlaces<'_>,
    limits: &dyn CarLimits,
    change: &CarChange,
) -> Result<Option<(PermanentId, ListedItem)>, ChangeProblem> {
    let settings = places.settings;

    let (record, before, mut after) = match change {
        CarChange::Add { record, now } => {
            let car = ListedItem::new_car((**now).clone(), settings.label_codes);
            (record, items.get(record), car)
        }
        CarChange::Change { record, was, now } => {
            let item = items.get(record).ok_or(ChangeProblem::NoSuchItem)?;
            let values = new_values(item, was, now)?;
            (
                record,
                Some(item),
                ListedItem {
                    values,
                    ..item.clone()
                },
            )
        }
    };

    let names_place = match change {
        CarChange::Add { now, .. } => now.place.is_some(),
        CarChange::Change { now, .. } => now.contains_key("place"),
    };

    places.check_move(before, &mut after, names_place)?;

    // If a person types a label code as part of the road number, the change is
    // refused. An example is the `4207` in `3150-4207`. If the layout writes
    // copy numbers in parentheses, `check_codes` would not find the code in
    // `3150-4207-(2)`. The code is checked here, before the copy number is
    // added.
    check_new_label_code(settings, before, &after)?;

    // A person can take the `-2` off `3150-2`. If another item has `3150`,
    // `check_codes` refuses the change. A new copy number would not be what the
    // person asked for.
    let is_change = matches!(change, CarChange::Change { .. });

    let after = if is_change && loses_copy_number(before, &after, settings.copy_form) {
        after
    } else {
        with_copy_number(items, settings.copy_form, *record, after)
    };

    match (before, change) {
        (Some(before), _) if *before == after => return Ok(None),
        (Some(_), CarChange::Add { .. }) => return Err(ChangeProblem::IdInUse),
        _ => {}
    }

    check_codes(items, settings, *record, before, &after)?;
    check_new_values(limits, before, &after)?;
    Ok(Some((*record, after)))
}

// A car can keep an old value that the layout's program refuses. Otherwise, a
// person could not change anything else about the car.
fn check_new_values(
    limits: &dyn CarLimits,
    before: Option<&ListedItem>,
    after: &ListedItem,
) -> Result<(), ChangeProblem> {
    let refused = limits.refused_fields(&after.values, &after.full_road_number());

    if refused.is_empty() {
        return Ok(());
    }

    let old = before.map(all_values).transpose()?.unwrap_or_default();
    let new = all_values(after)?;
    let fields: Vec<_> = refused
        .into_iter()
        .filter(|field| old.get(*field) != new.get(*field))
        .map(str::to_owned)
        .collect();

    if fields.is_empty() {
        Ok(())
    } else {
        Err(ChangeProblem::RefusedValues { fields })
    }
}

// Lists the values under the names of their fields. `road_number` holds the
// full road number, because a new label code can change that number.
fn all_values(item: &ListedItem) -> Result<Map<String, Value>, ChangeProblem> {
    let mut values = fields(&item.values).map_err(|error| bad_values(&error))?;
    values.insert("road_number".into(), item.full_road_number().into());
    Ok(values)
}

// If the car already has every new value, the old values are not compared.
fn new_values(
    item: &ListedItem,
    was: &Map<String, Value>,
    now: &Map<String, Value>,
) -> Result<CarValues, ChangeProblem> {
    if item.item_type != RecordType::Car {
        return Err(ChangeProblem::NotACar);
    }

    let current = &item.values;
    let old = with_changes(current, was).map_err(|error| bad_values(&error))?;
    let new = with_changes(current, now).map_err(|error| bad_values(&error))?;

    if new == *current {
        return Ok(new);
    }

    // A move also depends on the shop track that the car is on.
    let shop_track = now.contains_key("place").then(|| "shop_track".to_owned());

    if let Some(field) = now
        .keys()
        .chain(&shop_track)
        .find(|field| !was.contains_key(*field))
    {
        let message = format!("`was` has no old value for `{field}`");
        return Err(ChangeProblem::BadValues { message });
    }

    if old != *current {
        let current = Box::new(current.clone());
        return Err(ChangeProblem::Conflict { current });
    }

    Ok(new)
}

pub(crate) fn with_changes(
    values: &CarValues,
    changes: &Map<String, Value>,
) -> serde_json::Result<CarValues> {
    let mut fields = fields(values)?;
    fields.extend(changes.clone());
    serde_json::from_value(Value::Object(fields))
}

/// Returns the name and the value of each field.
///
/// # Errors
///
/// Returns an error if the values cannot be turned into JSON.
pub fn fields(values: &CarValues) -> serde_json::Result<Map<String, Value>> {
    serde_json::from_value(serde_json::to_value(values)?)
}

fn bad_values(error: &serde_json::Error) -> ChangeProblem {
    let message = error.to_string();
    ChangeProblem::BadValues { message }
}
