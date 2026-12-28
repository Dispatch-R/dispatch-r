//! Opens and closes popups. For example, the More button opens a list of jobs.
//! Only one popup is open at a time.
//!
//! TODO: Let the browser open and close the popups. HTML has a `popover`
//! attribute for that, but some people's browsers are too old to support it.
//! This file will need much less code after that change.

use dioxus::core::queue_effect;
use dioxus::prelude::*;

use crate::browser::focus_without_scrolling;
use crate::icons::draw_icon;

/// A list or a panel that opens on top of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Popup {
    MoreJobs,
    Settings,
    /// The text is the `id` of a [`Picker`](crate::picker::Picker).
    Picker(&'static str),
}

impl Popup {
    /// Returns the popup's `id`. The popup's button has the same text in its
    /// `data-control` attribute.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::MoreJobs => "more-jobs",
            Self::Settings => "your-settings",
            Self::Picker(id) => id,
        }
    }
}

pub(crate) fn close_popup(mut open: Signal<Option<Popup>>) {
    if open().is_some() {
        open.set(None);
    }
}

/// Closes any open popup other than `kept`.
pub(crate) fn close_others(kept: Popup, open: Signal<Option<Popup>>) {
    if open() != Some(kept) {
        close_popup(open);
    }
}

/// Closes the open popup when a person presses Escape.
pub(crate) fn close_on_escape(key: &Key, open: Signal<Option<Popup>>) {
    if *key == Key::Escape {
        return_to_button(open);
    }
}

/// Closes the open popup. The keyboard focus goes back to the button that
/// opened the popup.
pub(crate) fn return_to_button(mut open: Signal<Option<Popup>>) {
    let Some(popup) = open() else {
        return;
    };

    open.set(None);
    queue_effect(move || focus_without_scrolling(&format!("[data-control={}]", popup.id())));
}

/// Draws the button that opens and closes a popup.
pub(crate) fn popup_button(
    popup: Popup,
    component: &str,
    icon: &str,
    label: &str,
    mut open: Signal<Option<Popup>>,
) -> Element {
    let is_open = open() == Some(popup);

    rsx! {
        button {
            r#type: "button",
            class: "job-link",
            "data-component": component,
            "data-control": popup.id(),
            aria_expanded: is_open,
            aria_controls: is_open.then_some(popup.id()),
            onclick: move |click| {
                // A click on the More button opens the list of jobs. The same
                // click would then reach the bottom bar and close the list
                // again. This line stops the click at the button.
                click.stop_propagation();

                if open() == Some(popup) {
                    open.set(None);
                    return;
                }

                open.set(Some(popup));
                queue_effect(move || focus_without_scrolling(&format!("#{}", popup.id())));
            },
            {draw_icon(icon)}
            {label}
        }
    }
}
