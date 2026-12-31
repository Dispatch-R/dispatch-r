//! These tests check the lengths that the form for a new car offers.

use dispatchrr_equipment::CommonType::{
    BaggageCar, Boxcar, Caboose, Diesel, Flatcar, Gondola, GrainHopper, Hopper, OilTankCar,
    PassengerCar, Reefer, StockCar, TrailerFlatcar,
};
use dispatchrr_equipment::LengthUnit::{Feet, Meters};
use dispatchrr_equipment::{CommonType, common_lengths, usual_length};
use serde_json::from_str;

// The names of all the types, as they are in a file.
const CARS: &str = "baggage_car boxcar bulkhead_flatcar caboose cement_hopper chemical_hopper \
    coal_car coal_hopper coil_car empty_coal_hopper flatcar food_tank_car gas_tank_car gondola \
    grain_hopper hopper ice_reefer kerosene_tank_car log_flatcar lumber_bulkhead_flatcar \
    lumber_flatcar maintenance_of_way_boxcar maintenance_of_way_car mechanical_reefer oil_tank_car \
    paper_bulkhead_flatcar passenger_car reefer sand_hopper scrap_gondola stock_car \
    trailer_flatcar vegetable_oil_tank_car";

#[test]
fn a_car_has_the_usual_length_of_its_type() {
    let cars = [
        (BaggageCar, 60),
        (Boxcar, 50),
        (Caboose, 36),
        (Flatcar, 60),
        (Gondola, 50),
        (GrainHopper, 55),
        (Hopper, 55),
        (OilTankCar, 40),
        (PassengerCar, 85),
        (Reefer, 40),
        (StockCar, 40),
        (TrailerFlatcar, 89),
    ];

    for (car, usual) in cars {
        assert_eq!(usual_length(car, Feet), Some(usual), "{car:?}");
    }

    assert_eq!(common_lengths(Some(Boxcar), Feet), [40, 50, 60, 86]);
}

#[test]
fn the_usual_length_is_one_of_the_common_lengths() {
    let names: Vec<_> = CARS.split_whitespace().collect();
    assert_eq!(names.len(), 33);

    for (name, unit) in names.iter().flat_map(|name| [(name, Feet), (name, Meters)]) {
        let car: CommonType = from_str(&format!("\"{name}\"")).unwrap();
        let lengths = common_lengths(Some(car), unit);
        let usual = usual_length(car, unit).unwrap();
        assert!(lengths.contains(&usual), "{name}: {lengths:?}");
        assert!(
            lengths.is_sorted_by(|short, long| short < long),
            "{name}: {lengths:?}"
        );
    }
}

#[test]
fn a_length_in_meters_is_rounded() {
    // 40 feet are 12.19 meters, and 50 feet are 15.24 meters. 60 feet are 18.29
    // meters, and 86 feet are 26.21 meters.
    assert_eq!(common_lengths(Some(Boxcar), Meters), [12, 15, 18, 26]);
    // 36 feet are 10.97 meters.
    assert_eq!(usual_length(Caboose, Meters), Some(11));
}

// A person can make up a type, such as `RPO`.
#[test]
fn a_car_of_an_unknown_type_still_gets_common_lengths() {
    assert_eq!(common_lengths(None, Feet), [40, 50, 60, 70, 85]);
}

#[test]
fn a_locomotive_has_no_length_yet() {
    assert_eq!(usual_length(Diesel, Feet), None);
    assert_eq!(common_lengths(Some(Diesel), Feet), [0; 0]);
}
