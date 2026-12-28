//! Sends events to a page that runs without a browser.

use std::any::Any;
use std::rc::Rc;

use dioxus::core::{AttributeValue, ElementId, Mutation, Mutations};
use dioxus::prelude::*;
use dioxus_html::{PlatformEventData, SerializedMouseData};

/// Finds the control that has this name in its `data-control` attribute.
pub fn control(name: &str, changes: &Mutations) -> Option<ElementId> {
    changes.edits.iter().find_map(|change| match change {
        Mutation::SetAttribute {
            name: "data-control",
            value: AttributeValue::Text(text),
            id,
            ..
        } if text == name => Some(*id),
        _ => None,
    })
}

pub fn send(page: &VirtualDom, id: ElementId, event: &str, data: PlatformEventData) {
    let data: Rc<dyn Any> = Rc::new(data);
    page.runtime()
        .handle_event(event, Event::new(data, true), id);
}

pub fn click(page: &VirtualDom, id: ElementId) {
    let data = PlatformEventData::new(Box::new(SerializedMouseData::default()));
    send(page, id, "click", data);
}
