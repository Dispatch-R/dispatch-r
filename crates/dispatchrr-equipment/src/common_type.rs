//! Lists the types of cars and locomotives that Dispatch-R can name in each of
//! its languages. The code that reads another program's files looks up each of
//! that program's types in this list.

use serde::{Deserialize, Serialize};

/// A type of car or locomotive that many layouts have. The name of each type is
/// in this crate's text files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommonType {
    /// A car for baggage.
    BaggageCar,
    /// An enclosed car with doors in its sides.
    Boxcar,
    /// A flatcar with a wall at each end.
    BulkheadFlatcar,
    /// The crew's car at the end of a freight train.
    Caboose,
    /// A hopper for cement.
    CementHopper,
    /// A hopper for chemicals.
    ChemicalHopper,
    /// A car for coal. It may be a hopper or a gondola.
    CoalCar,
    /// A hopper for coal.
    CoalHopper,
    /// A car for coils of steel.
    CoilCar,
    /// A coal hopper that always runs empty.
    EmptyCoalHopper,
    /// An open car with a flat floor and no sides.
    Flatcar,
    /// A tank car for food.
    FoodTankCar,
    /// A tank car for gas.
    GasTankCar,
    /// An open car with low sides.
    Gondola,
    /// A hopper for grain.
    GrainHopper,
    /// A car that empties through doors in its floor.
    Hopper,
    /// A reefer cooled by ice.
    IceReefer,
    /// A tank car for kerosene.
    KeroseneTankCar,
    /// A flatcar for logs.
    LogFlatcar,
    /// A bulkhead flatcar for lumber.
    LumberBulkheadFlatcar,
    /// A flatcar for lumber.
    LumberFlatcar,
    /// A boxcar for track work.
    MaintenanceOfWayBoxcar,
    /// A car for track work.
    MaintenanceOfWayCar,
    /// A reefer with a cooling machine.
    MechanicalReefer,
    /// A tank car for oil.
    OilTankCar,
    /// A bulkhead flatcar for paper.
    PaperBulkheadFlatcar,
    /// Any car that carries people.
    PassengerCar,
    /// A refrigerator car.
    Reefer,
    /// A hopper for sand.
    SandHopper,
    /// A gondola for scrap metal.
    ScrapGondola,
    /// A car for livestock.
    StockCar,
    /// A flatcar for truck trailers.
    TrailerFlatcar,
    /// A tank car for vegetable oil.
    VegetableOilTankCar,
    /// A diesel locomotive.
    Diesel,
    /// A steam locomotive for both freight and passenger trains.
    DualServiceSteam,
    /// An electric locomotive.
    Electric,
    /// A gas turbine locomotive.
    GasTurbine,
    /// A heavy steam locomotive.
    HeavySteam,
    /// A light steam locomotive.
    LightSteam,
    /// Any locomotive.
    Locomotive,
    /// A steam locomotive for passenger trains.
    PassengerSteam,
    /// A steam locomotive.
    Steam,
    /// A locomotive for switching cars.
    Switcher,
}
