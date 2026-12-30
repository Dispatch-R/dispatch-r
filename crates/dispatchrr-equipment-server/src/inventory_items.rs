//! Lists a layout's cars and locomotives for the Find screen, and suggests
//! where the layout keeps its label codes. The rules are in sections 1, 3, 4,
//! and 5 of `docs/architecture/0005-inventory.md`, and in section 1 of
//! `docs/architecture/0006-reading-and-saving-a-layout.md`.

use std::collections::HashSet;
use std::{iter, mem};

use dispatchrr_equipment::{
    DccRecord, EquipmentRecord, InventoryItem, ItemEntry, ItemKeys, ItemPlace, ItemReading,
    LabelCodes, LayoutSettings, LinkEntry, ModelDetails, Place, PlaceLookup, RecordKeys,
    RecordLinks, RoadNumber, SavedCodes, SuggestedCodes, link_records, suggest_codes,
};

/// The records that the list of cars and locomotives is built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryRecords {
    /// The places where the cars and locomotives can be.
    pub places: Vec<Place>,
    /// Every car, including cabooses and passenger cars.
    pub cars: Vec<EquipmentRecord>,
    /// The equipment records of the locomotives.
    pub locomotives: Vec<EquipmentRecord>,
    /// The DCC records of the cars and locomotives. The value is `None` if they
    /// could not be read and there is no earlier copy.
    pub dcc: Option<Vec<DccRecord>>,
    /// False if the DCC records could not be read this time. `dcc` can then
    /// hold the records from an earlier read. If `dcc` is `None`, this value
    /// has no effect.
    pub dcc_was_read: bool,
}

impl InventoryRecords {
    /// Lists the cars and then the locomotives. Locomotives with only a DCC
    /// record are at the end. If nobody has confirmed the settings, pass
    /// `None`. The list then has no roles, label codes, or shop states.
    pub fn items(self, settings: Option<&LayoutSettings>) -> Vec<InventoryItem> {
        let places = PlaceLookup::new(&self.places);
        let equipment = self.cars.iter().chain(&self.locomotives);
        let dcc_keys: Vec<_> = equipment.map(|record| record.dcc_key.clone()).collect();
        let mut items = equipment_items(self.cars, ItemKeys::Car, &places, settings);
        let locomotives = self.locomotives;
        let mut locomotives = equipment_items(locomotives, ItemKeys::Locomotive, &places, settings);

        if self.dcc.is_none() {
            // Any locomotive may have a DCC record that we could not read.
            locomotives.iter_mut().for_each(mark_dcc_unreadable);
        }

        let has_locomotives = !locomotives.is_empty();
        items.extend(locomotives);
        let dcc_was_read = self.dcc_was_read && self.dcc.is_some();
        let dcc = self.dcc.unwrap_or_default();
        let to_link = dcc.iter().map(with_number_from_key).collect();
        let to_link = dcc_items(to_link, &places, settings);
        let links = link_items(&items, &dcc_keys, &to_link, dcc_was_read);
        add_dcc_records(&mut items, &dcc_keys, &to_link, &links);
        let mut only_dcc = unlinked_items(dcc_items(dcc, &places, settings), &links);

        for item in &mut only_dcc {
            // If the layout has equipment records of locomotives, this DCC
            // record may be a second record of one of them.
            item.needs_label_code &= !has_locomotives;
        }

        items.extend(only_dcc);
        items
    }

    /// Returns the next label code for the layout. If only some places use
    /// label codes, the next code has the form of the first of these places in
    /// the settings.
    pub fn next_label_code(&self, settings: &LayoutSettings, saved: &SavedCodes) -> Option<String> {
        let dcc = self.dcc.iter().flatten();
        let named: Vec<_> = dcc.clone().map(with_number_from_key).collect();
        let equipment = self.cars.iter().chain(&self.locomotives);
        let items: Vec<_> = equipment
            .map(ItemEntry::from)
            .chain(dcc.chain(&named).map(ItemEntry::from))
            .collect();
        let of_places = settings
            .places
            .values()
            .filter_map(|place| place.label_codes);
        let label_codes = iter::once(settings.label_codes)
            .chain(of_places)
            .find(|codes| *codes != LabelCodes::Unused)?;
        let places = PlaceLookup::new(&self.places);
        settings.next_label_code(&items, &places, label_codes, saved)
    }

