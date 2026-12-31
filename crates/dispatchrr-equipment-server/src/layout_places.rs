//! Finds the places that a request names, and works out where a car is. The
//! rules are in sections 1 to 3 of `docs/architecture/0005-inventory.md` and in
//! section 2 of `docs/architecture/0012-the-public-interface.md`.

use std::collections::BTreeMap;

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{
    CarValues, ChangeProblem, ItemEntry, LabelCodes, LayoutSettings, Place, PlaceLookup, RecordType,
};

use crate::{ItemIds, ListedItem};

/// The places of a layout with their permanent IDs and the layout's settings.
#[derive(Debug, Clone)]
pub struct LayoutPlaces<'a> {
    pub(crate) settings: &'a LayoutSettings,
    lookup: PlaceLookup<'a>,
    ids: &'a ItemIds,
    keys: BTreeMap<PermanentId, &'a str>,
}

impl<'a> LayoutPlaces<'a> {
    /// Sorts the places of a layout by ID. A car can move only to a place that
    /// has an ID.
    pub fn new(places: &'a [Place], ids: &'a ItemIds, settings: &'a LayoutSettings) -> Self {
        let keys = places.iter().filter_map(|place| {
            let id = ids.get(&(RecordType::Place, place.key.clone()))?;
            Some((*id, place.key.as_str()))
        });
        Self {
            settings,
            lookup: PlaceLookup::new(places),
            ids,
            keys: keys.collect(),
        }
    }

    // Finds the setting for label codes in a place. If there is no place, the
    // setting for the whole layout counts.
    pub(crate) fn label_codes(&self, place: Option<&str>) -> LabelCodes {
        let entry = ItemEntry {
            place,
            road_number: "",
            comment: "",
        };
        self.settings.read_item(&entry, &self.lookup).label_codes
    }

    /// The key of the place that the layout's program gives for the car. If the
    /// car is in the shop, this is the shop track.
    pub(crate) fn key_of(&self, car: &CarValues) -> Option<&'a str> {
        self.keys.get(&car.shop_track.or(car.place)?).copied()
    }

    /// Fills in `place` and `shop_track` for a car that the layout's program
    /// has at `key`.
    pub(crate) fn put_at(&self, car: &mut CarValues, key: Option<&str>) {
        let id = |key: &str| self.ids.get(&(RecordType::Place, key.to_owned())).copied();
        let is_in_shop = |key: &&str| self.settings.shop_state(key, &self.lookup).is_some();
        let place = key.and_then(|key| self.settings.item_place(key, &self.lookup));
        car.place = place.and_then(|found| id(&found.place.key));
        car.shop_track = key.filter(is_in_shop).and_then(id);
    }

    /// Checks the place in a request. If the car goes to a shop track, the
    /// function also fills in the place around that track. `names_place` is
    /// true if the request itself gives a place.
    //
    // TODO: Let a person record where a car waits for its repair. For example,
    // a car on the "Broken coupler" track can wait in a drawer.
    //
    // TODO: Let a person say that a lost car is still at its last place. The
    // place in such a request is the old place, and a request that changes
    // nothing is not saved.
    //
    // TODO: If the car is part of a planned move in the layout's program, tell
    // the person what the trains will do, and ask before the car moves. See
    // section 2 of `docs/architecture/0005-inventory.md`.
    pub(crate) fn check_move(
        &self,
        before: Option<&ListedItem>,
        after: &mut ListedItem,
        names_place: bool,
    ) -> Result<(), ChangeProblem> {
        let old = before.map(|item| position(&item.values));
        let new = position(&after.values);

        if new == old.unwrap_or_default() {
            return Ok(());
        }

        let (place, shop_track) = new;
        let key = self.key_of(&after.values);
        self.put_at(&mut after.values, key);
        let (found_place, found_track) = position(&after.values);

        if shop_track.is_some() && found_track != shop_track {
            return Err(refused("shop_track"));
        }

        if found_track != shop_track || (names_place && found_place != place) {
            return Err(refused("place"));
        }

        self.follow_place(before, after);
        Ok(())
    }

    /// Moves a car to the place in a saved change. If the place is gone from
    /// the layout, the car stays where it was, and the function returns false.
    pub(crate) fn apply_move(&self, before: Option<&ListedItem>, after: &mut ListedItem) -> bool {
        let old = before
            .map(|item| position(&item.values))
            .unwrap_or_default();
        let new = position(&after.values);

        if new == old {
            return true;
        }

        let key = self.key_of(&after.values);

        if key.is_none() && new != (None, None) {
            (after.values.place, after.values.shop_track) = old;
            return false;
        }

        self.put_at(&mut after.values, key);
        self.follow_place(before, after);
        true
    }

    /// If a car has no label code, its next code goes where its place keeps
    /// them. If a car has a code, the code stays where it is.
    fn follow_place(&self, before: Option<&ListedItem>, after: &mut ListedItem) {
        let has_code = |item: &ListedItem| !item.values.label_code.is_empty();

        if !(before.is_some_and(has_code) && has_code(after)) {
            after.label_codes = self.label_codes(self.key_of(&after.values));
        }
    }
}

/// The place of a car and its shop track.
pub(crate) fn position(car: &CarValues) -> (Option<PermanentId>, Option<PermanentId>) {
    (car.place, car.shop_track)
}

fn refused(field: &str) -> ChangeProblem {
    let fields = vec![field.to_owned()];
    ChangeProblem::RefusedValues { fields }
}
