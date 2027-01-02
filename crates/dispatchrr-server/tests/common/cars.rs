//! Finds a car of the sample layout by the road number in the layout's files.

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::ItemKeys;
use dispatchrr_inventory::ItemList;

use crate::server::TestResult;

pub fn car_id(list: &ItemList, road_number: &str) -> TestResult<PermanentId> {
    let mut items = list.items.iter().flatten();
    let car = items.find(|item| {
        matches!(item.keys, ItemKeys::Car(_)) && item.details.common.full_road_number == road_number
    });
    let id = car.and_then(|car| car.id);
    Ok(id.ok_or_else(|| format!("no car {road_number} has an ID"))?)
}