    /// Suggests where this layout keeps its label codes and how it numbers
    /// copies of the same car. A person has to confirm both suggestions before
    /// we use them.
    pub fn suggest_codes(&self) -> SuggestedCodes {
        let items = self.cars.iter().chain(&self.locomotives);
        let items: Vec<_> = items.map(ItemEntry::from).collect();
        suggest_codes(&items, &PlaceLookup::new(&self.places))
    }
}

fn equipment_items(
    records: Vec<EquipmentRecord>,
    keys: fn(RecordKeys) -> ItemKeys,
    places: &PlaceLookup<'_>,
    settings: Option<&LayoutSettings>,
) -> Vec<InventoryItem> {
    let readings = read_all(records.iter(), places, settings);
    let items = records.into_iter().zip(readings);
    items
        .map(|(record, reading)| equipment_item(record, keys, reading, places, settings))
        .collect()
}

fn dcc_items(
    records: Vec<DccRecord>,
    places: &PlaceLookup<'_>,
    settings: Option<&LayoutSettings>,
) -> Vec<InventoryItem> {
    let readings = read_all(records.iter(), places, settings);
    records.into_iter().zip(readings).map(dcc_item).collect()
}

// Some people leave the road name and number out of a DCC record, and give the
// record a key such as `Santa Fe 2650`. We use this number to look for the
// equipment record. If the key has a label code, the linked item gets it. If we
// find no equipment record, the Find screen shows the key as a name.
fn with_number_from_key(record: &DccRecord) -> DccRecord {
    let mut record = record.clone();
    let common = &mut record.common;

    if !common.road_name.is_empty() || !common.full_road_number.is_empty() {
        return record;
    }

    if let Some((road, number)) = record.key.rsplit_once(' ')
        && number.starts_with(|first: char| first.is_ascii_digit())
    {
        common.road_name = String::from(road);
        common.full_road_number = String::from(number);
    }

    record
}

fn read_all<'a>(
    records: impl Iterator<Item = impl Into<ItemEntry<'a>>>,
    places: &PlaceLookup<'_>,
    settings: Option<&LayoutSettings>,
) -> Vec<ItemReading> {
    let entries: Vec<_> = records.map(Into::into).collect();

    match settings {
        Some(settings) => settings.read_items(&entries, places),
        None => entries.iter().map(read_without_settings).collect(),
    }
}

fn link_items(
    items: &[InventoryItem],
    dcc_keys: &[Option<String>],
    dcc: &[InventoryItem],
    dcc_was_read: bool,
) -> RecordLinks {
    let equipment_entries = link_entries(items, dcc_keys.iter().map(Option::as_deref));
    let dcc_entries = link_entries(dcc, dcc.iter().map(InventoryItem::dcc_key));
    link_records(&equipment_entries, &dcc_entries, dcc_was_read)
}

// Fills in the DCC key and label code of each linked car and locomotive. Marks
// each item whose DCC record could not be read.
fn add_dcc_records(
    items: &mut [InventoryItem],
    dcc_keys: &[Option<String>],
    dcc: &[InventoryItem],
    links: &RecordLinks,
) {
    for link in &links.pairs {
        let item = items.get_mut(link.equipment);
        let entry = dcc.get(link.dcc);

        if let (Some(item), Some(entry)) = (item, entry) {
            add_dcc_details(item, entry);
        }
    }

    for &index in &links.unread {
        if let (Some(item), Some(Some(dcc_key))) = (items.get_mut(index), dcc_keys.get(index)) {
            add_dcc_key(item, dcc_key);
            mark_dcc_unreadable(item);
        }
    }
}

