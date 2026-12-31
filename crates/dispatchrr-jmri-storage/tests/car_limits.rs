//! These tests check the limits of [JMRI](https://www.jmri.org/). See "Road
//! numbers that JMRI's windows refuse" in
//! `docs/reference/jmri-inventory-files.md` for the limits.

use dispatchrr_equipment::{CarLimits, CarValues, CommonType};
use dispatchrr_jmri_storage::JmriStorage;

fn refused(car: &CarValues, full_road_number: &str) -> Vec<&'static str> {
    JmriStorage::default().refused_fields(car, full_road_number)
}

#[test]
fn jmri_accepts_an_ordinary_car() {
    let car = CarValues {
        road_name: "ATSF".into(),
        road_number: "12345".into(),
        label_code: "0042".into(),
        type_name: "HopCoal".into(),
        length: 40,
        color: "Red".into(),
        weight: "2.5".into(),
        built: "1957".into(),
        owner: "Kim".into(),
        comment: "Needs a coupler\nand paint".into(),
        ..CarValues::default()
    };
    assert_eq!(refused(&car, "12345-0042"), [""; 0]);
    assert_eq!(refused(&CarValues::default(), ""), [""; 0]);
}

#[test]
fn the_label_code_counts_as_part_of_the_road_number() {
    let car = CarValues {
        road_number: "1234567890A".into(),
        ..CarValues::default()
    };
    assert_eq!(refused(&car, "1234567890A"), ["road_number"]);

    let car = CarValues {
        road_number: "12345678-AB".into(),
        label_code: "0042".into(),
        ..CarValues::default()
    };
    assert_eq!(refused(&car, "12345678-AB-0042"), ["road_number"]);
}

#[test]
fn a_weight_has_to_be_a_number() {
    let car = CarValues {
        weight: "heavy".into(),
        ..CarValues::default()
    };
    assert_eq!(refused(&car, ""), ["weight"]);
}

#[test]
fn no_text_can_have_a_character_that_xml_forbids() {
    let bad = "a\u{1}b";
    let car = CarValues {
        road_name: bad.into(),
        road_number: bad.into(),
        label_code: bad.into(),
        type_name: bad.into(),
        length: 40,
        color: bad.into(),
        weight: bad.into(),
        built: bad.into(),
        owner: bad.into(),
        comment: bad.into(),
        ..CarValues::default()
    };
    let mut fields = refused(&car, bad);
    fields.sort_unstable();
    assert_eq!(
        fields,
        [
            "built",
            "color",
            "comment",
            "label_code",
            "owner",
            "road_name",
            "road_number",
            "type_name",
            "weight",
        ]
    );
}

#[test]
fn a_type_that_jmri_knows_has_a_common_type() {
    let storage = JmriStorage::default();
    assert_eq!(storage.common_type("Boxcar"), Some(CommonType::Boxcar));
    assert_eq!(storage.common_type("My own type"), None);
}
