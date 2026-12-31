//! Finds the values of a car that [JMRI](https://www.jmri.org/) does not
//! accept, and the common type of a car.

use dispatchrr_equipment::{CarLimits, CarValues, CommonType};
use jmri_records::{accepts_road_number, accepts_text, accepts_weight};

use crate::JmriStorage;
use crate::type_names::car_type;

impl CarLimits for JmriStorage {
    fn refused_fields(&self, car: &CarValues, full_road_number: &str) -> Vec<&'static str> {
        // This pattern names every field. If `CarValues` gets a new field, the
        // compiler reports an error on this pattern.
        let CarValues {
            road_name,
            road_number: _,
            label_code,
            type_name,
            length: _,
            color,
            weight,
            built,
            owner,
            comment,
            place: _,
            shop_track: _,
        } = car;

        let texts = [
            ("road_name", road_name),
            ("label_code", label_code),
            ("type_name", type_name),
            ("color", color),
            ("built", built),
            ("owner", owner),
            ("comment", comment),
        ];
        let mut refused = Vec::new();

        if !accepts_road_number(full_road_number) || !accepts_text(full_road_number) {
            refused.push("road_number");
        }

        if !accepts_weight(weight) {
            refused.push("weight");
        }

        let bad_texts = texts.into_iter().filter(|(_, text)| !accepts_text(text));
        refused.extend(bad_texts.map(|(field, _)| field));
        refused
    }

    fn common_type(&self, type_name: &str) -> Option<CommonType> {
        car_type(type_name)
    }
}
