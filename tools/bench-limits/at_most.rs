//! The limit that each speed benchmark has. Every benchmark file includes this
//! file, so that the files share one copy of the limit's code.

use gungraun::prelude::*;
use gungraun::{Callgrind, EventKind};

/// Fails a benchmark that runs more instructions than its limit. The limit is
/// in millions. A new compiler can change the number of instructions a little.
/// The limits in the benchmark files leave about 25% to spare.
pub fn at_most(million_instructions: u64) -> LibraryBenchmarkConfig {
    let mut callgrind = Callgrind::default();
    callgrind.hard_limits([(EventKind::Ir, million_instructions * 1_000_000)]);

    // scripts/run-speed-checks.py sets COMPARE_SPEED after it has saved the
    // counts of another commit. This limit is in percent over those counts.
    if std::env::var_os("COMPARE_SPEED").is_some() {
        callgrind.soft_limits([(EventKind::Ir, 3.0)]);
    }

    let mut config = LibraryBenchmarkConfig::default();
    config.tool(callgrind);
    config
}
