//! Measures the work it takes to read the files of a large railroad. The files
//! are in `tests/layouts/mega.jmri`, and each benchmark reads one of them.
//! [Gungraun](https://github.com/gungraun/gungraun) counts the instructions
//! that the processor runs to read the file. A slow or busy computer gives
//! almost the same count as a fast one.
#![expect(
    missing_docs,
    reason = "Gungraun's macros make public items without doc comments"
)]

#[path = "../../../tools/bench-limits/at_most.rs"]
mod limits;

use gungraun::prelude::*;
use jmri_records::{
    Car, Location, Locomotive, RecordFileError, RollingStockList, RosterEntry, read_cars,
    read_locations, read_locomotives, read_roster,
};
use limits::at_most;

const LOCATIONS: &[u8] =
    include_bytes!("../tests/layouts/mega.jmri/operations/OperationsLocationRoster.xml");
const CARS: &[u8] = include_bytes!("../tests/layouts/mega.jmri/operations/OperationsCarRoster.xml");
const LOCOMOTIVES: &[u8] =
    include_bytes!("../tests/layouts/mega.jmri/operations/OperationsEngineRoster.xml");
const ROSTER: &[u8] = include_bytes!("../tests/layouts/mega.jmri/roster.xml");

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

library_benchmark_group!(name = readers; benchmarks = cars, locomotives, locations, roster);
main!(library_benchmark_groups = readers);
