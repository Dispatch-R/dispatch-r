//! These tests apply requests to a made-up layout. The expected answers come
//! from sections 2 to 4 of record 0012, section 4 of record 0005, and INV-6 to
//! INV-14 in `docs/requirements/inventory.md`.

use std::collections::BTreeMap;
use std::error::Error;
use std::num::NonZeroU8;

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{
    CarChange, CarLimits, CarValues, ChangeProblem, CopyForm, LabelCodes, LayoutSettings,
    PlaceSettings, RecordType,
};
use dispatchrr_equipment_server::{ChangesResult, ListedItem, apply_changes};
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn Error>>;
type Items = BTreeMap<PermanentId, ListedItem>;

const BOXCAR: &str = "3m2vhd6pcfs2a";
const HOPPER: &str = "3m2vhd6pcfs2b";
const ENGINE: &str = "3m2vhd6pcfs2c";
const ROSTER_ENTRY: &str = "3m2vhd6pcfs2d";
const NEW: &str = "3m2vhd6pcfs2e";
const NEWER: &str = "3m2vhd6pcfs2f";

// Stands in for a program that has limits for the values of a car.
struct MadeUpLimits;

impl CarLimits for MadeUpLimits {
    fn refused_fields(&self, car: &CarValues, full_road_number: &str) -> Vec<&'static str> {
        let too_long = (full_road_number.len() > 12).then_some("road_number");
        let bad_weight = (car.weight == "heavy").then_some("weight");
        too_long.into_iter().chain(bad_weight).collect()
    }
}

fn after_number() -> LabelCodes {
    NonZeroU8::new(4).map_or(LabelCodes::Unused, LabelCodes::AfterRoadNumber)
}

fn in_comment() -> LabelCodes {
    NonZeroU8::new(4).map_or(LabelCodes::Unused, LabelCodes::InComment)
}

fn item(
    item_type: RecordType,
    label_codes: LabelCodes,
    road: &str,
    number: &str,
    code: &str,
) -> ListedItem {
    ListedItem {
        item_type,
        label_codes,
        item_number: String::new(),
        values: CarValues {
            road_name: road.to_owned(),
            road_number: number.to_owned(),
            label_code: code.to_owned(),
            ..CarValues::default()
        },
    }
}

// With codes in use, the full road numbers are ATSF 12345-0042, ATSF
// 12345-0043, CNW 12, and UP 844.
fn layout(codes: LabelCodes) -> Result<Items, Box<dyn Error>> {
    let has_codes = codes != LabelCodes::Unused;

    let (boxcar_code, hopper_code) = if has_codes {
        ("0042", "0043")
    } else {
        ("", "")
    };

    let hopper_number = if codes == after_number() {
        "12345"
    } else {
        "12346"
    };

    Ok(BTreeMap::from([
        (
            BOXCAR.parse()?,
            item(RecordType::Car, codes, "ATSF", "12345", boxcar_code),
        ),
        (
            HOPPER.parse()?,
            item(RecordType::Car, codes, "ATSF", hopper_number, hopper_code),
        ),
        (
            ENGINE.parse()?,
            item(RecordType::Locomotive, codes, "CNW", "12", ""),
        ),
        (
            ROSTER_ENTRY.parse()?,
            item(RecordType::Dcc, codes, "UP", "844", ""),
        ),
    ]))
}

fn settings(label_codes: LabelCodes) -> LayoutSettings {
    LayoutSettings {
        label_codes,
        copy_form: CopyForm::Plain,
        places: BTreeMap::new(),
    }
}

fn send(items: &Items, codes: LabelCodes, changes: Value) -> Result<ChangesResult, Box<dyn Error>> {
    let changes: Vec<CarChange> = serde_json::from_value(changes)?;
    Ok(apply_changes(
        items,
        &settings(codes),
        &MadeUpLimits,
        &changes,
    ))
}

fn add(id: &str, now: &Value) -> Value {
    json!({ "type": "equipment/add_car", "record": id, "now": now })
}

fn change(id: &str, was: &Value, now: &Value) -> Value {
    json!({ "type": "equipment/change_item", "record": id, "was": was, "now": now })
}

fn refused(problem: ChangeProblem) -> ChangesResult {
    ChangesResult::Problems(BTreeMap::from([(0, problem)]))
}

fn changed(result: ChangesResult) -> Result<Items, Box<dyn Error>> {
    match result {
        ChangesResult::Changed(items) => Ok(items),
        other => Err(format!("{other:?}").into()),
    }
}

