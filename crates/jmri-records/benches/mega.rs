//! Measures the work it takes to read and edit the files of a large railroad.
//! The files are in `tests/layouts/mega.jmri`. Each benchmark that edits a file
//! adds, changes, or deletes 1,000 entries at once.
//! [Gungraun](https://github.com/gungraun/gungraun) counts the instructions
//! that the processor runs. A slow or busy computer gives almost the same count
//! as a fast one.
#![expect(
    missing_docs,
    reason = "Gungraun's macros make public items without doc comments"
)]

use gungraun::prelude::*;
use gungraun::{Callgrind, EventKind};
use jmri_records::{
    Car, CarChange, CarDetails, CarEditError, Location, Locomotive, LocomotiveEditError,
    LocomotiveFiles, NewCar, NewLocomotive, RecordFileError, RollingStock, RollingStockList,
    RosterEntry, add_cars, add_locomotives, change_cars, delete_cars, read_cars, read_locations,
    read_locomotives, read_roster,
};

const LOCATIONS: &[u8] =
    include_bytes!("../tests/layouts/mega.jmri/operations/OperationsLocationRoster.xml");
const CARS: &[u8] = include_bytes!("../tests/layouts/mega.jmri/operations/OperationsCarRoster.xml");
const LOCOMOTIVES: &[u8] =
    include_bytes!("../tests/layouts/mega.jmri/operations/OperationsEngineRoster.xml");
const ROSTER: &[u8] = include_bytes!("../tests/layouts/mega.jmri/roster.xml");

const ENTRIES_PER_EDIT: usize = 1_000;

/// [JMRI](https://www.jmri.org/) gives HO scale the number 6.
const HO_SCALE: u32 = 6;

/// Fails a benchmark that runs more instructions than its limit. The limit is
/// in millions. A new compiler can change the number of instructions a little.
/// The limits below leave about 25% to spare.
fn at_most(million_instructions: u64) -> LibraryBenchmarkConfig {
    let mut callgrind = Callgrind::default();
    callgrind.hard_limits([(EventKind::Ir, million_instructions * 1_000_000)]);
    let mut config = LibraryBenchmarkConfig::default();
    config.tool(callgrind);
    config
}

#[library_benchmark(config = at_most(560))]
fn cars() -> Result<RollingStockList<Car>, RecordFileError> {
    read_cars(CARS)
}

#[library_benchmark(config = at_most(200))]
fn locomotives() -> Result<RollingStockList<Locomotive>, RecordFileError> {
    read_locomotives(LOCOMOTIVES)
}

#[library_benchmark(config = at_most(50))]
fn locations() -> Result<Vec<Location>, RecordFileError> {
    read_locations(LOCATIONS)
}

#[library_benchmark(config = at_most(410))]
fn roster() -> Result<Vec<RosterEntry>, RecordFileError> {
    read_roster(ROSTER)
}

/// Makes up cars or locomotives. Some belong near the start of the file, some
/// in the middle, and some near the end.
fn new_rolling_stock() -> impl Iterator<Item = RollingStock> {
    let roads = ["AZZ", "GZZ", "NZZ", "UZZ"].into_iter().cycle();

    (0..ENTRIES_PER_EDIT)
        .zip(roads)
        .map(|(number, road)| RollingStock {
            road_name: road.to_owned(),
            road_number: number.to_string(),
            type_name: "Boxcar".to_owned(),
            length: Some(40),
            ..RollingStock::default()
        })
}

fn new_cars() -> Vec<NewCar<'static>> {
    new_rolling_stock()
        .map(|common| NewCar {
            common,
            weight: "2.5",
            ..NewCar::default()
        })
        .collect()
}

fn new_locomotives() -> Vec<NewLocomotive<'static>> {
    new_rolling_stock()
        .map(|common| NewLocomotive {
            common: RollingStock {
                // The model in the file gives the type and the length.
                type_name: String::new(),
                length: None,
                ..common
            },
            model: "SD45",
            ..NewLocomotive::default()
        })
        .collect()
}

/// Picks cars from every part of the car file.
#[expect(
    clippy::unwrap_used,
    reason = "without the cars, the benchmark would measure nothing"
)]
fn some_cars() -> Vec<Car> {
    let cars = read_cars(CARS).unwrap().entries;
    let step = cars.len() / ENTRIES_PER_EDIT;
    cars.into_iter()
        .step_by(step)
        .take(ENTRIES_PER_EDIT)
        .collect()
}

fn new_comments() -> Vec<(CarDetails, CarDetails)> {
    let with_comment = |car: &Car| {
        let before = CarDetails::from(car);
        let mut after = before.clone();
        "Needs new couplers".clone_into(&mut after.common.comment);
        (before, after)
    };
    some_cars().iter().map(with_comment).collect()
}

fn keys() -> Vec<String> {
    some_cars().iter().map(|car| car.common.key()).collect()
}

#[library_benchmark(config = at_most(950))]
#[bench::spread_out(new_cars())]
fn adding_cars(cars: Vec<NewCar<'_>>) -> Result<String, CarEditError> {
    add_cars(CARS, HO_SCALE, &cars)
}

#[library_benchmark(config = at_most(1_030))]
#[bench::spread_out(new_comments())]
fn changing_cars(cars: Vec<(CarDetails, CarDetails)>) -> Result<String, CarEditError> {
    let changes: Vec<_> = cars
        .iter()
        .map(|(before, after)| CarChange { before, after })
        .collect();
    change_cars(CARS, &changes)
}

#[library_benchmark(config = at_most(880))]
#[bench::spread_out(keys())]
fn deleting_cars(keys: Vec<String>) -> Result<String, CarEditError> {
    let keys: Vec<_> = keys.iter().map(String::as_str).collect();
    delete_cars(CARS, &keys)
}

#[library_benchmark(config = at_most(1_190))]
#[bench::spread_out(new_locomotives())]
fn adding_locomotives(
    locomotives: Vec<NewLocomotive<'_>>,
) -> Result<LocomotiveFiles, LocomotiveEditError> {
    add_locomotives(LOCOMOTIVES, CARS, &locomotives)
}

library_benchmark_group!(name = readers; benchmarks = cars, locomotives, locations, roster);
library_benchmark_group!(
    name = editors;
    benchmarks = adding_cars, changing_cars, deleting_cars, adding_locomotives
);
main!(library_benchmark_groups = readers, editors);
