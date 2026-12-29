//! This example opens the Find screen with made-up cars and a locomotive. If you
//! click a car, you can give it a label. A pretend server takes half a second to
//! save the label. The server refuses a label that another item has. It also
//! refuses a label that does not have four digits.
//!
//! ```sh
//! dx serve --web --package dispatchrr-inventory-screens --example find
//! ```

use std::num::NonZeroU8;
use std::time::Duration;

use dioxus::prelude::*;
use dispatchrr_core::{PermanentId, PermanentIdMaker};
use dispatchrr_equipment::{
    CarChange, ChangeProblem, CommonDetails, CommonType, InventoryItem, ItemKeys, ItemPlace,
    ModelDetails, NamedPlace, RecordKeys, RoadNumber, ShopState,
};
use dispatchrr_inventory::ItemSearch;
use dispatchrr_inventory_screens::{
    CarToLabel, ChangeTask, Find, LabelMaker, STYLE_SHEET, TEXT_FILES,
};
use dispatchrr_web_shell::browser::show_page;
use dispatchrr_web_shell::looks::Look;
use dispatchrr_web_shell::words;
use futures_timer::Delay;

const LOOKS: &[Look] = &[dispatchrr_look_friendly::LOOK];

const ROADS: [&str; 6] = ["ATSF", "SP", "CNW", "GN", "NP", "CH&W"];
const TYPES: [(&str, CommonType); 5] = [
    ("Boxcar", CommonType::Boxcar),
    ("HopCmnt", CommonType::CementHopper),
    ("FlatBHWood", CommonType::LumberBulkheadFlatcar),
    ("Caboose", CommonType::Caboose),
    ("MOWBox", CommonType::MaintenanceOfWayBoxcar),
];

const SAVE_TIME: Duration = Duration::from_millis(500);
const DIGITS: usize = 4;

fn main() {
    dioxus::launch(page);
}

fn page() -> Element {
    let files = [
        words::TEXT_FILES,
        dispatchrr_equipment::TEXT_FILES,
        dispatchrr_look_friendly::TEXT_FILES,
        TEXT_FILES,
    ]
    .concat();
    show_page(&files, STYLE_SHEET, LOOKS, || rsx! { Example {} }, &[])
}

#[component]
fn Example() -> Element {
    let mut items = use_signal(make_up_items);
    let mut list = use_signal(|| ItemSearch::new(items(), &[]));
    let typed = use_signal(String::new);
    let labels = LabelMaker {
        look_up: use_callback(move |keys| {
            Some(CarToLabel {
                id: id_of(&keys)?,
                next_code: Some(next_code(&items.read())),
            })
        }),
        save: use_callback(move |change| -> ChangeTask {
            Box::pin(async move {
                Delay::new(SAVE_TIME).await;
                change_label(&mut items.write(), &change)?;
                list.set(ItemSearch::new(items(), &[]));
                Ok(())
            })
        }),
    };

    rsx! { Find { list, typed, notice: Vec::new(), labels } }
}

// Makes an ID from the number that is the key of each made-up car.
fn id_of(keys: &ItemKeys) -> Option<PermanentId> {
    let ItemKeys::Car(RecordKeys::Equipment(key)) = keys else {
        return None;
    };

    PermanentIdMaker::new(0).make(key.parse().ok()?).ok()
}

fn next_code(items: &[InventoryItem]) -> String {
    let codes = items.iter().filter_map(|item| item.label_code.as_ref());
    let highest = codes.filter_map(|code| code.parse::<u32>().ok()).max();
    format!("{:0DIGITS$}", highest.unwrap_or_default() + 1)
}

fn change_label(
    items: &mut [InventoryItem],
    change: &CarChange,
) -> Result<(), Option<ChangeProblem>> {
    let CarChange::Change { record, now, .. } = change else {
        return Err(None);
    };
    let code = now.get("label_code").and_then(|code| code.as_str());
    let code = code.ok_or(None)?;
    let has_code = |item: &&InventoryItem| item.label_code.as_deref() == Some(code);

    if let Some(item) = items
        .iter()
        .find(has_code)
        .and_then(|item| id_of(&item.keys))
    {
        return Err(Some(ChangeProblem::CodeInUse { item }));
    }

    if code.len() != DIGITS || !code.bytes().all(|digit| digit.is_ascii_digit()) {
        let digits = NonZeroU8::new(4).ok_or(None)?;
        return Err(Some(ChangeProblem::BadLabelCode { digits }));
    }

    let is_car = |item: &&mut InventoryItem| id_of(&item.keys) == Some(*record);
    let car = items.iter_mut().find(is_car);
    let car = car.ok_or(Some(ChangeProblem::NoSuchItem))?;
    car.label_code = Some(code.to_owned());
    car.needs_label_code = false;
    Ok(())
}

fn make_up_items() -> Vec<InventoryItem> {
    let models = ROADS.into_iter().cycle().zip(TYPES.into_iter().cycle());
    let items = models.zip(1..=70);
    let mut items: Vec<_> = items
        .map(|((road, car_type), index)| make_up_item(road, car_type, index))
        .collect();

    if let [_, broken, in_shop, lost, lost_in_shop, unused, engine, ..] = items.as_mut_slice() {
        broken.shop = Some(ShopState::Fault(shop_track("Broken coupler")));
        broken.place = None;
        broken.details.out_of_service = true;
        in_shop.shop = Some(ShopState::Other(shop_track("Workbench")));
        lost.details.location_unknown = true;
        lost_in_shop.shop = Some(ShopState::Stage(shop_track("Needs paint")));
        lost_in_shop.place = None;
        lost_in_shop.details.location_unknown = true;
        unused.details.out_of_service = true;
        engine.keys = ItemKeys::Locomotive(RecordKeys::Equipment("engine".to_owned()));
        "Diesel".clone_into(&mut engine.details.type_name);
        engine.details.common_type = Some(CommonType::Diesel);
        "GP38-2".clone_into(&mut engine.details.common.model);
    }

    items
}

fn make_up_item(road: &str, car_type: (&str, CommonType), index: usize) -> InventoryItem {
    let (type_name, common_type) = car_type;
    let number = (12045 + 317 * index).to_string();
    let code = (index % 7 != 6).then(|| format!("{index:04}"));

    InventoryItem {
        keys: ItemKeys::Car(RecordKeys::Equipment(index.to_string())),
        dcc_unreadable: false,
        road_number: RoadNumber {
            code: code.clone(),
            item_number: (index % 9 == 0).then(|| "2".to_owned()),
            ..RoadNumber::with_base(&number)
        },
        needs_label_code: code.is_none(),
        label_code: code,
        place: Some(ItemPlace {
            place: named(&format!("Case A{}", index % 4 + 1)),
            inside: vec![named("Storage bin 1")],
        }),
        role: None,
        shop: None,
        details: ModelDetails {
            common: CommonDetails {
                road_name: road.to_owned(),
                full_road_number: number.clone(),
                ..CommonDetails::default()
            },
            type_name: type_name.to_owned(),
            common_type: Some(common_type),
            ..ModelDetails::default()
        },
    }
}

fn shop_track(name: &str) -> ItemPlace {
    ItemPlace {
        place: named(name),
        inside: vec![named("Shop")],
    }
}

fn named(name: &str) -> NamedPlace {
    NamedPlace {
        key: name.to_owned(),
        name: name.to_owned(),
    }
}
