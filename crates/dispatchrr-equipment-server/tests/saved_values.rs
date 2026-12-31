//! These tests show saved changes on top of the records of a made-up layout.
//! The rules are in section 7 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md`.

#[path = "common/changes.rs"]
mod changes;
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::num::NonZeroU8;

use changes::{add, change};
use common::{dcc, equipment};
use dispatchrr_equipment::{
    CarLimits, CarValues, CommonType, CopyForm, EquipmentRecord, InventoryItem, LabelCodes,
    LayoutSettings, Place, PlaceSettings, RecordType,
};
use dispatchrr_equipment_server::{InventoryRecords, ItemIds, SavedValues};
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn Error>>;

const BOXCAR: &str = "3m2vhd6pcfs2a";
const HOPPER: &str = "3m2vhd6pcfs2b";
const ENGINE: &str = "3m2vhd6pcfs2c";
const NEW: &str = "3m2vhd6pcfs2e";

// The tests use these limits instead of the limits of a real program. The
// made-up program has a type of car named `Tank Food`.
#[derive(Debug)]
struct MadeUpLimits;

impl CarLimits for MadeUpLimits {
    fn refused_fields(&self, _: &CarValues, _: &str) -> Vec<&'static str> {
        vec![]
    }

    fn common_type(&self, type_name: &str) -> Option<CommonType> {
        (type_name == "Tank Food").then_some(CommonType::FoodTankCar)
    }
}

fn settings(label_codes: LabelCodes) -> LayoutSettings {
    LayoutSettings {
        label_codes,
        copy_form: CopyForm::Plain,
        places: BTreeMap::new(),
    }
}

fn after_number() -> LabelCodes {
    LabelCodes::AfterRoadNumber(NonZeroU8::MIN.saturating_add(3))
}

fn in_comment() -> LabelCodes {
    LabelCodes::InComment(NonZeroU8::MIN.saturating_add(3))
}

fn records(cars: Vec<EquipmentRecord>) -> InventoryRecords {
    InventoryRecords {
        places: vec![],
        cars,
        locomotives: vec![],
        dcc: Some(vec![]),
        dcc_was_read: true,
    }
}

fn boxcar(number: &str, comment: &str) -> EquipmentRecord {
    let mut boxcar = equipment("boxcar", "PHW", number);
    boxcar.details.type_name = String::from("Boxcar");
    boxcar.details.common_type = Some(CommonType::Boxcar);
    boxcar.details.color = String::from("Red");
    boxcar.details.common.comment = String::from(comment);
    boxcar
}

fn ids() -> Result<ItemIds, Box<dyn Error>> {
    Ok(ItemIds::from([
        ((RecordType::Car, "boxcar".to_owned()), BOXCAR.parse()?),
        ((RecordType::Car, "hopper".to_owned()), HOPPER.parse()?),
        ((RecordType::Dcc, "engine".to_owned()), ENGINE.parse()?),
    ]))
}

fn show(
    records: InventoryRecords,
    codes: LabelCodes,
    changes: Value,
) -> Result<SavedValues, Box<dyn Error>> {
    let changes: Vec<_> = serde_json::from_value(changes)?;
    Ok(records.with_saved_changes(&changes, &ids()?, &settings(codes), &MadeUpLimits))
}

fn listed(shown: SavedValues, codes: LabelCodes) -> Vec<InventoryItem> {
    assert_eq!(shown.not_shown, BTreeSet::new());
    shown.records.items(Some(&settings(codes)))
}

#[test]
fn without_changes_the_records_stay_the_same() -> TestResult {
    let cars = vec![
        boxcar("100-0042", "  Runs   well "),
        equipment("hopper", "PHW", "200"),
    ];
    let before = InventoryRecords {
        dcc: Some(vec![dcc("engine", "PHW", "10")]),
        ..records(cars)
    };
    let shown = show(before.clone(), after_number(), json!([]))?;
    assert_eq!(shown.records, before);
    assert_eq!(shown.items.len(), 3);
    let engine = shown.items.get(&ENGINE.parse()?);
    let engine = engine.ok_or("the locomotive is missing")?;
    assert_eq!(engine.item_type, RecordType::Dcc);
    assert_eq!(engine.values.road_number, "10");
    assert_eq!(shown.not_shown, BTreeSet::new());
    Ok(())
}

