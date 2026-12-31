//! These tests move the cars of a made-up layout to other places. The expected
//! answers come from sections 1 to 3 of `docs/architecture/0005-inventory.md`
//! and sections 2 and 3 of `docs/architecture/0012-the-public-interface.md`.

#[path = "common/changes.rs"]
mod changes;
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::num::NonZeroU8;

use changes::{add, change};
use common::{dcc, equipment};
use dispatchrr_equipment::{
    CarChange, CarLimits, CarValues, ChangeProblem, CommonType, CopyForm, LabelCodes,
    LayoutSettings, Place, PlaceSettings, RecordType, Role,
};
use dispatchrr_equipment_server::{
    ChangesResult, InventoryRecords, ItemIds, LayoutPlaces, ListedItem, SavedValues, apply_changes,
};
use serde_json::{Value, json};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const BOXCAR: &str = "3m2vhd6pcfs2a";
const NEW: &str = "3m2vhd6pcfs2e";
const CABINET: &str = "3m2vhcx4n7k2a";
const DRAWER: &str = "3m2vhcx4n7k2b";
const YARD: &str = "3m2vhcx4n7k2c";
const REPAIR_TRACK: &str = "3m2vhcx4n7k2d";
const WORKSHOP: &str = "3m2vhcx4n7k2e";
const COUPLERS: &str = "3m2vhcx4n7k2f";
// No place on the layout has this ID.
const LOST: &str = "3m2vhcx4n7k2g";

#[derive(Debug)]
struct NoLimits;

impl CarLimits for NoLimits {
    fn refused_fields(&self, _: &CarValues, _: &str) -> Vec<&'static str> {
        vec![]
    }

    fn common_type(&self, _: &str) -> Option<CommonType> {
        None
    }
}

// Each place has its ID, key, name, the key of the place around it, and its
// role.
const PLACES: [(&str, &str, &str, Option<&str>, Role); 6] = [
    (CABINET, "1", "Cabinet", None, Role::Storage),
    (DRAWER, "1s1", "Drawer", Some("1"), Role::Storage),
    (YARD, "2", "Barstow", None, Role::Layout),
    (REPAIR_TRACK, "2s1", "Repair", Some("2"), Role::Fault),
    (WORKSHOP, "3", "Workshop", None, Role::Shop),
    (COUPLERS, "3s1", "Broken coupler", Some("3"), Role::Fault),
];

fn four_digits(form: fn(NonZeroU8) -> LabelCodes) -> LabelCodes {
    form(NonZeroU8::MIN.saturating_add(3))
}

// Label codes are after the road number. Only the cabinet keeps them in the
// comment.
fn settings() -> LayoutSettings {
    let places = PLACES.map(|(id, key, _, _, role)| {
        let in_comment = four_digits(LabelCodes::InComment);
        let settings = PlaceSettings {
            role: Some(role),
            label_codes: (id == CABINET).then_some(in_comment),
        };
        (key.to_owned(), settings)
    });
    LayoutSettings {
        label_codes: four_digits(LabelCodes::AfterRoadNumber),
        copy_form: CopyForm::Plain,
        places: BTreeMap::from(places),
    }
}

fn ids() -> TestResult<ItemIds> {
    let mut ids = ItemIds::from([((RecordType::Car, "boxcar".to_owned()), BOXCAR.parse()?)]);

    for (id, key, ..) in PLACES {
        ids.insert((RecordType::Place, key.to_owned()), id.parse()?);
    }

    Ok(ids)
}

// The layout has one car, PHW 100, at the place with the key `place`.
fn records(number: &str, place: Option<&str>) -> InventoryRecords {
    let mut boxcar = equipment("boxcar", "PHW", number);
    boxcar.place = place.map(str::to_owned);
    boxcar.details.location_unknown = true;
    let places = PLACES.map(|(_, key, name, inside, _)| Place {
        key: key.to_owned(),
        name: name.to_owned(),
        inside: inside.map(str::to_owned),
        track_type: None,
    });
    InventoryRecords {
        places: places.to_vec(),
        cars: vec![boxcar],
        locomotives: vec![],
        dcc: Some(vec![dcc("engine", "PHW", "10")]),
        dcc_was_read: true,
    }
}

