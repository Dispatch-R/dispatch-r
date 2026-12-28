//! Sends key presses and focus changes to a page that runs without a browser.

use dioxus::core::{ElementId, Mutation, Mutations};
use dioxus::prelude::*;
use dioxus_html::{PlatformEventData, SerializedFocusData, SerializedKeyboardData};

use crate::events::send;

pub fn element_that_listens_for(name: &str, changes: &Mutations) -> Option<ElementId> {
    changes.edits.iter().find_map(|change| match change {
        Mutation::NewEventListener { name: event, id } if event == name => Some(*id),
        _ => None,
    })
}

pub fn focus(page: &VirtualDom, id: ElementId) {
    let data = PlatformEventData::new(Box::new(SerializedFocusData::default()));
    send(page, id, "focusin", data);
}

/// Sends a key press. While a person holds a key down, the browser sends the
/// same event again and again. `is_held` marks such an event.
pub fn press(page: &VirtualDom, id: ElementId, key: Key, is_held: bool) {
    let place = Location::Standard;
    let none = Modifiers::empty();
    let data = SerializedKeyboardData::new(key, Code::Unidentified, place, is_held, none, false);
    send(page, id, "keydown", PlatformEventData::new(Box::new(data)));
}
