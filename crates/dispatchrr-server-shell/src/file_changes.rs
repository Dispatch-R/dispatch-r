//! Lets a test stop Dispatch-R before a chosen change to a file.
//!
//! The functions with which a repair of the database moves, writes, or removes
//! a file call [`before_change`] first. In the finished program,
//! `before_change` does nothing. A test can give each call a number and let one
//! of the calls fail. The test then checks that no good change is lost.
//!
//! The crate `fail` (<https://crates.io/crates/fail>) can do this too. Its
//! settings apply to the whole program. A setting for one test could then make
//! a change in another test fail. Each thread has its own setting here. With
//! the crate `fail-parallel` (<https://crates.io/crates/fail-parallel>), each
//! function on the way to a change needs one more argument.
//!
//! TODO: count the changes that SQLite makes too. No test stops Dispatch-R
//! between two of them yet.

#[cfg(not(test))]
#[expect(clippy::unnecessary_wraps, reason = "a test can make this call fail")]
pub(crate) fn before_change() -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
pub(crate) use for_tests::before_change;

#[cfg(test)]
pub(crate) mod for_tests {
    use std::cell::Cell;
    use std::io;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Trouble {
        /// Only this change fails. A full disk is one cause.
        OneFailure,
        /// The program stops. Each later change fails too.
        Stop,
    }

    thread_local! {
        static PLAN: Cell<Option<(usize, Trouble)>> = const { Cell::new(None) };
        static HAS_FAILED: Cell<bool> = const { Cell::new(false) };
    }

    /// Runs `work`. The change with the number `number` fails. The first change
    /// has the number 0. The second result is false if `work` made too few
    /// changes.
    pub(crate) fn with_trouble<T>(
        number: usize,
        trouble: Trouble,
        work: impl FnOnce() -> T,
    ) -> (T, bool) {
        PLAN.set(Some((number, trouble)));
        let answer = work();
        PLAN.set(None);
        (answer, HAS_FAILED.take())
    }

    pub(crate) fn before_change() -> io::Result<()> {
        let Some((left, trouble)) = PLAN.get() else {
            return Ok(());
        };

        if left > 0 {
            PLAN.set(Some((left - 1, trouble)));
            return Ok(());
        }

        if trouble == Trouble::OneFailure {
            PLAN.set(None);
        }

        HAS_FAILED.set(true);
        Err(io::Error::other("the test stopped this change"))
    }
}
