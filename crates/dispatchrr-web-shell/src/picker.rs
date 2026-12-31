//! Draws a button that opens a list of choices. For example, a person can use
//! the button to pick the type of a car in a form.
//!
//! We did not use the `select` element of HTML. It has no field that searches a
//! long list. [Dioxus](https://dioxuslabs.com/) has [components of its
//! own](https://github.com/DioxusLabs/components). They are not on crates.io
//! yet, and we take crates only from there. `dioxus-nox-select` works only with
//! one older version of Dioxus. We did not use `dioxus-shadcn-primitives`
//! either. It can work out which choice an arrow key moves to, and our own code
//! for that has only a few lines. We would still have to draw the list
//! ourselves.

use std::rc::Rc;

use alias_search::SearchList;
use dioxus::prelude::*;
use dispatchrr_core::MessageError;

use crate::browser::{focus_without_scrolling, scroll_into_sight};
use crate::popup::{Popup, close_on_escape, close_others, return_to_button};
use crate::words::message;

/// If a list has more choices than this, a text field appears above it. A
/// person can type in the field to find a choice.
const MOST_WITHOUT_FIELD: usize = 12;

/// The list first draws at most this many choices. Each click on the button
/// below the list adds up to this many more. A page that draws thousands of
/// choices is slow.
const CHOICES_PER_STEP: usize = 50;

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
    /// If the list is long, screen readers announce this name for the text
    /// field above the list. Say what a person can find in the list, as in
    /// "Find a railroad".
    find: String,
    /// If more than 50 choices match, a button below the list adds the next 50.
    /// This function gets the number of matching choices that are still left
    /// out. It returns the button's text: "Show more railroads (30 left)".
    more: Callback<usize, Result<String, MessageError>>,
    /// If no choice matches the typed words, a person sees this text, such as
    /// "No railroad matches."
    nothing_matches: String,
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
                // In some languages, a person types several keys for one
                // character. Enter then finishes the character, and Escape
                // cancels it. The list ignores both keys until then.
                if press.is_composing() {
                    return;
                }

                // If the key stays down after a pick, the list stays closed.
                if !is_open && press.is_auto_repeating() && is_pick_key(&press.key()) {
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
                    find,
                    more,
                    nothing_matches,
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
    find: String,
    more: Callback<usize, Result<String, MessageError>>,
    nothing_matches: String,
    choices: ReadSignal<Vec<Choice>>,
    picked: Option<String>,
    on_pick: EventHandler<String>,
) -> Element {
    let list = use_hook(|| Rc::new(SearchableChoices::new(choices.peek().clone())));
    let has_field = list.choices.len() > MOST_WITHOUT_FIELD;
    let mut typed = use_signal(String::new);
    let mut most_drawn = use_signal(|| CHOICES_PER_STEP);
    let mut left_before = use_signal(|| 0);
    let (found, left_out) = list.find(&typed.read(), picked.as_deref(), most_drawn());
    let is_picked = |choice: &Choice| Some(&choice.value) == picked.as_ref();
    let mut active = use_signal(|| {
        found
            .iter()
            .position(|choice| is_picked(choice))
            .unwrap_or(0)
    });
    let row_id = move |row: usize| format!("{id}-choice-{row}");
    let active_value = found.get(active()).map(|choice| choice.value.clone());
    let active_id = active_value.is_some().then(|| row_id(active()));

    let number_on_button = if left_out > 0 {
        left_out
    } else {
        left_before()
    };

    let drawn = found.len();
    let show_more = move |_| {
        most_drawn.set(most_drawn().saturating_add(CHOICES_PER_STEP));
        left_before.set(left_out);
        active.set(drawn);
        focus_without_scrolling(".picker-field");
    };

    use_effect(move || {
        focus_without_scrolling(if has_field {
            ".picker-field"
        } else {
            ".choices"
        });
    });
    use_effect(move || {
        scroll_into_sight(&format!("#{}", row_id(active())));
        scroll_into_sight(".picker-popup");
    });

    let last = drawn.saturating_sub(1);
    let on_key = move |press: KeyboardEvent| {
        match press.key() {
            _ if press.is_composing() => return,
            Key::ArrowDown => active.set(last.min(active().saturating_add(1))),
            Key::ArrowUp => active.set(active().saturating_sub(1)),
            Key::PageDown => active.set(last.min(active().saturating_add(ROWS_PER_PAGE))),
            Key::PageUp => active.set(active().saturating_sub(ROWS_PER_PAGE)),
            Key::Home if !has_field => active.set(0),
            Key::End if !has_field => active.set(last),
            key if key == Key::Enter || !has_field && is_pick_key(&key) => {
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

    let rows = found.iter().enumerate().map(|(row, choice)| {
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
            if has_field {
                input {
                    class: "picker-field",
                    r#type: "text",
                    role: "combobox",
                    autocomplete: "off",
                    placeholder: message("web-shell-find-hint")?,
                    value: typed,
                    "data-control": "{id}-field",
                    aria_label: find,
                    aria_autocomplete: "list",
                    aria_expanded: true,
                    aria_controls: "{id}-rows",
                    aria_activedescendant: active_id.clone(),
                    oninput: move |event| {
                        typed.set(event.value());
                        most_drawn.set(CHOICES_PER_STEP);
                        left_before.set(0);
                        active.set(0);
                    },
                }
            }
            ul {
                id: "{id}-rows",
                class: "choices",
                role: "listbox",
                tabindex: if has_field { "-1" } else { "0" },
                aria_label: name,
                aria_activedescendant: active_id.filter(|_| !has_field),
                {rows}
            }
            // If the text here changes while a person types, screen readers
            // announce the new text.
            div {
                class: "below-choices",
                role: "status",
                "data-announce": "",
                // The focus stays in the text field during a click. If the
                // focus left the field, a phone would close its on-screen
                // keyboard and open it again.
                onmousedown: |press| press.prevent_default(),
                if drawn == 0 {
                    p { {nothing_matches} }
                } else if number_on_button > 0 {
                    // After the last choices appear, the button is hidden. It
                    // keeps its words, its size, and its place. If a choice
                    // took that place, the second click of a double click would
                    // pick the choice.
                    button {
                        r#type: "button",
                        class: "show-more",
                        "data-hidden": left_out == 0,
                        "data-control": "{id}-show-more",
                        // Without these lines, the Enter key would pick the
                        // active choice instead of pressing this button. Escape
                        // still closes the list.
                        onkeydown: |press| {
                            if press.key() != Key::Escape {
                                press.stop_propagation();
                            }
                        },
                        onclick: show_more,
                        {more.call(number_on_button)?}
                    }
                }
            }
        }
    }
}

fn is_pick_key(key: &Key) -> bool {
    *key == Key::Enter || *key == Key::Character(" ".to_owned())
}

struct SearchableChoices {
    choices: Vec<Choice>,
    search: SearchList,
}

impl SearchableChoices {
    fn new(choices: Vec<Choice>) -> Self {
        let search = SearchList::new(choices.iter().map(|choice| [&choice.label]));
        Self { choices, search }
    }

    // Returns the choices to draw, up to the number in `most`. Also returns the
    // number of matching choices that are left out. If nothing is typed and the
    // picked choice is not among the first 50, the picked choice moves to the
    // top. In the results of a search, better matches stay above the picked
    // choice.
    fn find(&self, typed: &str, picked: Option<&str>, most: usize) -> (Vec<&Choice>, usize) {
        let positions = self.search.find(typed).into_iter();
        let mut found: Vec<_> = positions
            .filter_map(|position| self.choices.get(position))
            .collect();
        let is_picked = |choice: &&Choice| Some(choice.value.as_str()) == picked;
        let place = found.iter().position(is_picked);

        // The picked choice stays at the top after a person shows more choices.
        // The other rows then keep their places.
        if let Some(place) =
            place.filter(|place| typed.trim().is_empty() && *place >= CHOICES_PER_STEP)
        {
            let choice = found.remove(place);
            found.insert(0, choice);
        }

        let left_out = found.len().saturating_sub(most);
        found.truncate(most);
        (found, left_out)
    }
}
