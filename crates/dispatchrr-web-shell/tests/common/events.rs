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

/// Sends an event. Returns whether a browser would then also do what it usually
/// does after such an event, such as load the page again after a form is sent.
pub fn send(page: &VirtualDom, id: ElementId, event: &str, data: PlatformEventData) -> bool {
    let data: Rc<dyn Any> = Rc::new(data);
    let sent = Event::new(data, true);
    page.runtime().handle_event(event, sent.clone(), id);
    sent.default_action_enabled()
}

pub fn click(page: &VirtualDom, id: ElementId) {
    let data = PlatformEventData::new(Box::new(SerializedMouseData::default()));
    send(page, id, "click", data);
}