#[test]
fn a_new_car_has_every_value() -> TestResult {
    let now = json!({
        "road_name": "ATSF", "road_number": "12345", "label_code": "0043",
        "type_name": "Tank Food", "length": 40, "color": "Red", "weight": "2.5",
        "built": "1957", "owner": "Kim", "comment": "Needs a coupler",
    });
    let shown = show(records(vec![]), after_number(), json!([add(NEW, &now)]))?;
    let values: CarValues = serde_json::from_value(now)?;
    assert_eq!(
        shown.items.get(&NEW.parse()?).map(|car| &car.values),
        Some(&values)
    );
    let record = shown.records.cars.first().ok_or("the car is missing")?;
    let details = &record.details;
    assert_eq!(record.key, NEW);
    assert_eq!(details.common.road_name, "ATSF");
    assert_eq!(details.common.full_road_number, "12345-0043");
    assert_eq!(details.common.owner, "Kim");
    assert_eq!(details.common.comment, "Needs a coupler");
    assert_eq!(details.common_type, Some(CommonType::FoodTankCar));
    assert_eq!(
        (details.type_name.as_str(), details.length),
        ("Tank Food", 40)
    );
    assert_eq!(
        [&details.color, &details.weight, &details.built],
        ["Red", "2.5", "1957"]
    );
    let items = listed(shown, after_number());
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label_code.as_deref(), Some("0043"));
    Ok(())
}

// The comment has extra spaces after the code. If nobody changes the comment,
// the spaces stay.
#[test]
fn a_changed_color_leaves_the_other_values_alone() -> TestResult {
    let before = records(vec![boxcar("100", "0042   Runs well")]);
    let paint = change(
        BOXCAR,
        &json!({ "color": "Red" }),
        &json!({ "color": "Blue" }),
    );
    let shown = show(before.clone(), in_comment(), json!([paint]))?;
    let mut expected = before;
    expected.cars[0].details.color = String::from("Blue");
    assert_eq!(shown.records, expected);
    let boxcar = shown.items.get(&BOXCAR.parse()?);
    let boxcar = boxcar.ok_or("the car is missing")?;
    assert_eq!(boxcar.values.label_code, "0042");
    assert_eq!(boxcar.values.comment, "Runs well");
    Ok(())
}

// The car got its code before it moved to the shelf. The shelf has another
// setting for label codes.
#[test]
fn a_car_keeps_its_code_after_a_move() -> TestResult {
    let changes: Vec<_> = serde_json::from_value(json!([change(
        BOXCAR,
        &json!({ "color": "Red" }),
        &json!({ "color": "Blue" }),
    )]))?;

    for (of_layout, of_shelf, number, comment) in [
        (after_number(), in_comment(), "100-0042", "Runs well"),
        (in_comment(), after_number(), "100", "0042 Runs well"),
    ] {
        let mut settings = settings(of_layout);
        let shelf = PlaceSettings {
            label_codes: Some(of_shelf),
            ..PlaceSettings::default()
        };
        settings.places.insert("shelf".into(), shelf);
        let mut car = boxcar(number, comment);
        car.place = Some("shelf".into());
        let mut before = records(vec![car]);
        before.places.push(Place {
            key: "shelf".into(),
            name: "Shelf".into(),
            inside: None,
            track_type: None,
        });
        let shown = before.with_saved_changes(&changes, &ids()?, &settings, &MadeUpLimits);
        let boxcar = shown.items.get(&BOXCAR.parse()?);
        let boxcar = boxcar.ok_or("the car is missing")?;
        assert_eq!(boxcar.label_codes, of_layout);
        assert_eq!(boxcar.values.label_code, "0042");
        let common = &shown.records.cars[0].details.common;
        assert_eq!(common.full_road_number, number);
        assert_eq!(common.comment, comment);
    }

    Ok(())
}

#[test]
fn a_new_code_goes_where_the_layout_keeps_codes() -> TestResult {
    let was = json!({ "label_code": "" });
    let now = json!({ "label_code": "0042" });

    for (codes, number, comment) in [
        (after_number(), "100-0042", "Runs well"),
        (in_comment(), "100", "0042 Runs well"),
        // The layout stopped using codes after somebody labeled the car.
        (LabelCodes::Unused, "100", "0042 Runs well"),
    ] {
        let before = records(vec![boxcar("100", "Runs well")]);
        let shown = show(before, codes, json!([change(BOXCAR, &was, &now)]))?;
        let common = &shown.records.cars[0].details.common;
        assert_eq!(common.full_road_number, number);
        assert_eq!(common.comment, comment);

        if codes != LabelCodes::Unused {
            let items = listed(shown, codes);
            assert_eq!(items[0].label_code.as_deref(), Some("0042"));
        }
    }

    Ok(())
}

