//! Draws the list of cars and locomotives on the Find screen.

use dioxus::prelude::*;
use dispatchrr_equipment::InventoryItem;
use dispatchrr_web_shell::words::message;

use crate::item_text::{label_code, name, place, remarks};
use crate::label_form::LabelMaker;
use crate::type_text::model_or_type;

/// Draws one page of the list. The page is a table, and each car or locomotive
/// has a row. If there are no items, the caller shows a message instead. If the
/// caller passes `labels`, a person can click a row to give the car a label.
#[component]
pub fn EquipmentList(
    items: Vec<InventoryItem>,
    labels: Option<LabelMaker>,
    on_pick: Option<EventHandler<PickedCar>>,
) -> Element {
    let caption = message("inventory-list")?;
    let columns = [
        message("inventory-road-number")?,
        message("inventory-type")?,
        message("inventory-label")?,
        message("inventory-kept-at")?,
        message("inventory-remarks")?,
    ];
    let rows = items.into_iter().enumerate().map(|(row, item)| {
        let can_label = labels.is_some_and(|labels| labels.find(&item).is_some());
        let picked = can_label.then(|| PickedCar {
            row,
            item: item.clone(),
        });
        draw_row(&item, picked, on_pick)
    });
    let rows = rows.collect::<Result<Vec<_>, _>>()?;

    // The CSS draws each row as a card. Some screen readers then forget that
    // this is a table. The `role` attributes remind them.
    rsx! {
        table { class: "equipment-list", role: "table", tabindex: -1,
            caption { class: "hidden-text", {caption} }
            thead { class: "hidden-text", role: "rowgroup",
                tr { role: "row",
                    for column in columns {
                        th { scope: "col", role: "columnheader", {column} }
                    }
                }
            }
            tbody { role: "rowgroup", {rows.into_iter()} }
        }
    }
}

/// The car in the row that a person clicked.
#[derive(Debug, Clone, PartialEq)]
pub struct PickedCar {
    /// The first row on the page is 0.
    pub(crate) row: usize,
    pub(crate) item: InventoryItem,
}

/// Returns the CSS selector of the button in a row.
pub(crate) fn row_button(row: usize) -> String {
    format!("[data-control=\"item-{row}\"]")
}

// If `picked` is `None`, nobody can click the row.
fn draw_row(
    item: &InventoryItem,
    picked: Option<PickedCar>,
    on_pick: Option<EventHandler<PickedCar>>,
) -> Element {
    let number = name(item);
    let place = place(item)?;
    let remarks = remarks(item)?;
    let model_or_type = model_or_type(item)?;
    let label = label_code(item);
    let no_label = message("inventory-no-label")?;
    let action = match label {
        Some(_) => message("inventory-change-label")?,
        None => message("inventory-give-label")?,
    };
    let road_number = rsx! {
        span { class: "plate", translate: "no", "data-value": "road-number", {number.clone()} }
    };

    rsx! {
        tr { class: "equipment", role: "row",
            th { class: "item", scope: "row", role: "rowheader",
                if let Some(picked) = picked {
                    button {
                        r#type: "button",
                        class: "row-button",
                        "data-control": "item-{picked.row}",
                        onclick: move |_| {
                            if let Some(on_pick) = on_pick {
                                on_pick.call(picked.clone());
                            }
                        },
                        {road_number}
                        span { class: "hidden-text", " " {action} }
                    }
                } else {
                    {road_number}
                }
            }
            td { class: "type", role: "cell",
                // The type cell starts with an invisible copy of the road
                // number. See equipment.css for the reason.
                span { class: "plate", aria_hidden: true, translate: "no", {number} }
                span { {model_or_type} }
            }
            td { class: "label", role: "cell",
                if let Some(label) = label {
                    span { class: "label-code", translate: "no", "data-value": "box-code", {label} }
                } else if item.needs_label_code {
                    {no_label}
                }
            }
            td { class: "place", role: "cell", "data-value": "place", {place} }
            td { class: "remarks", role: "cell",
                for remark in remarks {
                    p { {remark} }
                }
            }
        }
    }
}
