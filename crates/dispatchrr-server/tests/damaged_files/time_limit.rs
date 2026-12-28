//! A damaged file must not make the program compute or wait for a long time.
//! These tests measure how long it takes to read a file, open a database, or
//! add a car.
//!
//! A test computer sometimes freezes for a few seconds. If that happens while a
//! test reads a file, the reading takes too long. It still uses little
//! processor time. In that case, the test reads the same file again.

use std::io;
use std::time::{Duration, Instant};

use cpu_time::ProcessTime;
use proptest::test_runner::TestCaseError;

/// Reading one of the small files in these tests takes a few milliseconds.
const LIMIT: Duration = Duration::from_secs(5);

/// If the same work is too slow this many times, the test fails.
const TRIES: u32 = 3;

/// A damaged file can make a reader run forever. If one case takes longer than
/// this many milliseconds, proptest makes the test fail. This time has to be
/// longer than `TRIES` times `LIMIT`.
pub const STUCK: u32 = 20_000;

/// Does the work and returns its result. Returns an error if the work is too
/// slow.
pub fn in_time<T>(work: impl Fn() -> T) -> Result<T, TestCaseError> {
    let start = Instant::now();
    repeat_if_slow(work, || start.elapsed(), processor_time)
}

fn repeat_if_slow<T>(
    work: impl Fn() -> T,
    clock: impl Fn() -> Duration,
    processor: impl Fn() -> io::Result<Duration>,
) -> Result<T, TestCaseError> {
    for _ in 0..TRIES {
        let (clock_start, processor_start) = (clock(), processor()?);
        let result = work();
        let clock_time = clock().saturating_sub(clock_start);

        if clock_time <= LIMIT {
            return Ok(result);
        }

        let processor_time = processor()?.saturating_sub(processor_start);

        if processor_time > LIMIT {
            let message = format!("the work used {processor_time:?} of processor time");
            return Err(TestCaseError::fail(message));
        }
    }

    let message = format!("the work took longer than {LIMIT:?} in each of {TRIES} tries");
    Err(TestCaseError::fail(message))
}

/// Returns the processor time that the test has used so far.
fn processor_time() -> io::Result<Duration> {
    Ok(ProcessTime::try_now()?.as_duration())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Pretends to do some work. Each pair in `tries` holds the clock time and
    /// the processor time of one try. Both times are in seconds. Returns the
    /// number of the try that gave the result.
    fn try_that_counts(tries: &[(u64, u64)]) -> Result<usize, TestCaseError> {
        let number = Cell::new(0);
        let clock = Cell::new(Duration::ZERO);
        let processor = Cell::new(Duration::ZERO);
        let work = || {
            let (clock_time, processor_time) = tries[number.get()];
            number.set(number.get() + 1);
            clock.set(clock.get() + Duration::from_secs(clock_time));
            processor.set(processor.get() + Duration::from_secs(processor_time));
            number.get()
        };
        repeat_if_slow(work, || clock.get(), || Ok(processor.get()))
    }

    #[test]
    fn work_that_is_slow_once_or_twice_is_done_again() -> Result<(), TestCaseError> {
        assert_eq!(try_that_counts(&[(5, 5)])?, 1);
        assert_eq!(try_that_counts(&[(6, 0), (1, 0)])?, 2);
        let slow_twice = [(6, 5), (6, 5), (1, 0)];
        assert_eq!(try_that_counts(&slow_twice)?, 3);
        Ok(())
    }

    #[test]
    fn work_that_is_slow_every_time_is_refused() {
        let slow = (6, 0);
        let answer = try_that_counts(&[slow, slow, slow, (1, 0)]);
        assert!(answer.is_err(), "{answer:?}");
    }

    #[test]
    fn work_that_computes_for_too_long_is_refused_at_once() {
        let answer = try_that_counts(&[(6, 6), (1, 0)]);
        assert!(answer.is_err(), "{answer:?}");
    }

    // Windows counts the processor time in steps of about 16 milliseconds.
    #[test]
    fn the_processor_time_grows_while_the_test_computes() -> io::Result<()> {
        let before = processor_time()?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(200) {}
        let after = processor_time()?;
        assert!(after > before, "{before:?} {after:?}");
        Ok(())
    }

    #[test]
    fn three_slow_tries_end_before_proptest_stops_the_test() {
        assert!(Duration::from_millis(STUCK.into()) > LIMIT * TRIES);
    }
}