// The layout's setting changed after somebody labeled the car.
#[test]
fn a_car_keeps_its_code_in_the_place_where_it_is() -> TestResult {
    let was = json!({ "comment": "Runs well" });
    let now = json!({ "comment": "Runs badly" });
    let before = records(vec![boxcar("100-0042", "Runs well")]);
    let shown = show(before, after_number(), json!([change(BOXCAR, &was, &now)]))?;
    let common = &shown.records.cars[0].details.common;
    assert_eq!(common.full_road_number, "100-0042");
    assert_eq!(common.comment, "Runs badly");
    Ok(())
}

#[test]
fn a_new_type_also_changes_the_common_type() -> TestResult {
    let before = records(vec![boxcar("100", "")]);
    let was = json!({ "type_name": "Boxcar" });
    let now = json!({ "type_name": "Tank Food" });
    let shown = show(before, after_number(), json!([change(BOXCAR, &was, &now)]))?;
    let details = &shown.records.cars[0].details;
    assert_eq!(details.common_type, Some(CommonType::FoodTankCar));
    Ok(())
}

#[test]
fn the_newest_change_wins() -> TestResult {
    let changes = json!([
        add(NEW, &json!({ "road_name": "ATSF", "color": "Red" })),
        change(NEW, &json!({ "color": "Red" }), &json!({ "color": "Blue" })),
        change(
            NEW,
            &json!({ "color": "Blue" }),
            &json!({ "color": "Green" })
        ),
    ]);
    let shown = show(records(vec![]), after_number(), changes)?;
    assert_eq!(shown.records.cars.len(), 1);
    assert_eq!(shown.records.cars[0].details.color, "Green");
    Ok(())
}

#[test]
fn a_change_of_a_car_that_is_gone_is_reported() -> TestResult {
    let paint = change(
        HOPPER,
        &json!({ "color": "Red" }),
        &json!({ "color": "Blue" }),
    );
    let before = records(vec![boxcar("100", "")]);
    let shown = show(before.clone(), after_number(), json!([paint]))?;
    assert_eq!(shown.records, before);
    assert_eq!(shown.not_shown, BTreeSet::from([HOPPER.parse()?]));
    Ok(())
}

// These comments only look like comments with a label code in front.
#[test]
fn a_comment_without_a_code_stays_whole() -> TestResult {
    for (number, comment) in [("100-0042", "0042 inches"), ("100", "  Runs well")] {
        let before = records(vec![boxcar(number, comment)]);
        let shown = show(before, after_number(), json!([]))?;
        let boxcar = shown.items.get(&BOXCAR.parse()?);
        let boxcar = boxcar.ok_or("the car is missing")?;
        assert_eq!(boxcar.values.comment, comment);
    }

    Ok(())
}

#[test]
fn a_new_car_that_the_home_program_has_is_not_added_again() -> TestResult {
    let before = records(vec![boxcar("100", "")]);
    let car = add(BOXCAR, &json!({ "color": "Blue" }));
    let shown = show(before.clone(), after_number(), json!([car]))?;
    assert_eq!(shown.records, before);
    assert_eq!(shown.not_shown, BTreeSet::new());
    Ok(())
}

#[test]
fn a_change_of_a_locomotive_adds_no_car() -> TestResult {
    let before = InventoryRecords {
        dcc: Some(vec![dcc("engine", "PHW", "10")]),
        ..records(vec![])
    };
    let paint = change(ENGINE, &json!({ "color": "" }), &json!({ "color": "Blue" }));
    let shown = show(before.clone(), after_number(), json!([paint]))?;
    assert_eq!(shown.records, before);
    assert_eq!(shown.not_shown, BTreeSet::from([ENGINE.parse()?]));
    Ok(())
}

#[test]
fn a_new_code_replaces_the_code_of_the_dcc_record() -> TestResult {
    let mut car = boxcar("100", "Runs well");
    car.dcc_key = Some(String::from("engine"));
    let before = InventoryRecords {
        dcc: Some(vec![dcc("engine", "PHW", "100-0043")]),
        ..records(vec![car])
    };
    let was = json!({ "label_code": "0043" });
    let now = json!({ "label_code": "0099" });
    let shown = show(before, after_number(), json!([change(BOXCAR, &was, &now)]))?;
    let common = &shown.records.cars[0].details.common;
    assert_eq!(common.full_road_number, "100-0099");
    assert_eq!(common.comment, "Runs well");
    let items = listed(shown, after_number());
    assert_eq!(items[0].label_code.as_deref(), Some("0099"));
    Ok(())
}
