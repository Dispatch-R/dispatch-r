//! Compares the cars, locomotives, and DCC records on the layout with the
//! permanent IDs that Dispatch-R has saved. See section 5 of
//! `docs/architecture/0001-architecture-outline.md` and section 8 of
//! `docs/architecture/0005-inventory.md` for the rules.

use std::collections::{BTreeMap, BTreeSet};

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{ItemKeys, RecordKeys, RecordType};

/// The type of a record and its key in the layout's program.
pub type ItemKey = (RecordType, String);

/// The permanent ID of each car, locomotive, and DCC record. If an equipment
/// record is linked to a DCC record, both keys can lead to the same ID.
pub type ItemIds = BTreeMap<ItemKey, PermanentId>;

/// The function [`compare_items`] returns this type. It lists the items that
/// have no ID yet and the items that went missing. An item can have several
/// keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemDifferences {
    /// The saved IDs. If a known item has a new key, that key replaces the old
    /// key of the same type. If a known item lost one of its records and no new
    /// item appeared, the key of that record is removed.
    pub ids: ItemIds,
    /// These items are new on the layout. The caller can give IDs to them.
    pub new: Vec<Vec<ItemKey>>,
    /// A record of an item with an ID is missing from the layout. Each item in
    /// this list may be that item under a new road or number.
    //
    // TODO: Pair these items with the missing items. Dispatch-R can pair some
    // cars with a new label code by itself. See section 8 of record 0005 for
    // the rule. A person pairs every other item. Save which items wait. Items
    // that appear later then no longer wait too, and items that go missing
    // later are reported as gone. Until then, nobody can change these items in
    // Dispatch-R.
    pub unpaired: Vec<Vec<ItemKey>>,
    /// These items went missing, and no new item appeared. An item that appears
    /// later is new.
    pub gone: Vec<PermanentId>,
    /// These items were gone before and are on the layout again.
    pub back: Vec<PermanentId>,
}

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

// The first key is the result of `item_key`.
fn all_keys(keys: &ItemKeys) -> Vec<ItemKey> {
    let mut all = vec![item_key(keys)];

    if let ItemKeys::Car(RecordKeys::EquipmentAndDcc { dcc, .. })
    | ItemKeys::Locomotive(RecordKeys::EquipmentAndDcc { dcc, .. }) = keys
    {
        all.push((RecordType::Dcc, dcc.clone()));
    }

    all
}

/// Records that the keys of an item lead to `id`. If the linked DCC record
/// already has an ID of its own, the DCC record keeps that ID.
//
// TODO: If two items turn out to be one, join their histories under one ID.
// Until then, `compare_items` does not list the two IDs. The ID of a deleted
// equipment record can be reported as gone although the item is still there.
pub fn add_keys(ids: &mut ItemIds, keys: Vec<ItemKey>, id: PermanentId) {
    for (position, key) in keys.into_iter().enumerate() {
        if ids.get(&key) == Some(&id) {
            continue;
        }

        if position == 0 || !ids.contains_key(&key) {
            ids.retain(|(record_type, _), known| *known != id || *record_type != key.0);
            ids.insert(key, id);
        }
    }
}

/// Compares the items on the layout with the items that have an ID. `gone` has
/// the IDs that earlier comparisons reported as gone. If `dcc_was_read` is
/// false, an item with a DCC record is never reported as gone.
pub fn compare_items<'a>(
    items: impl Iterator<Item = &'a ItemKeys>,
    ids: &ItemIds,
    gone: &BTreeSet<PermanentId>,
    dcc_was_read: bool,
) -> ItemDifferences {
    let mut without_id: Vec<_> = items.map(all_keys).collect();
    let present: BTreeSet<_> = without_id.iter().flatten().cloned().collect();
    let mut found = BTreeMap::new();

    // This loop looks at the equipment records first. If the key of an
    // equipment record is new, the linked DCC record can still have the ID of
    // the item. No two items get the same ID.
    for is_dcc in [false, true] {
        without_id.retain(|keys| {
            let mut keys_of_type = keys
                .iter()
                .filter(|key| (key.0 == RecordType::Dcc) == is_dcc);
            let id = keys_of_type.next().and_then(|key| ids.get(key));
            let Some(id) = id.filter(|id| !found.contains_key(*id)) else {
                return true;
            };
            found.insert(*id, keys.clone());
            false
        });
    }

    // A record that has an ID went missing. If its item is still on the layout,
    // the item has no other record of the same type.
    let is_lost = |(key, id): &(&ItemKey, &PermanentId)| {
        let was_read = dcc_was_read || key.0 != RecordType::Dcc;
        let replaced = found
            .get(*id)
            .is_some_and(|keys: &Vec<ItemKey>| keys.iter().any(|other| other.0 == key.0));
        was_read && !replaced && !present.contains(*key) && !gone.contains(*id)
    };
    let (lost, kept): (BTreeMap<_, _>, BTreeMap<_, _>) = ids.iter().partition(is_lost);
    let kept: BTreeSet<_> = kept.into_values().collect();
    let back = found
        .keys()
        .copied()
        .filter(|id| gone.contains(id))
        .collect();
    let mut new_ids = ids.clone();
    // A DCC record can move from one item to another. The first item keeps its
    // ID, and the key of the record no longer leads to that ID.
    new_ids.retain(|key, id| {
        let keys = found.get(id);
        !present.contains(key) || keys.is_none_or(|keys| keys.contains(key))
    });

    for (id, keys) in found {
        add_keys(&mut new_ids, keys, id);
    }

    let (new, unpaired, gone) = if lost.is_empty() {
        (without_id, vec![], vec![])
    } else if without_id.is_empty() {
        // An item can lose one record and stay on the layout. If the old key
        // stayed in the list, every later item would wait.
        //
        // TODO: Remember which records of an item are gone, not only which
        // items are gone. Until then, an item can break the rule in section 5
        // of record 0001: a record that is made again under the same key gets
        // its old ID back. The item gets a new ID if its equipment record is
        // deleted in one read, its DCC record is deleted in a later read, and
        // the equipment record is made again.
        new_ids.retain(|key, id| !lost.contains_key(key) || !kept.contains(id));
        let missing: BTreeSet<_> = lost.into_values().filter(|id| !kept.contains(id)).collect();
        (vec![], vec![], missing.into_iter().copied().collect())
    } else {
        (vec![], without_id, vec![])
    };

    ItemDifferences {
        ids: new_ids,
        new,
        unpaired,
        gone,
        back,
    }
}
