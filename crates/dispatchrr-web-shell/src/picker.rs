//! Draws a button that opens a list of choices. For example, a person can use
//! the button to pick the type of a car in a form.
//!
//! We did not use the `select` element of HTML. It has no field that narrows a
//! long list. [Dioxus](https://dioxuslabs.com/) has [components of its
//! own](https://github.com/DioxusLabs/components). They are not on crates.io
//! yet, and we take crates only from there. `dioxus-nox-select` works only with
//! one older version of Dioxus. `dioxus-shadcn-primitives` can work out which
//! choice an arrow key moves to. Our code for the keys has only a few lines,
//! and we would still have to draw the list ourselves.
//!
//! TODO: If a list has more than 12 choices, show a field that narrows the
//! list. If nothing matches, tell the person. Draw at most 50 choices, and show
//! how many are left out. A long list takes too long to read and to draw. The
//! crate alias-search already does the search on the Find screen.

use std::rc::Rc;

use dioxus::prelude::*;

use crate::browser::{focus_without_scrolling, scroll_into_sight};
use crate::popup::{Popup, close_on_escape, close_others, return_to_button};
use crate::words::message;

/// The Page Down and Page Up keys move past this many choices.
const ROWS_PER_PAGE: usize = 5;

/// One of the choices in the list of a [`Picker`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// The program uses this text to tell the choices apart.
    pub value: String,
    /// A person sees this text in the list.
    pub label: String,
}

/// Draws a button that shows a name, such as "Type", and the picked choice. The
/// button opens the list of choices. Use this component inside the frame that
/// [`show_frame`](crate::frame::show_frame) draws.
#[component]
pub fn Picker(
    /// Sets the `id` of the popup and the `data-control` of the button. Each
    /// picker on a page needs its own `id`.
    id: &'static str,
    /// A person sees this name on the button.
    name: String,
    /// If the choices change while the list is open, the list stays the same
    /// until a person opens it again.
    choices: ReadSignal<Vec<Choice>>,
    /// The value of the picked choice.
    picked: Option<String>,
    /// When a person picks a choice, the picker calls this function with the
    /// value of the choice.
    on_pick: EventHandler<String>,
) -> Element {
    let mut open: Signal<Option<Popup>> = use_context();
    let popup = Popup::Picker(id);
    let is_open = open() == Some(popup);
    let label = picked.clone().map(|value| label_of(&choices.read(), value));

    rsx! {
        div {
            class: "picker",
            // If a person clicks outside the list or moves the keyboard focus
            // out of the list, the list closes. The next lines keep the list
            // open while a person uses it.
            onclick: |click| click.stop_propagation(),
            onfocusin: move |focus| {
                focus.stop_propagation();
                close_others(popup, open);
            },
            onkeydown: move |press| {
                // If the key stays down after a pick, the list stays closed.
                if press.is_auto_repeating() && is_pick_key(&press.key()) {
                    press.prevent_default();
                }
                close_on_escape(&press.key(), open);
            },
            button {
                r#type: "button",
                class: "picker-button",
                "data-control": id,
                aria_haspopup: "dialog",
                aria_expanded: is_open,
                aria_controls: is_open.then_some(id),
                onclick: move |_| open.set((!is_open).then_some(popup)),
                span { class: "picker-name", {name.clone()} }
                " "
                if let Some(label) = label {
                    span { class: "picked", {label} }
                } else {
                    span { class: "picker-hint", {message("web-shell-choose")?} }
                }
                span { aria_hidden: "true", "▾" }
            }
            if is_open {
                ChoiceList {
                    id,
                    name,
                    choices,
                    picked,
                    on_pick: move |value| {
                        return_to_button(open);
                        on_pick.call(value);
                    },
                }
            }
        }
    }
}

// If the picked value is no longer one of the choices, the button shows the
// value itself. A person can then see what the form holds.
fn label_of(choices: &[Choice], value: String) -> String {
    let choice = choices.iter().find(|choice| choice.value == value);
    choice.map_or(value, |choice| choice.label.clone())
}

#[component]
fn ChoiceList(
    id: &'static str,
    name: String,
    choices: ReadSignal<Vec<Choice>>,
    picked: Option<String>,
    on_pick: EventHandler<String>,
) -> Element {
    let list = use_hook(|| Rc::new(choices.peek().clone()));
    let is_picked = |choice: &Choice| Some(&choice.value) == picked.as_ref();
    let mut active = use_signal(|| list.iter().position(is_picked).unwrap_or(0));
    let row_id = move |row: usize| format!("{id}-choice-{row}");
    let active_value = list.get(active()).map(|choice| choice.value.clone());
    let active_id = active_value.is_some().then(|| row_id(active()));

    use_effect(move || {
        focus_without_scrolling(".choices");
        scroll_into_sight(".picker-popup");
    });
    use_effect(move || scroll_into_sight(&format!("#{}", row_id(active()))));

    let last = list.len().saturating_sub(1);
    let on_key = move |press: KeyboardEvent| {
        match press.key() {
            Key::ArrowDown => active.set(last.min(active().saturating_add(1))),
            Key::ArrowUp => active.set(active().saturating_sub(1)),
            Key::PageDown => active.set(last.min(active().saturating_add(ROWS_PER_PAGE))),
            Key::PageUp => active.set(active().saturating_sub(ROWS_PER_PAGE)),
            Key::Home => active.set(0),
            Key::End => active.set(last),
            key if is_pick_key(&key) => {
                // The key that opened the list may still be down.
                if let Some(value) = active_value.clone().filter(|_| !press.is_auto_repeating()) {
                    on_pick.call(value);
                }
            }
            _ => return,
        }

        // Without this line, the browser would also scroll the list or send the
        // form.
        press.prevent_default();
    };

    let rows = list.iter().enumerate().map(|(row, choice)| {
        let value = choice.value.clone();
        rsx! {
            li {
                key: "{value}",
                id: row_id(row),
                role: "option",
                aria_selected: is_picked(choice),
                "data-active": row == active(),
                "data-control": "{id}-{value}",
                onclick: move |_| on_pick.call(value.clone()),
                {choice.label.clone()}
            }
        }
    });

    rsx! {
        div { id, class: "picker-popup", role: "dialog", aria_label: "{name}", onkeydown: on_key,
            ul {
                class: "choices",
                role: "listbox",
                tabindex: "0",
                aria_label: name,
                aria_activedescendant: active_id,
                {rows}
            }
        }
    }
}

fn is_pick_key(key: &Key) -> bool {
    *key == Key::Enter || *key == Key::Character(" ".to_owned())
}
