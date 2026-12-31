//! This test makes random layouts and random changes to their cars. It checks
//! the road number that each car gets against section 4 of
//! `docs/architecture/0005-inventory.md`. `Case` repeats the rules of that
//! section. The tests in `apply_changes.rs` have a fixed example of each rule,
//! with the expected road number written out.
//!
//! If the test fails, it looks for a small layout that still fails, and it
//! prints that layout and its changes. When you fix the mistake, add a test
//! with the same layout and changes to `apply_changes.rs`.

use std::collections::BTreeMap;

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::{
    CarChange, CarLimits, CarValues, ChangeProblem, CommonType, CopyForm, LabelCodes, RecordType,
};
use dispatchrr_equipment_server::{
    ChangesResult, ItemIds, LayoutPlaces, ListedItem, apply_changes, read_settings,
};
use proptest::collection::{btree_map, vec};
use proptest::prelude::*;
use proptest::sample::select;
use serde_json::json;

type Items = BTreeMap<PermanentId, ListedItem>;

#[derive(Debug)]
struct NoLimits;

impl CarLimits for NoLimits {
    fn refused_fields(&self, _: &CarValues, _: &str) -> Vec<&'static str> {
        Vec::new()
    }

    fn common_type(&self, _: &str) -> Option<CommonType> {
        None
    }
}

fn id() -> impl Strategy<Value = PermanentId> {
    (b'a'..=b'f').prop_filter_map("not an ID", |letter| {
        format!("3m2vhd6pcfs2{}", char::from(letter)).parse().ok()
    })
}

// Makes a car from short lists of roads and numbers. Short lists give many cars
// the same road and number. The road `ATSF` with the number `3150` makes the
// same text as the road `ATSF3` with the number `150`.
fn car() -> impl Strategy<Value = CarValues> {
    let roads = vec!["ATSF", "ATSF3"];
    let numbers = vec![
        "",
        "150",
        "3150",
        "3150-1",
        "3150-2",
        "3150-3",
        "3150-(2)",
        "3150-0042",
        "3150-4207",
    ];
    let codes = vec!["", "", "", "2", "0042", "4207"];

    (select(roads), select(numbers), select(codes)).prop_map(|(road, number, code)| CarValues {
        road_name: road.to_owned(),
        road_number: number.to_owned(),
        label_code: code.to_owned(),
        ..CarValues::default()
    })
}

/// Makes the text of a settings file. If label codes after the road number have
/// one digit, `read_settings` always chooses the form with parentheses.
fn settings_file() -> impl Strategy<Value = String> {
    let label_codes = vec![
        "'none'",
        "{ after_road_number = 1 }",
        "{ after_road_number = 4 }",
        "{ in_comment = 1 }",
        "{ in_comment = 4 }",
    ];
    let copy_numbers = vec!["'plain'", "'parentheses'"];

    (select(label_codes), select(copy_numbers))
        .prop_map(|(codes, copies)| format!("label_codes = {codes}\ncopy_numbers = {copies}\n"))
}

fn record_type() -> impl Strategy<Value = RecordType> {
    prop_oneof![
        4 => Just(RecordType::Car),
        1 => Just(RecordType::Locomotive),
        1 => Just(RecordType::Dcc),
    ]
}

fn joined(item: &ListedItem) -> String {
    item.values.road_name.clone() + &item.full_road_number()
}

fn with_copy(number: &str, copy: u32, form: CopyForm) -> String {
    match form {
        CopyForm::Plain => format!("{number}-{copy}"),
        CopyForm::Parentheses => format!("{number}-({copy})"),
    }
}

/// Splits `3150-2` into `3150` and 2.
fn split_copy(number: &str, form: CopyForm) -> Option<(&str, u32)> {
    let (base, ending) = number.rsplit_once('-')?;
    let copy = ending.trim_matches(['(', ')']).parse().ok()?;
    (with_copy(base, copy, form) == number).then_some((base, copy))
}