// Returns the locomotives that have only a DCC record.
fn unlinked_items(dcc: Vec<InventoryItem>, links: &RecordLinks) -> Vec<InventoryItem> {
    let linked: HashSet<_> = links.pairs.iter().map(|link| link.dcc).collect();
    let entries = dcc.into_iter().enumerate();
    entries
        .filter(|(index, _)| !linked.contains(index))
        .map(|(_, item)| item)
        .collect()
}

fn mark_dcc_unreadable(item: &mut InventoryItem) {
    item.dcc_unreadable = true;
    // The label code may be in the DCC record that we could not read.
    item.needs_label_code = false;
}

// Some items have a label code only in the DCC record. If the equipment record
// has no label code, we use the code from the DCC record. If the equipment
// record of a locomotive has no model, we use the model from the DCC record.
fn add_dcc_details(item: &mut InventoryItem, entry: &InventoryItem) {
    if let Some(dcc) = entry.dcc_key() {
        add_dcc_key(item, dcc);
    }

    if item.label_code.is_none() {
        item.label_code.clone_from(&entry.label_code);
    }

    let is_locomotive = matches!(item.keys, ItemKeys::Locomotive(_));

    let model = &mut item.details.common.model;

    if is_locomotive && model.is_empty() {
        model.clone_from(&entry.details.common.model);
    }

    item.needs_label_code &= item.label_code.is_none();
}

fn add_dcc_key(item: &mut InventoryItem, dcc: &str) {
    let (ItemKeys::Car(record_keys) | ItemKeys::Locomotive(record_keys)) = &mut item.keys;

    if let RecordKeys::Equipment(equipment) = record_keys {
        *record_keys = RecordKeys::EquipmentAndDcc {
            equipment: mem::take(equipment),
            dcc: dcc.to_owned(),
        };
    }
}

fn link_entries<'a>(
    items: &'a [InventoryItem],
    dcc_keys: impl Iterator<Item = Option<&'a str>>,
) -> Vec<LinkEntry<'a>> {
    let entries = items.iter().zip(dcc_keys);
    let entries = entries.map(|(item, dcc_key)| LinkEntry {
        road: &item.details.common.road_name,
        number: &item.details.common.full_road_number,
        parts: &item.road_number,
        dcc_key,
        is_car: matches!(item.keys, ItemKeys::Car(_)),
    });
    entries.collect()
}

fn read_without_settings(item: &ItemEntry<'_>) -> ItemReading {
    ItemReading {
        role: None,
        label_codes: LabelCodes::Unused,
        label_code: None,
        road_number: RoadNumber::with_base(item.road_number),
    }
}

fn equipment_item(
    record: EquipmentRecord,
    keys: fn(RecordKeys) -> ItemKeys,
    reading: ItemReading,
    places: &PlaceLookup<'_>,
    settings: Option<&LayoutSettings>,
) -> InventoryItem {
    let key = record.place.as_deref();
    let place = key.and_then(|key| match settings {
        Some(settings) => settings.item_place(key, places),
        None => ItemPlace::find(key, places),
    });
    let shop = key.and_then(|key| settings?.shop_state(key, places));

    InventoryItem {
        id: None,
        keys: keys(RecordKeys::Equipment(record.key)),
        dcc_unreadable: false,
        needs_label_code: reading.needs_label_code(),
        road_number: reading.road_number,
        label_code: reading.label_code,
        place,
        role: reading.role,
        shop,
        details: record.details,
    }
}

fn dcc_item((record, reading): (DccRecord, ItemReading)) -> InventoryItem {
    InventoryItem {
        id: None,
        keys: ItemKeys::Locomotive(RecordKeys::Dcc(record.key)),
        dcc_unreadable: false,
        needs_label_code: reading.needs_label_code(),
        road_number: reading.road_number,
        label_code: reading.label_code,
        place: None,
        role: reading.role,
        shop: None,
        details: ModelDetails {
            common: record.common,
            ..ModelDetails::default()
        },
    }
}