// Adds a car to the layout and returns the full road number of the new car.
fn added_number(codes: LabelCodes, now: &Value) -> Result<String, Box<dyn Error>> {
    let items = changed(send(&layout(codes)?, codes, json!([add(NEW, now)]))?)?;
    let car = items.get(&NEW.parse()?).ok_or("the car was not added")?;
    Ok(car.full_road_number())
}

fn check_refused(codes: LabelCodes, now: &Value, expected: ChangeProblem) -> TestResult {
    let result = send(&layout(codes)?, codes, json!([add(NEW, now)]))?;
    assert_eq!(result, refused(expected), "{now}");
    Ok(())
}

#[test]
fn a_new_car_gets_every_value() -> TestResult {
    let now = json!({
        "road_name": "ATSF", "road_number": "12345", "label_code": "0044",
        "type_name": "HopCoal", "length": 40, "color": "Red", "weight": "2.5", "built": "1957",
        "owner": "Kim", "comment": "Needs a coupler",
    });
    let codes = after_number();
    let result = send(&layout(codes)?, codes, json!([add(NEW, &now)]))?;
    let car = ListedItem {
        item_type: RecordType::Car,
        label_codes: codes,
        item_number: String::new(),
        values: CarValues {
            road_name: "ATSF".into(),
            road_number: "12345".into(),
            label_code: "0044".into(),
            type_name: "HopCoal".into(),
            length: 40,
            color: "Red".into(),
            weight: "2.5".into(),
            built: "1957".into(),
            owner: "Kim".into(),
            comment: "Needs a coupler".into(),
        },
    };
    assert_eq!(car.full_road_number(), "12345-0044");
    assert_eq!(
        result,
        ChangesResult::Changed(BTreeMap::from([(NEW.parse()?, car)]))
    );
    Ok(())
}

#[test]
fn a_label_code_is_optional() -> TestResult {
    let now = json!({ "road_name": "ATSF", "road_number": "12345" });
    assert_eq!(added_number(after_number(), &now)?, "12345");
    let now = json!({ "road_name": "ATSF", "road_number": "9", "comment": "Needs a coupler" });
    assert_eq!(added_number(in_comment(), &now)?, "9");
    assert_eq!(added_number(LabelCodes::Unused, &now)?, "9");
    assert_eq!(added_number(after_number(), &json!({}))?, "");
    let now = json!({ "road_name": "ATSF", "label_code": "0044" });
    assert_eq!(added_number(after_number(), &now)?, "-0044");
    Ok(())
}

#[test]
fn a_code_in_the_comment_stays_out_of_the_road_number() -> TestResult {
    let now = json!({ "road_name": "ATSF", "road_number": "9", "label_code": "0044" });
    assert_eq!(added_number(in_comment(), &now)?, "9");
    Ok(())
}

#[test]
fn a_car_gets_a_code_and_keeps_its_other_values() -> TestResult {
    let codes = after_number();
    let mut items = layout(codes)?;
    let id = NEW.parse()?;
    let mut car = item(RecordType::Car, codes, "SP", "7", "");
    car.values.owner = "Kim".into();
    items.insert(id, car.clone());
    let give = change(
        NEW,
        &json!({ "label_code": "" }),
        &json!({ "label_code": "0044" }),
    );
    car.values.label_code = "0044".into();
    let expected = ChangesResult::Changed(BTreeMap::from([(id, car)]));
    assert_eq!(send(&items, codes, json!([give]))?, expected);
    Ok(())
}

#[test]
fn every_value_can_change() -> TestResult {
    let codes = after_number();
    let id = NEW.parse()?;
    let items = BTreeMap::from([(id, item(RecordType::Car, codes, "", "", ""))]);
    let was = serde_json::to_value(CarValues::default())?;
    let now = json!({
        "road_name": "SP", "road_number": "7", "label_code": "0044",
        "type_name": "Boxcar", "length": 50, "color": "Brown", "weight": "3", "built": "1960",
        "owner": "Kim", "comment": "Runs well",
    });
    let result = changed(send(&items, codes, json!([change(NEW, &was, &now)]))?)?;
    let car = result.get(&id).ok_or("the car did not change")?;
    assert_eq!(serde_json::to_value(&car.values)?, now);
    Ok(())
}