/// Finds out whether a typed road number has a label code in it, such as
/// `3150-0042`.
fn has_code(road_number: &str, label_codes: LabelCodes) -> bool {
    let LabelCodes::AfterRoadNumber(digits) = label_codes else {
        return false;
    };
    let is_digit = |letter: char| letter.is_ascii_digit();
    let mut parts = road_number.split('-').skip(1);
    parts.any(|part| part.len() == usize::from(digits.get()) && part.chars().all(is_digit))
}

/// Holds one change to a car and the layout before that change.
struct Case<'a> {
    items: &'a Items,
    form: CopyForm,
    id: PermanentId,
    /// Holds the values that the person typed for the car.
    typed: ListedItem,
}

impl Case<'_> {
    fn before(&self) -> Option<&ListedItem> {
        self.items.get(&self.id)
    }

    // By INV-14 in `docs/requirements/inventory.md`, a car's road number is
    // compared only with the numbers of other cars and of locomotives. A DCC
    // record is neither.
    fn others(&self) -> impl Iterator<Item = &ListedItem> {
        let others = self.items.iter().filter(|(id, _)| **id != self.id);
        others
            .map(|(_, item)| item)
            .filter(|item| item.item_type != RecordType::Dcc)
    }

    fn is_free(&self, number: &str) -> bool {
        let road = &self.typed.values.road_name;
        !self.others().any(|other| {
            let is_same = other.values.road_name == *road && other.values.road_number == number;
            is_same || joined(other) == format!("{road}{number}")
        })
    }

    /// Finds out whether the car keeps the road and number that it had before
    /// the change.
    fn keeps_its_number(&self) -> bool {
        let before = self.before();
        before.is_some_and(|before| joined(before) == joined(&self.typed))
    }

    /// Finds out whether Dispatch-R may choose a copy number for the car.
    fn can_get_copy_number(&self) -> bool {
        let road = &self.typed.values.road_name;
        let number = self.typed.full_road_number();
        let is_copy =
            |text: &str| split_copy(text, self.form).is_some_and(|(base, _)| base == number);

        let has_twin = self.others().any(|other| {
            let is_same_number =
                other.full_road_number() == number || is_copy(&other.values.road_number);
            other.values.road_name == *road && is_same_number
        });
        // The number already ends in a label code or a copy number.
        let has_ending = number != self.typed.values.road_number
            || has_code(&number, self.typed.label_codes)
            || split_copy(&number, self.form).is_some();
        // The person took a copy number off, such as the `-2` of `3150-2`.
        let loses_copy_number = self.before().is_some_and(|before| {
            before.values.road_name == *road && is_copy(&before.values.road_number)
        });

        has_twin
            && !self.keeps_its_number()
            && !has_ending
            && !loses_copy_number
            && !number.is_empty()
    }

    fn check(&self, result: &ChangesResult) -> Result<(), TestCaseError> {
        match result {
            ChangesResult::Unchanged => {
                prop_assert_eq!(self.before(), Some(&self.typed));
            }
            ChangesResult::Changed(changed) => {
                prop_assert_eq!(changed.keys().collect::<Vec<_>>(), [&self.id]);
                self.check_car(&changed[&self.id])?;
            }
            ChangesResult::Problems(problems) => {
                prop_assert_eq!(problems.keys().collect::<Vec<_>>(), [&0]);
                self.check_problem(&problems[&0])?;
            }
        }

        Ok(())
    }

    fn check_car(&self, car: &ListedItem) -> Result<(), TestCaseError> {
        let number = &self.typed.values.road_number;
        let mut expected = self.typed.clone();
        expected
            .values
            .road_number
            .clone_from(&car.values.road_number);
        prop_assert_eq!(car, &expected, "only the road number can differ");
        prop_assert!(!has_code(number, car.label_codes));

        if car.values.road_number == *number {
            let is_only_one = self.others().all(|other| joined(other) != joined(car));
            let has_no_number = car.full_road_number().is_empty();
            prop_assert!(self.keeps_its_number() || is_only_one || has_no_number);
            prop_assert!(!self.can_get_copy_number());
            return Ok(());
        }

        prop_assert!(self.can_get_copy_number());
        // A layout in this test has at most six items. The lowest free copy
        // number is always below 100.
        let lowest = (2..100)
            .map(|copy| with_copy(number, copy, self.form))
            .find(|number| self.is_free(number));
        prop_assert_eq!(Some(&car.values.road_number), lowest.as_ref());
        Ok(())
    }

    fn check_problem(&self, problem: &ChangeProblem) -> Result<(), TestCaseError> {
        let typed = &self.typed;
        let other = |id: &PermanentId| self.items.get(id).filter(|_| *id != self.id);

        match problem {
            ChangeProblem::NotACar => {
                let is_car = |item: &ListedItem| item.item_type == RecordType::Car;
                prop_assert_eq!(self.before().map(is_car), Some(false));
            }
            ChangeProblem::RoadNumberInUse { item } => {
                let is_dcc_record = other(item).map(|item| item.item_type) == Some(RecordType::Dcc);
                prop_assert_eq!(other(item).map(joined), Some(joined(typed)));
                prop_assert!(!is_dcc_record, "a DCC record can have the same number");
                prop_assert!(!self.can_get_copy_number(), "a copy number was possible");
            }
            ChangeProblem::CodeInUse { item } => {
                let code = other(item).map(|item| &item.values.label_code);
                prop_assert_eq!(code, Some(&typed.values.label_code));
                prop_assert_ne!(&typed.values.label_code, "");
            }
            ChangeProblem::LabelCodesNotUsed => {
                prop_assert_eq!(typed.label_codes, LabelCodes::Unused);
                prop_assert_ne!(&typed.values.label_code, "");
            }
            ChangeProblem::BadLabelCode { digits } => {
                prop_assert_ne!(typed.values.label_code.len(), usize::from(digits.get()));
            }
            ChangeProblem::ReadsAsLabelCode => {
                prop_assert!(has_code(&typed.values.road_number, typed.label_codes));
            }
            unexpected => prop_assert!(false, "unexpected problem: {:?}", unexpected),
        }

        Ok(())
    }
}

