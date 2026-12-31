//! The changes in this file add a car or change the values of a car. See
//! sections 2 to 4 of `docs/architecture/0012-the-public-interface.md` for the
//! rules.

use std::num::NonZeroU8;

use dispatchrr_core::PermanentId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The values of a car that a person can enter. If a text is empty, nothing is
/// recorded for that value.
// TODO: Share the road name, owner, and comment with `CommonDetails`, and the
// type, length, color, weight, and date with `ModelDetails`. A change to one of
// these fields then needs only one edit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CarValues {
    /// The road name, such as `ATSF`.
    pub road_name: String,
    /// The road number without the label code, such as `3150` or `3150-1`.
    pub road_number: String,
    /// The label code, such as `0042`.
    pub label_code: String,
    /// The type of car as the layout's program writes it, such as `HopCoal`.
    pub type_name: String,
    /// The length in scale feet or scale meters. The home program chooses the
    /// unit. 0 means unknown.
    pub length: u32,
    /// The color, such as Red.
    pub color: String,
    /// The weight of the model in ounces, such as `2.5`.
    pub weight: String,
    /// The date when the real car was built. The text is usually a year.
    pub built: String,
    /// The person who owns the car.
    pub owner: String,
    /// The comment without the label code.
    pub comment: String,
    /// The ID of the place where a person can find the car. If the car is on a
    /// shop track, this is the place around the track.
    pub place: Option<PermanentId>,
    /// The ID of the shop track that the car is on. The value is `None` if the
    /// car is not in the shop.
    pub shop_track: Option<PermanentId>,
}

/// One change in a request.
// TODO: Let a person add or change a locomotive, put a car in a set, and move
// or delete an item. An inventory needs these changes too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum CarChange {
    /// Adds a car.
    #[serde(rename = "equipment/add_car")]
    Add {
        /// The ID that the sender made for the new car.
        record: PermanentId,
        /// The values of the new car.
        now: Box<CarValues>,
    },
    /// Changes a car. The keys in `was` and `now` are fields of [`CarValues`].
    #[serde(rename = "equipment/change_item")]
    Change {
        /// The ID of the car.
        record: PermanentId,
        /// The old value of each field in `now`, as the sender saw it.
        was: Map<String, Value>,
        /// The new values.
        now: Map<String, Value>,
    },
}

impl CarChange {
    /// The ID of the car that the change adds or changes.
    pub fn record(&self) -> PermanentId {
        match self {
            Self::Add { record, .. } | Self::Change { record, .. } => *record,
        }
    }
}

/// The reason that a change cannot be made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum ChangeProblem {
    /// An old value in the change is out of date.
    Conflict {
        /// The values that the car has now.
        current: Box<CarValues>,
    },
    /// Another item has the ID of the new car.
    IdInUse,
    /// No item has the ID.
    NoSuchItem,
    /// The item is a locomotive.
    NotACar,
    /// The change names a field that a car does not have, a value has the wrong
    /// type, or `was` leaves out an old value that the change needs.
    BadValues {
        /// Explains the mistake to the author of the sending program.
        message: String,
    },
    /// The layout's program does not accept these values, or the car cannot go
    /// to the place.
    RefusedValues {
        /// The names of the fields in [`CarValues`].
        fields: Vec<String>,
    },
    /// Another item's road name and road number make the same word (INV-14).
    RoadNumberInUse {
        /// The other item.
        item: PermanentId,
    },
    /// Another item has the label code.
    CodeInUse {
        /// The other item.
        item: PermanentId,
    },
    /// The car has a label code, but its place does not use label codes.
    LabelCodesNotUsed,
    /// The label code does not have the number of digits that the layout uses.
    BadLabelCode {
        /// The number of digits in a label code.
        digits: NonZeroU8,
    },
    /// A part of the road number or comment would be read as a label code.
    ReadsAsLabelCode,
}