#[test]
fn nothing_changes_if_the_values_are_already_there() -> TestResult {
    let codes = after_number();
    let items = layout(codes)?;
    let old_values_are_wrong = change(
        BOXCAR,
        &json!({ "label_code": "0001" }),
        &json!({ "label_code": "0042" }),
    );
    let same_car = add(
        BOXCAR,
        &json!({ "road_name": "ATSF", "road_number": "12345", "label_code": "0042" }),
    );
    let no_old_value = change(BOXCAR, &json!({}), &json!({ "road_number": "12345" }));
    let changes = json!([old_values_are_wrong, no_old_value, same_car]);
    let result = send(&items, codes, changes)?;
    assert_eq!(result, ChangesResult::Unchanged);
    Ok(())
}

#[test]
fn an_old_value_that_is_out_of_date_is_a_conflict() -> TestResult {
    let codes = after_number();
    let items = layout(codes)?;
    let current = items
        .get(&BOXCAR.parse()?)
        .ok_or("no boxcar")?
        .values
        .clone();
    let conflict = refused(ChangeProblem::Conflict {
        current: Box::new(current),
    });
    let stale = change(
        BOXCAR,
        &json!({ "owner": "Sam" }),
        &json!({ "owner": "Kim" }),
    );
    assert_eq!(send(&items, codes, json!([stale]))?, conflict);
    // The sender can add an old value that the change does not need.
    let stricter = change(
        BOXCAR,
        &json!({ "owner": "", "color": "Red" }),
        &json!({ "owner": "Kim" }),
    );
    assert_eq!(send(&items, codes, json!([stricter]))?, conflict);
    Ok(())
}

#[test]
fn a_new_value_needs_its_old_value() -> TestResult {
    let codes = after_number();
    let now = json!({ "owner": "Kim", "length": 40, "color": "Red" });
    let result = send(
        &layout(codes)?,
        codes,
        json!([change(BOXCAR, &json!({ "color": "" }), &now)]),
    )?;
    let message = "`was` has no old value for `length`".to_owned();
    assert_eq!(result, refused(ChangeProblem::BadValues { message }));
    Ok(())
}

#[test]
fn only_a_known_car_can_change() -> TestResult {
    let codes = after_number();
    let items = layout(codes)?;
    let (was, now) = (json!({ "owner": "" }), json!({ "owner": "Kim" }));
    let result = send(&items, codes, json!([change(NEW, &was, &now)]))?;
    assert_eq!(result, refused(ChangeProblem::NoSuchItem));

    for id in [ENGINE, ROSTER_ENTRY] {
        let result = send(&items, codes, json!([change(id, &was, &now)]))?;
        assert_eq!(result, refused(ChangeProblem::NotACar));
    }

    for (id, road, number) in [(BOXCAR, "SP", "1"), (ENGINE, "CNW", "12")] {
        let now = json!({ "road_name": road, "road_number": number });
        let result = send(&items, codes, json!([add(id, &now)]))?;
        assert_eq!(result, refused(ChangeProblem::IdInUse));
    }

    Ok(())
}

#[test]
fn a_label_code_belongs_to_one_item() -> TestResult {
    let item = BOXCAR.parse()?;

    for codes in [after_number(), in_comment()] {
        let now = json!({ "road_name": "SP", "road_number": "1", "label_code": "0042" });
        check_refused(codes, &now, ChangeProblem::CodeInUse { item })?;
        let relabel = change(
            HOPPER,
            &json!({ "label_code": "0043" }),
            &json!({ "label_code": "0042" }),
        );
        let result = send(&layout(codes)?, codes, json!([relabel]))?;
        assert_eq!(result, refused(ChangeProblem::CodeInUse { item }));
    }

    Ok(())
}

// See INV-44 in `docs/requirements/inventory.md`.
#[test]
fn cars_without_a_road_number_are_never_repeats() -> TestResult {
    let codes = after_number();

    for now in [json!({}), json!({ "road_name": "ATSF" })] {
        let result = send(
            &layout(codes)?,
            codes,
            json!([add(NEW, &now), add(NEWER, &now)]),
        )?;
        assert_eq!(changed(result)?.len(), 2, "{now}");
    }

    Ok(())
}

// A layout can already have a repeated code (INV-44). Its cars can still
// change.
#[test]
fn a_repeated_code_does_not_stop_other_changes() -> TestResult {
    let codes = after_number();
    let mut items = layout(codes)?;
    items.insert(
        NEW.parse()?,
        item(RecordType::Car, codes, "SP", "7", "0042"),
    );
    let give_owner = change(NEW, &json!({ "owner": "" }), &json!({ "owner": "Kim" }));
    let clear_code = change(
        NEW,
        &json!({ "label_code": "0042" }),
        &json!({ "label_code": "" }),
    );
    changed(send(&items, codes, json!([give_owner, clear_code]))?)?;
    Ok(())
}

