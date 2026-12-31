//! The server side of the equipment and places module. It applies the rules in
//! `dispatchrr-equipment` to a layout's records. The records can come from any
//! model railroad program.

// The workspace sets this too. Repeating it here keeps the rule if this crate's
// Cargo.toml stops using the workspace lints.
#![forbid(unsafe_code)]

mod apply_changes;
mod check_codes;
mod copy_numbers;
mod inventory_items;
mod item_ids;
mod layout_places;
mod saved_values;
mod settings_file;

pub use apply_changes::{ChangesResult, ListedItem, apply_changes, fields};
pub use inventory_items::InventoryRecords;
pub use item_ids::{
    ItemDifferences, ItemIds, ItemKey, add_keys, all_keys, compare_items, item_key,
};
pub use layout_places::LayoutPlaces;
pub use saved_values::SavedValues;
pub use settings_file::{SettingsError, read_settings};
