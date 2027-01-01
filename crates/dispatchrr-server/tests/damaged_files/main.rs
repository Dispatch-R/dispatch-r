//! These tests give random and damaged files to the functions that read saved
//! files. A power loss, a full disk, or a failing network share can damage a
//! file.
//!
//! Each run gets the same random files, because `.cargo/config.toml` sets
//! `PROPTEST_RNG_SEED`. Every night, a job on [GitHub](https://github.com/)
//! runs the tests with new random files. If a test fails, the test prints the
//! smallest failing damage that it found. The test also saves the random seed
//! in the folder `proptest-regressions` (beside this folder). To repeat the
//! failure, run the test again. The next run tries the saved seed first.
//!
//! If the test failed on another computer, copy the line that starts with `cc`
//! from the output. For a test in `main.rs`, put the line into
//! `proptest-regressions/main.txt`. For a test in `database.rs`, put it into
//! `proptest-regressions/database.txt`. Commit that file together with your
//! fix.

mod damage;
mod database;
mod readers;
mod time_limit;

use std::error::Error;
use std::fs;

use dispatchrr_server_shell::running_mark::RunningMark;
use jmri_records::{NewCar, Place, RollingStock, add_cars, read_cars};
use proptest::collection::vec;
use proptest::prelude::*;
use tempfile::tempdir;

use damage::{Damage, damaged};
use readers::{CAR_FILE, finish, readers};
use time_limit::{CASE_LIMIT, in_time};

/// Each test runs in a process of its own. If the test crashes, the test fails.
/// If the test computer freezes for a few seconds, `in_time` does the work
/// again. The limits are in `time_limit.rs`.
fn settings(cases: u32) -> ProptestConfig {
    ProptestConfig {
        fork: true,
        timeout: CASE_LIMIT,
        // After a failure, proptest runs up to this many more cases to find
        // smaller damage. A case can take as long as `CASE_LIMIT`.
        max_shrink_iters: 50,
        ..ProptestConfig::with_cases(cases)
    }
}

/// If a reader returns an error, the error needs a message.
fn check_answer(answer: readers::Answer) -> Result<(), TestCaseError> {
    if let Err(error) = answer {
        prop_assert_ne!(error.to_string(), "");
    }

    Ok(())
}

proptest! {
    #![proptest_config(settings(10_000))]

    #[test]
    fn a_damaged_file_never_stops_the_program(
        reader in prop::sample::select(readers()),
        damage in vec(any::<Damage>(), 1..4),
    ) {
        let contents = damaged(reader.example, &damage);
        check_answer(in_time(|| (reader.read)(&contents))?)?;
    }
}

proptest! {
    #![proptest_config(settings(500))]

    #[test]
    fn random_bytes_never_stop_the_program(
        reader in prop::sample::select(readers()),
        contents in vec(any::<u8>(), 0..300),
    ) {
        check_answer(in_time(|| (reader.read)(&contents))?)?;
    }

    #[test]
    fn a_new_car_is_read_back_as_it_was(common in car()) {
        let new = NewCar { common, ..NewCar::default() };
        let scale = 2;
        let text = in_time(|| add_cars(CAR_FILE, scale, std::slice::from_ref(&new)))??;
        let cars = in_time(|| read_cars(text.as_bytes()))??;

        prop_assert!(cars.entries.iter().any(|car| car.common == new.common), "{}", text);
    }
}

#[test]
fn every_example_can_be_read() -> Result<(), String> {
    for reader in readers() {
        (reader.read)(reader.example).map_err(|error| format!("{reader:?}: {error}"))?;
    }

    Ok(())
}

// If the test's folder looks like a network share, `claim` waits five seconds.
// The test claims the mark once and then damages it many times. For that
// reason, the test runs without a separate process and without a timeout.
#[test]
fn a_damaged_running_mark_never_stops_the_program() -> Result<(), Box<dyn Error>> {
    let folder = tempdir()?;
    let mark = RunningMark::claim(folder.path())?;
    let file = folder.path().join("running.json");
    let example = fs::read(&file)?;

    for length in 0..example.len() {
        fs::write(&file, &example[..length])?;
        assert!(mark.check().is_err(), "accepted {length} bytes");
    }

    proptest!(ProptestConfig::with_cases(500), |(damage in vec(any::<Damage>(), 1..4))| {
        fs::write(&file, damaged(&example, &damage))?;
        check_answer(finish(mark.check()))?;
    });

    Ok(())
}

/// If a reader accepted half of a car file, the cars in the other half would
/// look deleted.
#[test]
fn a_file_that_ends_too_early_is_refused() {
    for reader in readers().into_iter().filter(|reader| reader.has_an_end) {
        for length in 0..reader.example.trim_ascii_end().len() {
            let answer = (reader.read)(&reader.example[..length]);
            assert!(
                answer.is_err(),
                "{reader:?} accepted a file that ends after {length} bytes"
            );
        }
    }
}

/// Makes up to eight characters that XML allows.
const TEXT: &str = "[\t\n\r -\u{D7FF}\u{E000}-\u{FFFD}\u{10000}-\u{10FFFF}]{0,8}";

prop_compose! {
    fn car()(
        [road_name, road_number, type_name, color, built, owner, comment] in [TEXT; 7],
        length in any::<u32>(),
        place in prop::option::of(("[0-9]{1,3}", prop::option::of("[0-9]{1,3}s[0-9]{1,3}"))),
        location_unknown in any::<bool>(),
        out_of_service in any::<bool>(),
    ) -> RollingStock {
        RollingStock {
            road_name,
            road_number,
            type_name,
            length: Some(length),
            color,
            built,
            owner,
            comment,
            place: place.map(|(location_id, track_id)| Place { location_id, track_id }),
            location_unknown,
            out_of_service,
        }
    }
}