#[test]
fn a_label_code_has_the_form_that_the_layout_uses() -> TestResult {
    let digits = NonZeroU8::new(4).ok_or("4 is not zero")?;

    for codes in [after_number(), in_comment()] {
        for code in ["42", "00442", "A042", "0044-1"] {
            let now = json!({ "road_number": "1", "label_code": code });
            check_refused(codes, &now, ChangeProblem::BadLabelCode { digits })?;
        }
    }

    let now = json!({ "road_number": "1", "label_code": "0044" });
    check_refused(LabelCodes::Unused, &now, ChangeProblem::LabelCodesNotUsed)
}

#[test]
fn a_value_that_reads_as_a_code_is_refused() -> TestResult {
    let refusal = ChangeProblem::ReadsAsLabelCode;

    for now in [
        json!({ "road_number": "12-0044" }),
        json!({ "road_number": "12-0044", "label_code": "0045" }),
        json!({ "road_number": "12-0044-A", "label_code": "0045" }),
        json!({ "road_number": "12-0045", "label_code": "0045" }),
    ] {
        check_refused(after_number(), &now, refusal.clone())?;
    }

    let now = json!({ "comment": "1957 paint" });
    check_refused(in_comment(), &now, refusal.clone())?;
    let change = change(
        BOXCAR,
        &json!({ "road_number": "12345" }),
        &json!({ "road_number": "12-0044" }),
    );
    let result = send(&layout(after_number())?, after_number(), json!([change]))?;
    assert_eq!(result, refused(refusal));
    // With these settings, `1957 paint` and `12-0044` have no code.
    added_number(
        in_comment(),
        &json!({ "comment": "1957 paint", "label_code": "0044" }),
    )?;
    added_number(after_number(), &json!({ "comment": "1957 paint" }))?;
    added_number(in_comment(), &json!({ "road_number": "12-0044" }))?;
    Ok(())
}

#[test]
fn a_value_that_reads_as_a_code_at_another_place_is_refused() -> TestResult {
    let bare_code = json!({ "comment": "0042 paint" });
    let year = json!({ "road_number": "9", "label_code": "0045", "comment": "1957 paint" });
    let numbered = json!({ "road_number": "12-0044" });
    let both = json!({ "road_number": "12-0044", "label_code": "0045" });

    for (layout_codes, place_codes, now) in [
        (after_number(), in_comment(), &bare_code),
        (after_number(), in_comment(), &year),
        (LabelCodes::Unused, in_comment(), &bare_code),
        (in_comment(), after_number(), &numbered),
        (in_comment(), after_number(), &both),
        (LabelCodes::Unused, after_number(), &numbered),
    ] {
        let result = add_with_two_settings(layout_codes, place_codes, now)?;
        assert_eq!(result, refused(ChangeProblem::ReadsAsLabelCode), "{now}");
    }

    let plain = json!({ "road_number": "9", "label_code": "0045", "comment": "Runs well" });
    changed(add_with_two_settings(after_number(), in_comment(), &plain)?)?;
    changed(add_with_two_settings(in_comment(), after_number(), &plain)?)?;
    Ok(())
}

// Adds a car to a layout where one place has its own setting for label codes.
fn add_with_two_settings(
    layout_codes: LabelCodes,
    place_codes: LabelCodes,
    now: &Value,
) -> Result<ChangesResult, Box<dyn Error>> {
    let mut settings = settings(layout_codes);
    let place = PlaceSettings {
        label_codes: Some(place_codes),
        ..PlaceSettings::default()
    };
    settings.places.insert("4".into(), place);
    let changes: Vec<CarChange> = serde_json::from_value(json!([add(NEW, now)]))?;
    Ok(apply_changes(
        &BTreeMap::new(),
        &settings,
        &MadeUpLimits,
        &changes,
    ))
}

