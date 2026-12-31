//! Reads a request to add or change cars, and gives the answer to the request.
//! See sections 2 to 4 of `docs/architecture/0012-the-public-interface.md` for
//! the rules.

use std::collections::{BTreeMap, BTreeSet};

use dispatchrr_core::{PermanentId, RequestError, RequestStamp};
use dispatchrr_equipment::{CarChange, CarValues, ChangeProblem};
use dispatchrr_equipment_server::{ItemKey, ListedItem, fields};
use dispatchrr_layout_data::SavedChange;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// The answer to a request.
//
// TODO: The answer `Conflict` has the current values of a car. Some people may
// not see those values. Check the sender's permission, and leave out the values
// that the sender may not see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The changes are on disk. Holds the new values of each changed car. Every
    /// changed value waits for the home program's files, because Dispatch-R
    /// does not write those files yet.
    Saved(BTreeMap<PermanentId, CarValues>),
    /// The layout already has every new value in the request. The server may
    /// have carried out the same request before.
    Done,
    /// Some old values in the request are out of date. The map has an entry for
    /// each problem. The key is the number of the change in the request. The
    /// first change has the number 0.
    Conflict(BTreeMap<usize, ChangeProblem>),
    /// The request cannot be carried out.
    Refused(Refusal),
    /// The server could not save the changes. The layout has none of them.
    NotSaved,
    /// The request has no readable ID. The public interface has no name for
    /// this answer.
    Unreadable,
}

/// The reason that a request is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The layout's database is closed, or its files have not been read yet.
    LayoutNotOpen,
    /// The request is for another layout.
    OtherLayout,
    /// Nobody has confirmed the layout's settings yet.
    NoSettings,
    /// A saved request from another sender or with other contents has this ID.
    RequestIdInUse,
    /// The request has a mistake in it, such as a field with a wrong name.
    BadRequest {
        /// Explains the mistake to the author of the sending program.
        message: String,
    },
    /// Has the numbers of the changes to each car that gets a new label code.
    /// The DCC records were not read, and one may already have the code. The
    /// first change in the request has the number 0.
    CodesNotRead(BTreeSet<usize>),
    /// The request has a change that cannot be made.
    Changes {
        /// Has an entry for each problem. The key is the number of the change
        /// in the request. The first change has the number 0.
        problems: BTreeMap<usize, ChangeProblem>,
        /// A problem can name another item that has no saved ID yet. The ID in
        /// the problem is then temporary, and this map has the item's key in
        /// the layout's program.
        keys: BTreeMap<PermanentId, ItemKey>,
    },
}

/// A request that can be compared with the layout.
#[derive(Debug)]
pub(crate) struct CarRequest {
    pub stamp: RequestStamp,
    pub layout: PermanentId,
    pub changes: Vec<CarChange>,
}

// TODO: Read the fields `by`, `made_by`, and `agreed`. Now the server refuses a
// request that has one of these fields.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    #[serde(rename = "id")]
    _id: PermanentId,
    layout: PermanentId,
    changes: Vec<CarChange>,
}

impl CarRequest {
    // If the request has a mistake, the error is the answer for the sender.
    pub(crate) fn read(request: &Value) -> Result<Self, Answer> {
        let stamp = RequestStamp::of(request).map_err(|error| match error {
            RequestError::NoId => Answer::Unreadable,
            error => bad_request(error.to_string()),
        })?;
        let fields =
            Fields::deserialize(request).map_err(|error| bad_request(error.to_string()))?;

        if fields.changes.is_empty() {
            return Err(bad_request("the request has no changes".to_owned()));
        }

        Ok(Self {
            stamp,
            layout: fields.layout,
            changes: fields.changes,
        })
    }
}

fn bad_request(message: String) -> Answer {
    Answer::Refused(Refusal::BadRequest { message })
}

// `temporary` has the items whose IDs are not saved.
pub(crate) fn answer_to_problems(
    problems: BTreeMap<usize, ChangeProblem>,
    temporary: impl Iterator<Item = (ItemKey, PermanentId)>,
) -> Answer {
    let is_conflict = |problem: &ChangeProblem| matches!(problem, ChangeProblem::Conflict { .. });

    if problems.values().all(is_conflict) {
        return Answer::Conflict(problems);
    }

    let named: BTreeSet<_> = problems
        .values()
        .filter_map(|problem| match problem {
            ChangeProblem::CodeInUse { item } | ChangeProblem::RoadNumberInUse { item } => {
                Some(*item)
            }
            _ => None,
        })
        .collect();
    let keys = temporary
        .filter(|(_, id)| named.contains(id))
        .map(|(key, id)| (id, key))
        .collect();
    Answer::Refused(Refusal::Changes { problems, keys })
}

/// Returns the numbers of the changes to each car that gets a new label code.
/// The first change in the request has the number 0.
pub(crate) fn changes_with_new_codes(
    before: &BTreeMap<PermanentId, ListedItem>,
    after: &BTreeMap<PermanentId, ListedItem>,
    requested: &[CarChange],
) -> BTreeSet<usize> {
    let has_new_code = |id: &PermanentId| {
        let code = after.get(id).map(|new| &new.values.label_code);
        let old = before.get(id).map(|old| &old.values.label_code);
        code.is_some_and(|code| !code.is_empty()) && old != code
    };
    let changes = requested.iter().enumerate();
    changes
        .filter(|(_, change)| has_new_code(&change.record()))
        .map(|(number, _)| number)
        .collect()
}

/// Compares the cars before and after a request. Returns at most one change for
/// each car. The changes have the same order as the cars in the request. If the
/// server gives a car a copy number, the new values differ from the request.
pub(crate) fn saved_changes(
    before: &BTreeMap<PermanentId, ListedItem>,
    after: &BTreeMap<PermanentId, ListedItem>,
    requested: &[CarChange],
) -> serde_json::Result<Vec<SavedChange>> {
    let mut changes = Vec::new();
    let mut seen = BTreeSet::new();

    for record in requested.iter().map(CarChange::record) {
        let Some(item) = after.get(&record).filter(|_| seen.insert(record)) else {
            continue;
        };
        let new = json!(item.values);

        let Some(old) = before.get(&record) else {
            changes.push(saved_change("equipment/add_car", record, None, new));
            continue;
        };
        let (was, now) = changed_fields(&old.values, &item.values)?;

        if !now.is_empty() {
            let was = Some(Value::Object(was));
            let now = Value::Object(now);
            changes.push(saved_change("equipment/change_item", record, was, now));
        }
    }

    Ok(changes)
}

fn saved_change(name: &str, record: PermanentId, was: Option<Value>, now: Value) -> SavedChange {
    SavedChange {
        type_name: name.to_owned(),
        record,
        was,
        now: Some(now),
        is_waiting: true,
    }
}

type FieldValues = Map<String, Value>;

fn changed_fields(
    old: &CarValues,
    new: &CarValues,
) -> serde_json::Result<(FieldValues, FieldValues)> {
    let mut was = fields(old)?;
    let mut now = fields(new)?;
    let is_move = (old.place, old.shop_track) != (new.place, new.shop_track);
    // Both maps have the same names. A saved move always has the place and the
    // shop track, because the two values together show where the car was.
    now.retain(|name, value| {
        let is_position = name == "place" || name == "shop_track";
        (is_move && is_position) || was.get(name) != Some(value)
    });
    was.retain(|name, _| now.contains_key(name));
    Ok((was, now))
}
