//! Shows the saved changes of cars on top of the values from the layout's
//! files. See section 7 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules. The
//! home program is the railroad program that the layout's data is kept for.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU8;

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{
    CarChange, CarLimits, CarValues, CommonDetails, EquipmentRecord, InventoryItem, ItemEntry,
    LabelCodes, LayoutSettings, ModelDetails, PlaceLookup, RecordType,
};

use crate::apply_changes::with_changes;
use crate::item_ids::{ItemIds, item_key};
use crate::{InventoryRecords, ListedItem};

/// The layout with every saved change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedValues {
    /// The records for the list of cars and locomotives. If the home program
    /// does not have a car yet, the key of the car's record is the car's ID.
    pub records: InventoryRecords,
    /// The current values of each item that has an ID.
    pub items: BTreeMap<PermanentId, ListedItem>,
    /// If a car has saved changes but `records` does not have the car, its ID
    /// is in this list. For example, the car is no longer in the home program's
    /// files.
    pub not_shown: BTreeSet<PermanentId>,
}

impl InventoryRecords {
    /// Applies the saved changes, starting with the oldest. Each change holds
    /// the final values, such as a road number with its copy number. If the
    /// home program has a newer value, the result still has the saved value.
    pub fn with_saved_changes(
        mut self,
        changes: &[CarChange],
        ids: &ItemIds,
        settings: &LayoutSettings,
        limits: &dyn CarLimits,
    ) -> SavedValues {
        let mut items = self.listed_items(ids, settings);
        let mut old_values = BTreeMap::new();
        let mut not_shown = BTreeSet::new();

        for change in changes {
            // The home program already has the new car.
            if matches!(change, CarChange::Add { record, .. } if items.contains_key(record)) {
                continue;
            }

            match changed_item(&items, settings, change) {
                Some((id, item)) => {
                    let old = items.insert(id, item);
                    old_values
                        .entry(id)
                        .or_insert_with(|| old.map(|old| old.values));
                }
                None => {
                    not_shown.insert(change.record());
                }
            }
        }

        for record in &mut self.cars {
            let id = ids.get(&(RecordType::Car, record.key.clone()));

            if let Some(id) = id
                && let Some(Some(old)) = old_values.remove(id)
                && let Some(item) = items.get(id)
            {
                write_values(&mut record.details, &old, item, limits);
            }
        }

        let added = old_values.keys().filter_map(|id| {
            let item = items.get(id)?;
            Some(new_record(*id, item, limits))
        });
        self.cars.extend(added);

        SavedValues {
            records: self,
            items,
            not_shown,
        }
    }

    // The result leaves out each item without an ID.
    fn listed_items(
        &self,
        ids: &ItemIds,
        settings: &LayoutSettings,
    ) -> BTreeMap<PermanentId, ListedItem> {
        let places = PlaceLookup::new(&self.places);
        let equipment = self.cars.iter().chain(&self.locomotives);
        // `items` lists the cars first, then the locomotives, and then the DCC
        // records. The places have to be in the same order. A DCC record has no
        // place.
        let places_of_items = equipment.map(|record| record.place.as_deref());
        let places_of_items = places_of_items.chain(std::iter::repeat(None));
        let items = self.clone().items(Some(settings));

        items
            .into_iter()
            .zip(places_of_items)
            .filter_map(|(item, place)| {
                let key = item_key(&item.keys);
                let id = ids.get(&key)?;
                let entry = ItemEntry {
                    place,
                    road_number: &item.details.common.full_road_number,
                    comment: &item.details.common.comment,
                };
                let of_place = settings.read_item(&entry, &places).label_codes;
                Some((*id, listed_item(key.0, item, of_place)))
            })
            .collect()
    }
}

// Returns `None` if the change does not fit the layout.
//
// TODO: If the home program changed the same value after the change was saved,
// show both versions. A person then picks one of them.
fn changed_item(
    items: &BTreeMap<PermanentId, ListedItem>,
    settings: &LayoutSettings,
    change: &CarChange,
) -> Option<(PermanentId, ListedItem)> {
    let item = match change {
        CarChange::Add { now, .. } => ListedItem::new_car((**now).clone(), settings),
        CarChange::Change { record, now, .. } => {
            let item = items.get(record)?;
            let item = (item.item_type == RecordType::Car).then_some(item)?;
            let values = with_changes(&item.values, now).ok()?;
            ListedItem {
                values,
                ..item.clone()
            }
            .with_place_for_code()
        }
    };

    Some((change.record(), item))
}

fn listed_item(item_type: RecordType, item: InventoryItem, of_place: LabelCodes) -> ListedItem {
    let ModelDetails {
        common,
        type_name,
        color,
        length,
        weight,
        built,
        ..
    } = item.details;
    let label_code = item.label_code.unwrap_or_default();
    let has_code_after_number = item.road_number.code.is_some();
    let digits = u8::try_from(label_code.len()).ok().and_then(NonZeroU8::new);
    let rest_of_comment = common.comment.strip_prefix(&label_code);

    // A car keeps its code when it moves to a place with a different setting.
    // The code can also come from the DCC record. If a person then changes the
    // car, the code goes where the place keeps its codes.
    //
    // TODO: Let a person remove a code that comes from the DCC record.
    let (label_codes, comment) = match (digits, rest_of_comment) {
        (Some(digits), _) if has_code_after_number => {
            (LabelCodes::AfterRoadNumber(digits), common.comment)
        }
        (Some(digits), Some(rest)) => {
            let rest = rest.trim_start().to_owned();
            (LabelCodes::InComment(digits), rest)
        }
        _ => (of_place, common.comment),
    };

    let road_number = if has_code_after_number {
        item.road_number.base
    } else {
        common.full_road_number
    };

    ListedItem {
        item_type,
        label_codes,
        item_number: item.road_number.item_number.unwrap_or_default(),
        values: CarValues {
            road_name: common.road_name,
            road_number,
            label_code,
            type_name,
            length,
            color,
            weight,
            built,
            owner: common.owner,
            comment,
        },
    }
}

fn new_record(id: PermanentId, item: &ListedItem, limits: &dyn CarLimits) -> EquipmentRecord {
    let mut details = ModelDetails::default();
    write_values(&mut details, &CarValues::default(), item, limits);
    EquipmentRecord {
        key: id.to_string(),
        details,
        dcc_key: None,
        place: None,
    }
}

fn write_values(
    details: &mut ModelDetails,
    old: &CarValues,
    item: &ListedItem,
    limits: &dyn CarLimits,
) {
    let values = item.values.clone();

    // The home program's comment can have extra spaces around the car's label
    // code. If nobody changed the comment or the code, the comment stays as it
    // is.
    if (&old.comment, &old.label_code) != (&values.comment, &values.label_code) {
        details.common.comment = item.full_comment();
    }

    if old.type_name != values.type_name {
        details.common_type = limits.common_type(&values.type_name);
    }

    details.common = CommonDetails {
        road_name: values.road_name,
        full_road_number: item.full_road_number(),
        owner: values.owner,
        ..details.common.clone()
    };
    details.type_name = values.type_name;
    details.color = values.color;
    details.length = values.length;
    details.weight = values.weight;
    details.built = values.built;
}
