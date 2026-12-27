//! Measures the work it takes to link 5,000 made-up equipment records of
//! locomotives to 5,000 made-up DCC records. ARCH-8 in `docs/REQUIREMENTS.md`
//! gives the number of locomotives.
//! [Gungraun](https://github.com/gungraun/gungraun) counts the instructions
//! that the processor runs.
#![expect(
    missing_docs,
    reason = "Gungraun's macros make public items without doc comments"
)]

#[path = "../../../tools/bench-limits/at_most.rs"]
mod limits;

use dispatchrr_equipment::{LinkEntry, RoadNumber, link_records};
use gungraun::prelude::*;
use limits::at_most;

const LOCOMOTIVES: usize = 5_000;
// The number of a locomotive decides which pair of names it gets.
const EQUIPMENT_ROADS: [&str; 4] = ["ATSF", "PRR", "SP", "PHW"];
const DCC_ROADS: [&str; 4] = ["Santa Fe", "Pennsy", "Southern Pacific", "PHW"];

type Locomotive = (&'static str, String, RoadNumber);

fn made_up_locomotives(roads: [&'static str; 4]) -> Vec<Locomotive> {
    let numbers = 0..LOCOMOTIVES;
    let locomotives = numbers.zip(roads.into_iter().cycle());
    locomotives
        .map(|(number, road)| {
            let number = number.to_string();
            let parts = RoadNumber::with_base(&number);
            (road, number, parts)
        })
        .collect()
}

fn entries(locomotives: &[Locomotive]) -> Vec<LinkEntry<'_>> {
    let entries = locomotives.iter().map(|(road, number, parts)| LinkEntry {
        road,
        number,
        parts,
        dcc_key: None,
        is_car: false,
    });
    entries.collect()
}

#[library_benchmark(config = at_most(108))]
#[bench::largest_layout(made_up_locomotives(EQUIPMENT_ROADS), made_up_locomotives(DCC_ROADS))]
fn link_every_locomotive(
    equipment: Vec<Locomotive>,
    dcc: Vec<Locomotive>,
) -> (Vec<Locomotive>, Vec<Locomotive>) {
    let links = link_records(&entries(&equipment), &entries(&dcc), true);
    assert_eq!(links.pairs.len(), LOCOMOTIVES);
    // If this function freed the lists, the benchmark would count that work
    // too. We return the lists to keep that work out of the count.
    (equipment, dcc)
}

library_benchmark_group!(name = locomotives; benchmarks = link_every_locomotive);
main!(library_benchmark_groups = locomotives);
