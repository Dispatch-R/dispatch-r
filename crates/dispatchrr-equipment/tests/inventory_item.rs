//! Some locomotives have only an equipment record. Others have only a DCC
//! record. These tests check that we can find both types of locomotive. Other
//! tests read the values of a car.

use std::num::NonZeroU8;

use dispatchrr_equipment::{
    CarValues, CommonDetails, CopyForm, InventoryItem, ItemKeys, ModelDetails, RecordKeys,
    RoadNumber, RoadNumberSettings,
};

fn item(keys: ItemKeys) -> InventoryItem {
    InventoryItem {
        id: None,
        keys,
        dcc_unreadable: false,
        road_number: RoadNumber::with_base(""),
        label_code: None,
        needs_label_code: false,
        place: None,
        role: None,
        shop: None,
        details: ModelDetails::default(),
    }
}

fn equipment_and_dcc() -> RecordKeys {
    RecordKeys::EquipmentAndDcc {
        equipment: "PHW10".to_owned(),
        dcc: "Old 10".to_owned(),
    }
}

#[test]
fn only_a_locomotive_with_one_record_is_unpaired() {
    let key = |text: &str| text.to_owned();
    let cases = [
        (
            ItemKeys::Car(RecordKeys::Equipment(key("PHW300"))),
            None,
            false,
        ),
        (ItemKeys::Car(equipment_and_dcc()), Some("Old 10"), false),
        (
            ItemKeys::Locomotive(RecordKeys::Equipment(key("PHW10"))),
            None,
            true,
        ),
        (
            ItemKeys::Locomotive(RecordKeys::Dcc(key("Old 10"))),
            Some("Old 10"),
            true,
        ),
        (
            ItemKeys::Locomotive(equipment_and_dcc()),
            Some("Old 10"),
            false,
        ),
    ];

    for (keys, dcc_key, unpaired) in cases {
        let item = item(keys);
        assert_eq!(item.dcc_key(), dcc_key);
        assert_eq!(item.is_unpaired(), unpaired);
    }
}

#[test]
fn an_item_is_not_unpaired_if_its_dcc_record_could_not_be_read() {
    let only_equipment = RecordKeys::Equipment("PHW10".to_owned());
    let cases = [
        (ItemKeys::Car(equipment_and_dcc()), Some("Old 10")),
        (ItemKeys::Locomotive(equipment_and_dcc()), Some("Old 10")),
        (ItemKeys::Locomotive(only_equipment), None),
    ];

    for (keys, dcc_key) in cases {
        let item = InventoryItem {
            dcc_unreadable: true,
            ..item(keys)
        };
        assert_eq!(item.dcc_key(), dcc_key);
        assert!(!item.is_unpaired());
    }
}

/// Returns the road number, the label code, and the comment.
fn values_with_code(full_road_number: &str, code: Option<&str>, comment: &str) -> [String; 3] {
    let mut item = item(ItemKeys::Car(RecordKeys::Equipment("PHW300".to_owned())));
    full_road_number.clone_into(&mut item.details.common.full_road_number);
    comment.clone_into(&mut item.details.common.comment);
    item.label_code = code.map(ToOwned::to_owned);
    let four_digits = RoadNumberSettings {
        code_digits: Some(NonZeroU8::MIN.saturating_add(3)),
        copy_form: CopyForm::Plain,
    };
    item.road_number = RoadNumber::read(full_road_number, four_digits);
    let values = item.car_values();
    [values.road_number, values.label_code, values.comment]
}

#[test]
fn the_label_code_is_left_out_of_the_value_that_held_it() {
    let code = Some("0042");
    let after_number = values_with_code("300-0042", code, "0042 is the box");
    assert_eq!(after_number, ["300", "0042", "0042 is the box"]);
    let in_comment = values_with_code("300", code, "0042  Bent step");
    assert_eq!(in_comment, ["300", "0042", "Bent step"]);

    // The code is only in the DCC record.
    for comment in [" Bent step", "00421 miles"] {
        let in_dcc_record = values_with_code("300", code, comment);
        assert_eq!(in_dcc_record, ["300", "0042", comment]);
    }

    let without_code = values_with_code("300-1", None, " 0042");
    assert_eq!(without_code, ["300-1", "", " 0042"]);
}

#[test]
fn a_car_keeps_each_of_its_values() {
    let mut item = item(ItemKeys::Car(RecordKeys::Equipment("ATSF300".to_owned())));
    item.details = ModelDetails {
        common: CommonDetails {
            road_name: "ATSF".to_owned(),
            full_road_number: "300".to_owned(),
            owner: "Sam".to_owned(),
            comment: "Bent step".to_owned(),
            ..CommonDetails::default()
        },
        type_name: "Boxcar".to_owned(),
        color: "Red".to_owned(),
        length: 40,
        weight: "2.5".to_owned(),
        built: "1957".to_owned(),
        ..ModelDetails::default()
    };
    let wanted = CarValues {
        road_name: "ATSF".to_owned(),
        road_number: "300".to_owned(),
        type_name: "Boxcar".to_owned(),
        length: 40,
        color: "Red".to_owned(),
        weight: "2.5".to_owned(),
        built: "1957".to_owned(),
        owner: "Sam".to_owned(),
        comment: "Bent step".to_owned(),
        ..CarValues::default()
    };
    assert_eq!(item.car_values(), wanted);
}
