//! Shows the saved changes of cars on top of the values from the layout's
//! files. See section 7 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules. The
//! home program is the railroad program that the layout's data is kept for.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU8;

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{
    CarChange, CarLimits, CarValues, CommonDetails, EquipmentRecord, InventoryItem, LabelCodes,
    LayoutSettings, ModelDetails, RecordType,
};

use crate::apply_changes::with_changes;
use crate::item_ids::{ItemIds, item_key};
use crate::layout_places::position;
use crate::{InventoryRecords, LayoutPlaces, ListedItem};

/// The layout with every saved change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedValues {
    /// The records for the list of cars and locomotives. If the home program
    /// does not have a car yet, the key of the car's record is the car's ID.
    pub records: InventoryRecords,
    /// The current values of each item that has an ID.
    pub items: BTreeMap<PermanentId, ListedItem>,
    /// The IDs of cars with a saved change that `records` does not show. For
    /// example, the car or its new place is no longer in the files.
    pub not_shown: BTreeSet<PermanentId>,
}

impl InventoryRecords {
    /// Applies the final values of each change, from the oldest to the newest.
    /// If the files have a newer value, the saved value still counts. If they
    /// have a newer place, that place counts.
    //
    // If a road number needs a copy number, the change already has it.
    pub fn with_saved_changes(
        mut self,
        changes: &[CarChange],
        ids: &ItemIds,
        settings: &LayoutSettings,
        limits: &dyn CarLimits,
    ) -> SavedValues {
        let all_places = self.places.clone();
        let places = LayoutPlaces::new(&all_places, ids, settings);
        let mut items = self.listed_items(ids, &places);
        let mut old_values = BTreeMap::new();
        let mut not_shown = BTreeSet::new();
        // The place of each of these cars comes from a saved change.
        let mut moved = BTreeSet::new();

        for change in changes {
            // The home program already has the new car.
            if matches!(change, CarChange::Add { record, .. } if items.contains_key(record)) {
                continue;
            }

            match changed_item(&items, &places, change, &mut moved) {
                Some((item, is_place_shown)) => {
                    let id = change.record();
                    not_shown.extend((!is_place_shown).then_some(id));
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
                write_place(record, &old, &item.values, &places);
            }
        }

        let added = old_values.keys().filter_map(|id| {
            let item = items.get(id)?;
            let place = places.key_of(&item.values).map(str::to_owned);
            Some(new_record(*id, item, place, limits))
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
        places: &LayoutPlaces<'_>,
    ) -> BTreeMap<PermanentId, ListedItem> {
        let equipment = self.cars.iter().chain(&self.locomotives);
        // `items` lists the cars first, then the locomotives, and then the DCC
        // records. The places have to be in the same order. A DCC record has no
        // place.
        let places_of_items = equipment.map(|record| record.place.as_deref());
        let places_of_items = places_of_items.chain(std::iter::repeat(None));
        let items = self.clone().items(Some(places.settings));

        items
            .into_iter()
            .zip(places_of_items)
            .filter_map(|(item, place)| {
                let key = item_key(&item.keys);
                let id = ids.get(&key)?;
                let mut item = listed_item(key.0, item, places.label_codes(place));
                places.put_at(&mut item.values, place);
                Some((*id, item))
            })
            .collect()
    }
}

// Returns the car with the change, or `None` if the change does not fit the
// layout. The second value is false if the new place is gone.
//
// If somebody moved the car in the home program after the change was saved, the
// car stays where that person put it. Section 2 of
// `docs/architecture/0005-inventory.md` has this rule.
//
// TODO: Show a move in the home program to the person.
//
// TODO: If the home program changed another value after the change was saved,
// show both versions. A person then picks one of them.
fn changed_item(
    items: &BTreeMap<PermanentId, ListedItem>,
    places: &LayoutPlaces<'_>,
    change: &CarChange,
    moved: &mut BTreeSet<PermanentId>,
) -> Option<(ListedItem, bool)> {
    let (before, mut item) = match change {
        CarChange::Add { record, now } => {
            moved.insert(*record);
            let label_codes = places.settings.label_codes;
            (None, ListedItem::new_car((**now).clone(), label_codes))
        }
        CarChange::Change { record, was, now } => {
            let item = items.get(record)?;
            let item = (item.item_type == RecordType::Car).then_some(item)?;
            let old = with_changes(&item.values, was).ok()?;
            let mut values = with_changes(&item.values, now).ok()?;
            let place = position(&item.values);
            let key = places.key_of(&item.values);
            // The settings can have a new role for the old place. The car then
            // has another position, but its key is still the same.
            //
            // TODO: Save the place from each read of the files. If the car
            // moves in the home program and later moves back to its first
            // place, the saved move counts again. The list is then wrong.
            let is_there = position(&old) == place || (key.is_some() && places.key_of(&old) == key);

            if moved.contains(record) || is_there {
                // A later change can start from a place that is gone now.
                if position(&values) != place {
                    moved.insert(*record);
                }
            } else {
                (values.place, values.shop_track) = place;
            }

            let changed = ListedItem {
                values,
                ..item.clone()
            };
            (Some(item), changed)
        }
    };

    let is_place_shown = places.apply_move(before, &mut item);
    Some((item.with_place_for_code(), is_place_shown))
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
            ..CarValues::default()
        },
    }
}

fn write_place(
    record: &mut EquipmentRecord,
    old: &CarValues,
    new: &CarValues,
    places: &LayoutPlaces<'_>,
) {
    if position(old) != position(new) {
        record.place = places.key_of(new).map(str::to_owned);
        // The person who moved the car knows where it is.
        record.details.location_unknown = false;
    }
}

fn new_record(
    id: PermanentId,
    item: &ListedItem,
    place: Option<String>,
    limits: &dyn CarLimits,
) -> EquipmentRecord {
    let mut details = ModelDetails::default();
    write_values(&mut details, &CarValues::default(), item, limits);
    EquipmentRecord {
        key: id.to_string(),
        details,
        dcc_key: None,
        place,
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