fn show(records: InventoryRecords, changes: &Value) -> TestResult<SavedValues> {
    let changes: Vec<CarChange> = serde_json::from_value(changes.clone())?;
    Ok(records.with_saved_changes(&changes, &ids()?, &settings(), &NoLimits))
}

fn send(records: &InventoryRecords, changes: Value) -> TestResult<ChangesResult> {
    let before = show(records.clone(), &json!([]))?;
    let (ids, settings) = (ids()?, settings());
    let places = LayoutPlaces::new(&records.places, &ids, &settings);
    let changes: Vec<CarChange> = serde_json::from_value(changes)?;
    Ok(apply_changes(&before.items, &places, &NoLimits, &changes))
}

fn the_car(result: ChangesResult) -> TestResult<ListedItem> {
    let ChangesResult::Changed(items) = result else {
        return Err(format!("{result:?}").into());
    };
    Ok(items.into_values().next().ok_or("no car changed")?)
}

fn position(place: Option<&str>, shop_track: Option<&str>) -> Value {
    json!({ "place": place, "shop_track": shop_track })
}

fn position_of(car: &ListedItem) -> Value {
    json!({ "place": car.values.place, "shop_track": car.values.shop_track })
}

// Each case has the key of the old place, the old position, the new values in
// the request, the new position, and the key of the new place.
#[test]
fn a_car_moves_to_the_place_in_the_request() -> TestResult {
    let nowhere = position(None, None);
    let drawer = position(Some(DRAWER), None);
    let at_workshop = position(Some(WORKSHOP), Some(COUPLERS));
    let at_yard = position(Some(YARD), Some(REPAIR_TRACK));
    let to_couplers = json!({ "shop_track": COUPLERS });
    let to_repair = json!({ "shop_track": REPAIR_TRACK });

    for (old_key, was, now, expected, new_key) in [
        (None, &nowhere, &drawer, &drawer, Some("1s1")),
        (
            Some("2"),
            &position(Some(YARD), None),
            &drawer,
            &drawer,
            Some("1s1"),
        ),
        (Some("1s1"), &drawer, &nowhere, &nowhere, None),
        // The place comes from the shop track.
        (
            Some("1s1"),
            &drawer,
            &to_couplers,
            &at_workshop,
            Some("3s1"),
        ),
        (Some("1s1"), &drawer, &to_repair, &at_yard, Some("2s1")),
        (None, &nowhere, &at_yard, &at_yard, Some("2s1")),
        // The car leaves the shop.
        (Some("3s1"), &at_workshop, &drawer, &drawer, Some("1s1")),
        (Some("3s1"), &at_workshop, &to_repair, &at_yard, Some("2s1")),
        // The car is on the repair track of the yard, and moves to another
        // track of the same yard.
        (
            Some("2s1"),
            &at_yard,
            &json!({ "shop_track": null }),
            &position(Some(YARD), None),
            Some("2"),
        ),
    ] {
        let records = records("100", old_key);
        let request = json!([change(BOXCAR, was, now)]);
        let car = the_car(send(&records, request.clone())?)?;
        assert_eq!(position_of(&car), *expected, "{was} to {now}");

        // A saved change has the same result after each start.
        let saved = json!([change(BOXCAR, was, &position_of(&car))]);
        let shown = show(records, &saved)?;
        assert_eq!(shown.items.get(&BOXCAR.parse()?), Some(&car));
        let record = &shown.records.cars[0];
        assert_eq!(record.place.as_deref(), new_key, "{was} to {now}");
        assert!(!record.details.location_unknown);
    }

    Ok(())
}

