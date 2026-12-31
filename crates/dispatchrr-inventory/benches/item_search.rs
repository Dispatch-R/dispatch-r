//! Measures the work it takes to search 13,000 made-up cars and 5,000 made-up
//! locomotives. One benchmark reads the list, one measures
//! `ItemSearch::prepare`, and one measures one search. ARCH-8 in
//! `docs/REQUIREMENTS.md` gives the numbers of cars and locomotives.
//! [Gungraun](https://github.com/gungraun/gungraun) counts the instructions
//! that the processor runs.
#![expect(
    missing_docs,
    reason = "Gungraun's macros make public items without doc comments"
)]

#[path = "../../../tools/bench-limits/at_most.rs"]
mod limits;

use dispatchrr_equipment::{
    CommonDetails, CommonType, InventoryItem, ItemKeys, ItemPlace, ModelDetails, NamedPlace,
    RecordKeys, RoadNumber,
};
use dispatchrr_inventory::{ItemList, ItemSearch};
use gungraun::prelude::*;
use limits::at_most;

const CARS: usize = 13_000;
const LOCOMOTIVES: usize = 5_000;
const TRACKS: usize = 300;
// The built-in list has many names for `BO`, so a `BO` car takes more work.
const ROADS: [&str; 7] = ["ATSF", "UP", "SP", "BN", "CNW", "PHW", "BO"];
const TYPES: [&str; 4] = ["Boxcar", "Flatcar", "Covered Hopper", "Tank Car"];
const COMMON_TYPES: [(CommonType, &str); 4] = [
    (CommonType::Boxcar, "Boxcar"),
    (CommonType::Flatcar, "Flatcar"),
    (CommonType::Hopper, "Hopper"),
    (CommonType::OilTankCar, "Oil tank car"),
];
const COLORS: [&str; 3] = ["Red", "Black", "Green"];
// We misspelled one word of this query on purpose. If a word is misspelled, the
// search does more work. It compares that word with every word in the details
// of the cars and locomotives.
const QUERY: &str = "atsf boxcar weathred";

fn pick<const N: usize>(words: [&str; N], number: usize) -> String {
    words
        .get(number % N)
        .copied()
        .unwrap_or_default()
        .to_owned()
}

fn made_up_item(number: usize, keys: fn(RecordKeys) -> ItemKeys) -> InventoryItem {
    let full_road_number = format!("{}-{:04}", 1000 + number, number % 10_000);
    InventoryItem {
        id: None,
        keys: keys(RecordKeys::Equipment(number.to_string())),
        dcc_unreadable: false,
        road_number: RoadNumber::with_base(&full_road_number),
        label_code: None,
        needs_label_code: false,
        place: Some(made_up_track(number % TRACKS)),
        role: None,
        shop: None,
        details: ModelDetails {
            common: CommonDetails {
                road_name: pick(ROADS, number),
                full_road_number,
                model: String::new(),
                owner: "Sam".to_owned(),
                comment: format!(
                    "Weathered, bought at show {} with metal wheels",
                    number % 500
                ),
            },
            type_name: pick(TYPES, number),
            common_type: None,
            location_unknown: false,
            out_of_service: false,
            color: pick(COLORS, number),
            length: 0,
            weight: String::new(),
            built: String::new(),
        },
    }
}

fn made_up_track(number: usize) -> ItemPlace {
    let place = NamedPlace {
        key: number.to_string(),
        name: format!("Track {number}"),
    };
    ItemPlace {
        place,
        inside: Vec::new(),
    }
}

fn made_up_items() -> Vec<InventoryItem> {
    let cars = (0..CARS).map(|number| made_up_item(number, ItemKeys::Car));
    let locomotives = CARS..CARS + LOCOMOTIVES;
    let locomotives = locomotives.map(|number| made_up_item(number, ItemKeys::Locomotive));
    cars.chain(locomotives).collect()
}

// The Find page also prepares the names of the car types. This benchmark counts
// that work too.
fn unprepared_search() -> ItemSearch {
    let mut items = made_up_items();

    for (item, (common_type, _)) in items.iter_mut().zip(COMMON_TYPES.iter().cycle()) {
        item.details.common_type = Some(*common_type);
    }

    let type_names = COMMON_TYPES.map(|(common_type, name)| (common_type, name.to_owned()));
    ItemSearch::new(items, &[]).with_type_names(type_names.into())
}

fn made_up_search() -> ItemSearch {
    let search = ItemSearch::new(made_up_items(), &[]);
    assert_ne!(search.find(QUERY, false, 1).total, 0);
    search
}

#[library_benchmark(config = at_most(875))]
#[bench::largest_layout(unprepared_search())]
fn prepare_the_search(search: ItemSearch) -> ItemSearch {
    search.prepare();
    search
}

#[library_benchmark(config = at_most(140))]
#[bench::three_words_with_a_mistake(made_up_search())]
fn find_three_words_with_a_mistake(search: ItemSearch) -> (ItemSearch, usize) {
    let found = search.find(QUERY, false, 1).total;
    // If this function freed the `ItemSearch`, the benchmark would count that
    // work too. We return the `ItemSearch` to keep that work out of the count.
    (search, found)
}

// If the answer could not be read, the benchmark would count almost no work and
// pass. The setup reads the answer once to make sure that it can be read.
fn made_up_list() -> String {
    let list = ItemList {
        items: Some(made_up_items()),
        unreadable: Vec::new(),
        layout: None,
        next_code: None,
        places: vec![],
    };
    let answer = serde_json::to_string(&list).unwrap_or_default();
    let read = serde_json::from_str::<ItemList>(&answer).ok();
    assert_eq!(read, Some(list));
    answer
}

// When the server's answer arrives, the Find page reads the answer and makes
// the list that it searches. This benchmark counts those two steps. The count
// leaves out the translated names of the car types.
#[library_benchmark(config = at_most(400))]
#[bench::largest_layout(made_up_list())]
fn read_the_list(answer: String) -> (String, Option<ItemSearch>) {
    let list = serde_json::from_str::<ItemList>(&answer).ok();
    let items = list.and_then(|list| list.items);
    (answer, items.map(|items| ItemSearch::new(items, &[])))
}

library_benchmark_group!(
    name = items;
    benchmarks = read_the_list, prepare_the_search, find_three_words_with_a_mistake
);
main!(library_benchmark_groups = items);