/// If the layout has the item, the change gives it new values. Otherwise, the
/// change adds a car.
fn change(items: &Items, id: PermanentId, now: &CarValues) -> serde_json::Result<CarChange> {
    let change = match items.get(&id) {
        Some(item) => json!({
            "type": "equipment/change_item", "record": id, "was": item.values, "now": now,
        }),
        None => json!({ "type": "equipment/add_car", "record": id, "now": now }),
    };

    serde_json::from_value(change)
}

proptest! {
    #![proptest_config(ProptestConfig {
        // The failure message shows the whole layout. A saved seed is not
        // needed.
        failure_persistence: None,
        ..ProptestConfig::with_cases(5_000)
    })]

    #[test]
    fn a_car_gets_its_number_or_the_lowest_free_copy_number_or_is_refused(
        settings in settings_file(),
        items in btree_map(id(), (record_type(), car()), 0..6),
        changes in vec((id(), car()), 1..5),
    ) {
        let settings = read_settings(&settings)?;
        let ids = ItemIds::new();
        let places = LayoutPlaces::new(&[], &ids, &settings);
        let new_item = |item_type, values| ListedItem {
            item_type,
            values,
            label_codes: settings.label_codes,
            item_number: String::new(),
        };

        // When Dispatch-R reads a layout, it splits `3150-0042` into the road
        // number and the label code. No item keeps the code in its road number.
        let mut items: Items = items
            .into_iter()
            .map(|(id, (item_type, values))| (id, new_item(item_type, values)))
            .filter(|(_, item)| !has_code(&item.values.road_number, item.label_codes))
            .collect();

        for (id, values) in changes {
            let request = [change(&items, id, &values)?];
            let result = apply_changes(&items, &places, &NoLimits, &request);
            let before = items.get(&id);
            let item_type = before.map_or(RecordType::Car, |item| item.item_type);
            let typed = new_item(item_type, values);

            let form = settings.copy_form;
            Case { items: &items, form, id, typed }.check(&result)?;

            if let ChangesResult::Changed(changed) = result {
                items.extend(changed);
            }
        }
    }
}
