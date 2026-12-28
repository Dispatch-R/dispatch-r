//! Applies the changes in a request to a layout's cars. See sections 2 to 4 of
//! `docs/architecture/0012-the-public-interface.md` and section 4 of
//! `docs/architecture/0005-inventory.md` for the rules.

use std::collections::BTreeMap;

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{CarChange, CarValues, ChangeProblem, LabelCodes, LayoutSettings};
use serde_json::{Map, Value};

use crate::check_codes::check_codes;

/// The type of a layout's item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemType {
    /// A car. A person can change its values.
    Car,
    /// A locomotive that has an equipment record.
    Locomotive,
    /// A locomotive that has only a DCC record. A car can share its number.
    DccOnly,
}

/// A car or locomotive on the layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedItem {
    /// Decides whether a person can change the item.
    pub item_type: ItemType,
    /// The values of the item. A locomotive never has a `weight`.
    pub values: CarValues,
    /// The setting that finds this item's label code. If the item has no code,
    /// pass the setting of its place.
    pub label_codes: LabelCodes,
    /// The item's number in a set, such as the last `1` in `12345-0042-1`.
    pub item_number: String,
}

impl ListedItem {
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
}

/// The result of applying a request to a layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangesResult {
    /// Holds the new values of each item that the request changes.
    Changed(BTreeMap<PermanentId, ListedItem>),
    /// The layout is already as the request asks.
    AlreadySo,
    /// None of the changes can be made. The map holds each problem under the
    /// position of its change in the request. The first position is 0.
    Problems(BTreeMap<usize, ChangeProblem>),
}

/// Works out what the changes of a request do to the items on a layout. The
/// changes are applied in order.
pub fn apply_changes(
    items: &BTreeMap<PermanentId, ListedItem>,
    settings: &LayoutSettings,
    changes: &[CarChange],
) -> ChangesResult {
    let mut items = items.clone();
    let mut new_items = BTreeMap::new();
    let mut problems = BTreeMap::new();

    for (position, change) in changes.iter().enumerate() {
        match apply_change(&items, settings, change) {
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
        ChangesResult::AlreadySo
    } else {
        ChangesResult::Changed(new_items)
    }
}

// If the item already has the values in the change, returns `None`.
fn apply_change(
    items: &BTreeMap<PermanentId, ListedItem>,
    settings: &LayoutSettings,
    change: &CarChange,
) -> Result<Option<(PermanentId, ListedItem)>, ChangeProblem> {
    let (record, before, after) = match change {
        CarChange::Add { record, now } => {
            let car = ListedItem {
                item_type: ItemType::Car,
                values: (**now).clone(),
                label_codes: settings.label_codes,
                item_number: String::new(),
            };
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

    match (before, change) {
        (Some(before), _) if *before == after => return Ok(None),
        (Some(_), CarChange::Add { .. }) => return Err(ChangeProblem::IdInUse),
        _ => {}
    }

    // TODO: Refuse a value that [JMRI](https://www.jmri.org/) cannot read, so
    // that nobody can save one. An example is a weight that is not a number.
    check_codes(items, settings, *record, before, &after)?;
    Ok(Some((*record, after)))
}

// If the car already has every new value, the old values can be out of date.
fn new_values(
    item: &ListedItem,
    was: &Map<String, Value>,
    now: &Map<String, Value>,
) -> Result<CarValues, ChangeProblem> {
    if item.item_type != ItemType::Car {
        return Err(ChangeProblem::NotACar);
    }

    let current = &item.values;
    let bad_values = |message| ChangeProblem::BadValues { message };
    let old = with_changes(current, was).map_err(|error| bad_values(error.to_string()))?;
    let new = with_changes(current, now).map_err(|error| bad_values(error.to_string()))?;

    if let Some(field) = now.keys().find(|field| !was.contains_key(*field)) {
        return Err(bad_values(format!("`was` has no old value for `{field}`")));
    }

    if new != *current && old != *current {
        let current = Box::new(current.clone());
        return Err(ChangeProblem::Conflict { current });
    }

    Ok(new)
}

fn with_changes(values: &CarValues, changes: &Map<String, Value>) -> serde_json::Result<CarValues> {
    let mut fields: Map<String, Value> = serde_json::from_value(serde_json::to_value(values)?)?;
    fields.extend(changes.clone());
    serde_json::from_value(Value::Object(fields))
}