#[test]
fn a_car_in_a_set_keeps_its_item_number() -> TestResult {
    let codes = after_number();
    let id = NEW.parse()?;
    let mut car = item(RecordType::Car, codes, "SP", "7", "0044");
    car.item_number = "1".into();
    let items = BTreeMap::from([(id, car)]);

    for (code, expected) in [("0045", "7-0045-1"), ("", "7")] {
        let relabel = change(
            NEW,
            &json!({ "label_code": "0044" }),
            &json!({ "label_code": code }),
        );
        let result = changed(send(&items, codes, json!([relabel]))?)?;
        let car = result.get(&id).ok_or("the car did not change")?;
        assert_eq!(car.full_road_number(), expected);
    }

    // In `7-0044-0044`, the last part would be read as the item number.
    let misread = json!({ "road_number": "7-0044", "label_code": "0044" });
    check_refused(codes, &misread, ChangeProblem::ReadsAsLabelCode)
}

// The road CN with the number W12 makes the word CNW12. The road CNW with the
// number 12 makes the same word (INV-14).
#[test]
fn two_items_cannot_have_the_same_road_and_number_joined() -> TestResult {
    for (road, number, item) in [
        ("CNW", "12", ENGINE),
        ("CN", "W12", ENGINE),
        ("ATSF", "12345", BOXCAR),
    ] {
        let item = item.parse()?;
        let now = json!({ "road_name": road, "road_number": number });
        check_refused(
            LabelCodes::Unused,
            &now,
            ChangeProblem::RoadNumberInUse { item },
        )?;
    }

    let codes = LabelCodes::Unused;
    let new_road = change(
        HOPPER,
        &json!({ "road_name": "ATSF", "road_number": "12346" }),
        &json!({ "road_name": "CNW", "road_number": "12" }),
    );
    let result = send(&layout(codes)?, codes, json!([new_road]))?;
    assert_eq!(
        result,
        refused(ChangeProblem::RoadNumberInUse {
            item: ENGINE.parse()?
        })
    );
    let mut items = layout(codes)?;
    items.insert(NEW.parse()?, item(RecordType::Car, codes, "SP", "12", ""));
    let new_road_only = change(
        NEW,
        &json!({ "road_name": "SP" }),
        &json!({ "road_name": "CNW" }),
    );
    let result = send(&items, codes, json!([new_road_only]))?;
    assert_eq!(
        result,
        refused(ChangeProblem::RoadNumberInUse {
            item: ENGINE.parse()?
        })
    );
    // The roster entry has no equipment record.
    added_number(codes, &json!({ "road_name": "UP", "road_number": "844" }))?;
    Ok(())
}

// Without the code, the car would have the same full road number as the new
// car.
#[test]
fn clearing_a_code_can_make_two_road_numbers_the_same() -> TestResult {
    let codes = after_number();
    let plain = add(NEW, &json!({ "road_name": "ATSF", "road_number": "12345" }));
    let clear = change(
        BOXCAR,
        &json!({ "label_code": "0042" }),
        &json!({ "label_code": "" }),
    );
    let result = send(&layout(codes)?, codes, json!([plain, clear]))?;
    let problem = ChangeProblem::RoadNumberInUse { item: NEW.parse()? };
    assert_eq!(
        result,
        ChangesResult::Problems(BTreeMap::from([(1, problem)]))
    );
    Ok(())
}

#[test]
fn each_change_sees_the_changes_before_it() -> TestResult {
    let codes = after_number();
    let new_car = add(
        NEW,
        &json!({ "road_name": "SP", "road_number": "7", "label_code": "0044" }),
    );
    let relabel = change(
        NEW,
        &json!({ "label_code": "0044" }),
        &json!({ "label_code": "0045" }),
    );
    let next_car = add(
        NEWER,
        &json!({ "road_name": "SP", "road_number": "7", "label_code": "0044" }),
    );
    let same_values = change(BOXCAR, &json!({ "owner": "Sam" }), &json!({ "owner": "" }));
    let items = changed(send(
        &layout(codes)?,
        codes,
        json!([new_car, same_values, relabel, next_car]),
    )?)?;
    let codes: Vec<_> = items
        .values()
        .map(|item| item.values.label_code.as_str())
        .collect();
    assert_eq!(codes, ["0045", "0044"]);
    Ok(())
}

#[test]
fn one_problem_stops_every_change_and_each_problem_is_listed() -> TestResult {
    let codes = after_number();
    let good = add(NEW, &json!({ "road_name": "SP", "road_number": "7" }));
    let missing = change(NEWER, &json!({}), &json!({}));
    let bad_number = change(
        BOXCAR,
        &json!({ "road_number": "12345" }),
        &json!({ "road_number": "12-0045" }),
    );
    let result = send(&layout(codes)?, codes, json!([missing, good, bad_number]))?;
    let problems = BTreeMap::from([
        (0, ChangeProblem::NoSuchItem),
        (2, ChangeProblem::ReadsAsLabelCode),
    ]);
    assert_eq!(result, ChangesResult::Problems(problems));
    Ok(())
}

