//! Names a car, a locomotive, or a DCC record by the key from the layout's
//! program. See section 8 of `docs/architecture/0005-inventory.md` for the
//! rules.

use std::collections::BTreeMap;

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{ItemKeys, RecordKeys, RecordType};

/// The type of a record and its key in the layout's program.
pub type ItemKey = (RecordType, String);

/// The permanent ID of each car, locomotive, and DCC record.
pub type ItemIds = BTreeMap<ItemKey, PermanentId>;

/// Returns the key of the record that the item's values come from.
pub fn item_key(keys: &ItemKeys) -> ItemKey {
    match keys {
        ItemKeys::Car(RecordKeys::Dcc(key)) | ItemKeys::Locomotive(RecordKeys::Dcc(key)) => {
            (RecordType::Dcc, key.clone())
        }
        ItemKeys::Car(
            RecordKeys::Equipment(key) | RecordKeys::EquipmentAndDcc { equipment: key, .. },
        ) => (RecordType::Car, key.clone()),
        ItemKeys::Locomotive(
            RecordKeys::Equipment(key) | RecordKeys::EquipmentAndDcc { equipment: key, .. },
        ) => (RecordType::Locomotive, key.clone()),
    }
}
