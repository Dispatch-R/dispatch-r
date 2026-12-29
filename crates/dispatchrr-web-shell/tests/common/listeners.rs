//! Finds the parts of a page that wait for an event, such as a click.

use dioxus::core::{ElementId, Mutation, Mutations};

pub fn element_that_listens_for(name: &str, changes: &Mutations) -> Option<ElementId> {
    changes.edits.iter().find_map(|change| match change {
        Mutation::NewEventListener { name: event, id } if event == name => Some(*id),
        _ => None,
    })
}
