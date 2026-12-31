//! The server sends the browser the whole list of cars and locomotives. The
//! browser searches the list itself.

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{InventoryItem, Role};
use serde::{Deserialize, Serialize};

use crate::LayoutPart;

/// The server sends this list if a browser asks for `equipment/items`. If the
/// JSON has an unknown field, the browser ignores the field. A newer server can
/// add fields.
//
// TODO: Add the facts that are still missing here, such as the number of the
// newest event. Section 5 of `docs/architecture/0012-the-public-interface.md`
// lists what a program needs to change the layout or to follow its events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemList {
    /// This list has every car and locomotive of the layout. If the server has
    /// no copy of the places, the cars, or the locomotives, `items` is `None`.
    /// If the layout has no items, the list is empty.
    pub items: Option<Vec<InventoryItem>>,
    /// When the server last read the layout, it could not read these parts.
    pub unreadable: Vec<UnreadablePart>,
    /// The ID of the layout. A request to change the layout has to name this
    /// ID. If the layout has no database yet, there is no ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<PermanentId>,
    /// A new label can get this code, such as `0044`. The value is `None` if no
    /// higher code is possible or if the server has not yet read every record
    /// that can have a code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_code: Option<String>,
    /// Every place on the layout. A person can pick one of them for a car. If
    /// `items` is `None`, this list is empty too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<ListedPlace>,
}

/// A place on the layout, such as a town, a track, or a drawer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedPlace {
    /// The permanent ID of the place. A request that moves a car to this place
    /// has to name this ID. A new place can have no ID yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<PermanentId>,
    /// The key that the layout's program gives the place.
    pub key: String,
    /// The name that a person gave the place.
    pub name: String,
    /// The key of the place that contains this place. The value is `None` if no
    /// other place contains it.
    pub inside: Option<String>,
    /// The role of the place, such as storage. If a place has no role in the
    /// settings, it has the role of the next place around it that has one.
    pub role: Option<Role>,
}

/// The server could not read this part of the layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadablePart {
    /// The part is one type of record or the layout's folder.
    pub part: LayoutPart,
    /// The name of the file, such as `cars.txt`. If the file failed only once,
    /// the name is `None`. Another program may be saving the file. If the
    /// server cannot name the file, the name is also `None`.
    pub file: Option<String>,
    /// If this is true, the server has older records of this part. For the
    /// folder, this is true only if the server has an older list. If `items` is
    /// `None`, the answer leaves out the older records.
    pub has_older_copy: bool,
}
