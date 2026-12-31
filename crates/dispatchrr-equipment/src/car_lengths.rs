//! Lists the lengths by which people name real North American cars, such as a
//! 50-foot boxcar. The form for a new car can offer these lengths.
//!
//! The body of a real freight car is often a few feet longer than the length in
//! its name. The 85 feet of a passenger car usually include the couplers. The
//! body of a passenger car is then a few feet shorter. If a person needs the
//! exact length, they have to measure the model.

use crate::CommonType;

/// The home program gives the length of a car in one of these units. Both units
/// give the length of the real car.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LengthUnit {
    /// The length is in scale feet.
    Feet,
    /// The length is in scale meters.
    Meters,
}

impl LengthUnit {
    fn convert_feet(self, feet: u16) -> u32 {
        match self {
            Self::Feet => feet.into(),
            // One foot is 0.3048 meters. The home program stores only whole
            // numbers, and this line rounds to the nearest one.
            Self::Meters => (u32::from(feet) * 3048 + 5000) / 10_000,
        }
    }
}

// If a person made up the type of the car, `common_lengths` returns this list.
const ANY_CAR: &[u16] = &[40, 50, 60, 70, 85];

/// Returns the usual one of the common lengths for this type. For a locomotive,
/// the answer is `None`.
// TODO: Add the usual lengths of locomotives, because INV-22 asks for them.
pub fn usual_length(car_type: CommonType, unit: LengthUnit) -> Option<u32> {
    let (usual, _) = lengths_in_feet(car_type)?;
    Some(unit.convert_feet(usual))
}

/// Lists the lengths that cars of this type often have, from short to long. The
/// usual length is one of them. If `car_type` is `None`, the list has the most
/// common lengths of all cars. For a locomotive, the list is empty.
pub fn common_lengths(car_type: Option<CommonType>, unit: LengthUnit) -> Vec<u32> {
    let feet = match car_type.map(lengths_in_feet) {
        None => ANY_CAR,
        Some(Some((_, lengths))) => lengths,
        Some(None) => &[],
    };

    // Different lengths in feet can round to the same number of meters.
    let mut lengths: Vec<_> = feet.iter().map(|feet| unit.convert_feet(*feet)).collect();
    lengths.dedup();
    lengths
}

// Returns the usual length and all the common lengths. For a locomotive, this
// returns `None`.
//
// TODO: Write down the source of each length. Many of the lengths come only
// from general knowledge, and those of a grain hopper are estimates.
fn lengths_in_feet(car_type: CommonType) -> Option<(u16, &'static [u16])> {
    let lengths: (u16, &[u16]) = match car_type {
        CommonType::BaggageCar => (60, &[60, 70, 73, 85]),
        CommonType::PassengerCar => (85, &[60, 70, 80, 85]),
        CommonType::Boxcar | CommonType::MaintenanceOfWayBoxcar => (50, &[40, 50, 60, 86]),
        CommonType::Caboose => (36, &[30, 36]),
        CommonType::CoalCar
        | CommonType::CoalHopper
        | CommonType::EmptyCoalHopper
        | CommonType::Hopper => (55, &[40, 50, 55]),
        CommonType::CementHopper | CommonType::SandHopper => (40, &[40, 50]),
        CommonType::ChemicalHopper | CommonType::GrainHopper => (55, &[40, 50, 55, 60]),
        CommonType::CoilCar => (50, &[40, 50, 60]),
        CommonType::Gondola | CommonType::ScrapGondola => (50, &[40, 50, 52, 65]),
        CommonType::Flatcar | CommonType::LogFlatcar | CommonType::LumberFlatcar => {
            (60, &[40, 50, 60, 89])
        }
        CommonType::BulkheadFlatcar
        | CommonType::LumberBulkheadFlatcar
        | CommonType::PaperBulkheadFlatcar => (60, &[50, 60, 73]),
        CommonType::TrailerFlatcar => (89, &[50, 75, 85, 89]),
        CommonType::Reefer | CommonType::IceReefer => (40, &[40, 50, 57]),
        CommonType::MechanicalReefer => (57, &[50, 57]),
        CommonType::StockCar => (40, &[36, 40]),
        CommonType::FoodTankCar
        | CommonType::GasTankCar
        | CommonType::KeroseneTankCar
        | CommonType::MaintenanceOfWayCar
        | CommonType::OilTankCar
        | CommonType::VegetableOilTankCar => (40, &[40, 50, 60]),
        CommonType::Diesel
        | CommonType::DualServiceSteam
        | CommonType::Electric
        | CommonType::GasTurbine
        | CommonType::HeavySteam
        | CommonType::LightSteam
        | CommonType::Locomotive
        | CommonType::PassengerSteam
        | CommonType::Steam
        | CommonType::Switcher => return None,
    };

    Some(lengths)
}
