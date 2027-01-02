//! Finds an item in the list of cars and locomotives.

use dispatchrr_core::PermanentId;
use dispatchrr_equipment::InventoryItem;
use dispatchrr_inventory::ItemList;

pub fn item(list: &ItemList, id: PermanentId) -> Option<&InventoryItem> {
    let mut items = list.items.iter().flatten();
    items.find(|item| item.id == Some(id))
}
