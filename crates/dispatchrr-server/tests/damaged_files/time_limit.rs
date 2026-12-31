//! A damaged file must not make the program hang. These tests measure how long
//! it takes to read a file, open a database, or add a car.
//!
//! A test computer sometimes freezes for a few seconds. During a freeze, the
//! clock runs on, but the test uses almost no processor time. If a try is slow
//! but uses little processor time, the test does the same work again.
//!
//! The time limits of proptest and [nextest](https://nexte.st/) look only at
//! the clock. For that reason, they cannot tell a freeze from an endless loop.

use std::io::{self, Write};
use std::process;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};

use cpu_time::ProcessTime;
use proptest::test_runner::TestCaseError;

/// Reading one of the small files in these tests takes a few milliseconds.
const LIMIT: Duration = Duration::from_secs(5);

/// A test does slow work up to this many times. If every try is slow, the test
/// fails.
const TRIES: u32 = 3;

/// A damaged file can make a reader run or wait forever. If one try goes over
/// this limit, the test fails at once.
const STUCK: Duration = Duration::from_secs(10);

/// proptest gives each case this many milliseconds. This limit has to be longer
/// than `TRIES` times `STUCK`. Otherwise, proptest could stop the last try.
pub const CASE_LIMIT: u32 = 35_000;

/// Does the work and returns its result. Returns an error if the work is too
/// slow.
pub fn in_time<T>(work: impl Fn() -> T) -> Result<T, TestCaseError> {
    let start = Instant::now();
    repeat_if_slow(|| stop_if_stuck(&work), || start.elapsed(), processor_time)
}

/// Does the work while a second thread watches the time. proptest runs each
/// test in a process of its own. If the work is stuck, the second thread ends
/// that process. proptest then reports that the test failed.
fn stop_if_stuck<T>(work: impl Fn() -> T) -> T {
    let (work_ends, end_of_work) = channel();

    thread::scope(|scope| {
        scope.spawn(move || {
            if let Err(error) = watch(&end_of_work, processor_time) {
                // The program ends even if it cannot write the message.
                writeln!(io::stderr(), "{error}").unwrap_or_default();
                process::abort();
            }
        });
        let result = work();
        drop(work_ends);
        result
    })
}

/// Watches the time until the work ends. If the work is stuck or the processor
/// time cannot be read, returns an error.
fn watch(
    end_of_work: &Receiver<()>,
    processor: impl Fn() -> io::Result<Duration>,
) -> io::Result<()> {
    let start = Instant::now();
    let processor_start = processor()?;
    let pause = Duration::from_millis(100);

    while end_of_work.recv_timeout(pause) == Err(RecvTimeoutError::Timeout) {
        let clock_time = start.elapsed();
        let processor_time = processor()?.saturating_sub(processor_start);

        if is_stuck(clock_time, processor_time) {
            return Err(io::Error::other(format!(
                "The test was stuck. The test program stopped after {clock_time:?}."
            )));
        }
    }

    Ok(())
}

/// An endless loop uses a lot of processor time. An endless wait uses almost
/// none. For that reason, this function looks at both the processor time and
/// the clock.
fn is_stuck(clock_time: Duration, processor_time: Duration) -> bool {
    processor_time > LIMIT || clock_time > STUCK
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
    use std::env;

    /// Pretends to do some work. Each pair in `tries` holds the clock time and
    /// the processor time of one try. Both times are in seconds. Returns the
    /// number of the try that was fast enough.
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
    fn work_is_stuck_if_it_computes_or_waits_for_too_long() {
        let seconds = Duration::from_secs;
        assert!(!is_stuck(seconds(10), seconds(5)));
        assert!(is_stuck(seconds(6), seconds(6)));
        assert!(is_stuck(seconds(11), seconds(0)));
    }

    #[test]
    fn an_unreadable_processor_time_is_reported() {
        let (_work_ends, end_of_work) = channel();
        let error = watch(&end_of_work, || Err(io::Error::other("no processor time")));
        assert_eq!(error.unwrap_err().to_string(), "no processor time");
    }

    /// If nothing stops the loop, it runs for a minute. The second thread has
    /// to stop it before then.
    #[test]
    #[ignore = "This test ends its own program. stuck_work_is_stopped runs it."]
    fn endless_loop() -> Result<(), TestCaseError> {
        let start = Instant::now();
        in_time(|| while start.elapsed() < Duration::from_secs(60) {})
    }

    /// If nothing stops the wait, it lasts for a minute. The second thread has
    /// to stop it before then.
    #[test]
    #[ignore = "This test ends its own program. stuck_work_is_stopped runs it."]
    fn endless_wait() -> Result<(), TestCaseError> {
        let (_sender, receiver) = channel::<()>();
        let answer = in_time(|| receiver.recv_timeout(Duration::from_secs(60)))?;
        assert_eq!(answer, Err(RecvTimeoutError::Timeout));
        Ok(())
    }

    #[test]
    fn stuck_work_is_stopped() -> io::Result<()> {
        for name in ["endless_loop", "endless_wait"] {
            let output = process::Command::new(env::current_exe()?)
                .args(["--ignored", "--exact", "--nocapture"])
                .arg(format!("time_limit::tests::{name}"))
                .output()?;
            let message = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{name}: {output:?}");
            assert!(message.contains("The test was stuck"), "{name}: {message}");
        }

        Ok(())
    }

    #[test]
    fn each_limit_leaves_time_for_the_shorter_ones() {
        assert!(STUCK > LIMIT);
        assert!(Duration::from_millis(CASE_LIMIT.into()) > STUCK * TRIES);
    }
}