#[test]
fn a_place_that_does_not_fit_is_refused() -> TestResult {
    let nowhere = position(None, None);
    let at_workshop = position(Some(WORKSHOP), Some(COUPLERS));

    for (old_key, was, now, field) in [
        (None, &nowhere, position(Some(LOST), None), "place"),
        (None, &nowhere, json!({ "shop_track": LOST }), "shop_track"),
        // `place` cannot name a shop track, and `shop_track` cannot name a
        // drawer.
        (None, &nowhere, position(Some(COUPLERS), None), "place"),
        (
            None,
            &nowhere,
            json!({ "shop_track": DRAWER }),
            "shop_track",
        ),
        // Dispatch-R cannot save the drawer of a car on a shop track yet.
        (
            None,
            &nowhere,
            position(Some(DRAWER), Some(COUPLERS)),
            "place",
        ),
        (
            Some("3s1"),
            &at_workshop,
            json!({ "place": DRAWER }),
            "place",
        ),
    ] {
        let result = send(&records("100", old_key), json!([change(BOXCAR, was, &now)]))?;
        let fields = vec![field.to_owned()];
        let problem = ChangeProblem::RefusedValues { fields };
        let expected = ChangesResult::Problems(BTreeMap::from([(0, problem)]));
        assert_eq!(result, expected, "{now}");
    }

    Ok(())
}

#[test]
fn a_move_needs_the_old_shop_track() -> TestResult {
    let was = json!({ "place": null });
    let now = json!({ "place": DRAWER });
    let result = send(&records("100", None), json!([change(BOXCAR, &was, &now)]))?;
    let message = "`was` has no old value for `shop_track`".to_owned();
    let problem = ChangeProblem::BadValues { message };
    assert_eq!(
        result,
        ChangesResult::Problems(BTreeMap::from([(0, problem)]))
    );
    Ok(())
}

// Somebody put the car on a shop track before the request arrived.
#[test]
fn a_late_move_does_not_take_a_car_out_of_the_shop() -> TestResult {
    let was = position(Some(YARD), None);
    let now = json!({ "place": DRAWER });
    let result = send(
        &records("100", Some("2s1")),
        json!([change(BOXCAR, &was, &now)]),
    )?;
    let ChangesResult::Problems(problems) = result else {
        return Err(format!("{result:?}").into());
    };
    assert!(matches!(
        problems.get(&0),
        Some(ChangeProblem::Conflict { .. })
    ));
    Ok(())
}

#[test]
fn a_new_car_can_have_a_place() -> TestResult {
    for (now, expected, key) in [
        (
            json!({ "place": DRAWER }),
            position(Some(DRAWER), None),
            "1s1",
        ),
        (
            json!({ "shop_track": COUPLERS }),
            position(Some(WORKSHOP), Some(COUPLERS)),
            "3s1",
        ),
    ] {
        let records = records("100", None);
        let request = json!([add(NEW, &now)]);
        let car = the_car(send(&records, request.clone())?)?;
        assert_eq!(position_of(&car), expected);
        let shown = show(records, &request)?;
        assert_eq!(shown.items.get(&NEW.parse()?), Some(&car));
        assert_eq!(shown.records.cars[1].place.as_deref(), Some(key));
    }

    Ok(())
}

// The drawer keeps label codes in the comment.
#[test]
fn a_new_code_goes_where_the_new_place_keeps_codes() -> TestResult {
    let was = json!({ "place": null, "shop_track": null, "label_code": "" });
    let now = json!({ "place": DRAWER, "shop_track": null, "label_code": "0042" });
    let new_car = json!({ "place": DRAWER, "label_code": "0042", "road_number": "100" });

    for (number, change) in [
        ("100", change(BOXCAR, &was, &now)),
        ("200", add(NEW, &new_car)),
    ] {
        let records = records(number, None);
        let car = the_car(send(&records, json!([change]))?)?;
        assert_eq!(car.full_road_number(), "100");
        assert_eq!(car.full_comment(), "0042");
        let shown = show(records, &json!([change]))?;
        let record = shown.records.cars.last().ok_or("no car")?;
        assert_eq!(record.details.common.full_road_number, "100");
        assert_eq!(record.details.common.comment, "0042");
    }

    Ok(())
}