#[test]
fn a_value_that_a_car_cannot_have_is_refused() -> TestResult {
    let codes = after_number();
    let items = layout(codes)?;
    let old = json!({ "label_code": "0042", "length": 0 });

    for (was, now, expected) in [
        (json!({ "price": "" }), json!({ "price": "5" }), "`price`"),
        (json!({ "price": "" }), json!({}), "`price`"),
        (old.clone(), json!({ "label_code": null }), "null"),
        (old.clone(), json!({ "length": "40" }), "\"40\""),
        (old, json!({ "length": -1 }), "`-1`"),
    ] {
        let result = send(&items, codes, json!([change(BOXCAR, &was, &now)]))?;
        let ChangesResult::Problems(problems) = result else {
            return Err(format!("{now} was accepted").into());
        };
        let Some(ChangeProblem::BadValues { message }) = problems.get(&0) else {
            return Err(format!("{problems:?}").into());
        };
        assert!(message.contains(expected), "{message}");
    }

    Ok(())
}

fn refused_values(fields: &[&str]) -> ChangesResult {
    let fields = fields.iter().map(|field| (*field).to_owned()).collect();
    refused(ChangeProblem::RefusedValues { fields })
}

#[test]
fn a_value_that_the_program_of_the_layout_refuses() -> TestResult {
    let codes = after_number();
    let items = layout(codes)?;
    let long = json!({ "road_number": "1234567890123", "weight": "heavy" });
    let result = send(&items, codes, json!([add(NEW, &long)]))?;
    assert_eq!(result, refused_values(&["road_number", "weight"]));

    let was = json!({ "weight": "" });
    let now = json!({ "weight": "heavy" });
    let result = send(&items, codes, json!([change(BOXCAR, &was, &now)]))?;
    assert_eq!(result, refused_values(&["weight"]));
    Ok(())
}

#[test]
fn a_label_code_can_make_the_road_number_too_long() -> TestResult {
    let codes = after_number();
    let id = NEW.parse()?;
    let items = BTreeMap::from([(id, item(RecordType::Car, codes, "SP", "12345678", ""))]);
    let give = change(
        NEW,
        &json!({ "label_code": "" }),
        &json!({ "label_code": "0099" }),
    );
    let result = send(&items, codes, json!([give]))?;
    assert_eq!(result, refused_values(&["road_number"]));
    Ok(())
}

#[test]
fn an_old_value_that_the_program_refuses_can_stay() -> TestResult {
    let codes = after_number();
    let id = NEW.parse()?;
    let mut car = item(RecordType::Car, codes, "SP", "1234567890123", "");
    car.values.weight = "heavy".into();
    let items = BTreeMap::from([(id, car.clone())]);
    let paint = change(NEW, &json!({ "color": "" }), &json!({ "color": "Red" }));
    let result = send(&items, codes, json!([paint]))?;
    car.values.color = "Red".into();
    assert_eq!(changed(result)?, BTreeMap::from([(id, car)]));
    Ok(())
}

#[test]
fn a_change_with_an_unknown_field_cannot_be_read() {
    for bad in [
        add(NEW, &json!({ "price": "5" })),
        add(NEW, &json!({ "label_code": null })),
        json!({ "type": "equipment/add_car", "record": NEW, "now": {}, "was": {} }),
        json!({ "type": "equipment/change_item", "record": BOXCAR, "now": {} }),
        json!({ "type": "equipment/paint_car", "record": BOXCAR, "now": {} }),
    ] {
        let read = serde_json::from_value::<CarChange>(bad.clone());
        assert!(read.is_err(), "{bad}");
    }
}

#[test]
fn a_change_is_written_as_it_was_read() -> TestResult {
    let sent = change(
        BOXCAR,
        &json!({ "label_code": "0042" }),
        &json!({ "label_code": "" }),
    );
    let read: CarChange = serde_json::from_value(sent.clone())?;
    assert_eq!(serde_json::to_value(read)?, sent);
    let refusal = ChangeProblem::CodeInUse {
        item: BOXCAR.parse()?,
    };
    assert_eq!(
        serde_json::to_value(refusal)?,
        json!({ "reason": "code_in_use", "item": BOXCAR })
    );
    Ok(())
}