#[test]
fn a_car_keeps_its_old_code_at_a_new_place() -> TestResult {
    let records = records("100-0042", None);
    let to_drawer = change(BOXCAR, &position(None, None), &position(Some(DRAWER), None));
    let car = the_car(send(&records, json!([to_drawer]))?)?;
    assert_eq!(car.full_road_number(), "100-0042");
    let shown = show(records, &json!([to_drawer]))?;
    let common = &shown.records.cars[0].details.common;
    assert_eq!(common.full_road_number, "100-0042");
    assert_eq!(common.comment, "");
    Ok(())
}

// Somebody deleted the drawer in the other program after the change was saved.
#[test]
fn a_car_stays_where_it_was_if_its_new_place_is_gone() -> TestResult {
    let mut records = records("100", Some("2"));
    records.places.retain(|place| place.key != "1s1");
    let was = position(Some(YARD), None);
    let mut now = position(Some(DRAWER), None);
    now["color"] = json!("Red");
    let changes = json!([change(BOXCAR, &was, &now), add(NEW, &now)]);
    let shown = show(records, &changes)?;
    assert_eq!(
        shown.not_shown,
        BTreeSet::from([BOXCAR.parse()?, NEW.parse()?])
    );
    let [boxcar, new_car] = &shown.records.cars[..] else {
        return Err("a car is missing".into());
    };
    assert_eq!(boxcar.place.as_deref(), Some("2"));
    assert_eq!(new_car.place, None);
    assert_eq!([&boxcar.details.color, &new_car.details.color], ["Red"; 2]);
    Ok(())
}

// A person moved the car from the yard to the drawer. Then somebody moved it in
// the other program.
#[test]
fn a_later_move_in_the_other_program_counts() -> TestResult {
    let yard = position(Some(YARD), None);
    let drawer = position(Some(DRAWER), None);
    let cabinet = position(Some(CABINET), None);
    let to_drawer = change(BOXCAR, &yard, &drawer);
    let to_cabinet = change(BOXCAR, &drawer, &cabinet);
    let from_workshop = position(Some(WORKSHOP), Some(COUPLERS));
    let from_shop = change(BOXCAR, &from_workshop, &cabinet);

    for (key, changes, expected) in [
        ("3s1", json!([to_drawer]), "3s1"),
        // The repair track is in the yard.
        ("2s1", json!([to_drawer]), "2s1"),
        ("3s1", json!([to_drawer, to_cabinet]), "3s1"),
        // A person moved the car again after that.
        ("3s1", json!([to_drawer, from_shop]), "1"),
        ("2", json!([to_drawer, to_cabinet]), "1"),
    ] {
        let shown = show(records("100", Some(key)), &changes)?;
        let record = &shown.records.cars[0];
        assert_eq!(record.place.as_deref(), Some(expected), "{key} {changes}");
        // The mark of a lost car stays if no saved move counts.
        assert_eq!(record.details.location_unknown, key == expected);
        assert_eq!(shown.not_shown, BTreeSet::new());
    }

    // The drawer is gone, and the car went on to the cabinet.
    let mut records = records("100", Some("2"));
    records.places.retain(|place| place.key != "1s1");
    let shown = show(records, &json!([to_drawer, to_cabinet]))?;
    assert_eq!(shown.records.cars[0].place.as_deref(), Some("1"));
    Ok(())
}

// A person moved the car from the repair track to the drawer. Then the track
// got another role in the settings. Nobody moved the car in the other program.
#[test]
fn a_saved_move_counts_if_the_old_place_gets_another_role() -> TestResult {
    let drawer = position(Some(DRAWER), None);
    let on_repair_track = position(Some(YARD), Some(REPAIR_TRACK));
    // The track had no role of its own at that time.
    let on_track = position(Some(REPAIR_TRACK), None);
    let mut no_role = settings();
    no_role.places.remove("2s1");

    for (was, settings) in [(on_repair_track, no_role), (on_track, settings())] {
        let changes: Vec<CarChange> =
            serde_json::from_value(json!([change(BOXCAR, &was, &drawer)]))?;
        let records = records("100", Some("2s1"));
        let shown = records.with_saved_changes(&changes, &ids()?, &settings, &NoLimits);
        assert_eq!(shown.records.cars[0].place.as_deref(), Some("1s1"));
    }

    Ok(())
}
