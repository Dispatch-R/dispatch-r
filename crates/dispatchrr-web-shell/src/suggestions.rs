//! Draws a row of buttons for a text field. Each button fills the field with a
//! text that people often type.
//!
//! HTML has an element for this job, `datalist`. We do not use it, because a
//! page cannot change the size or the colors of the choices in a `datalist`.
//!
//! An [`OptionGroup`](crate::option_group::OptionGroup) looks similar, but one
//! of its options stays picked. After a click on one of the buttons here, only
//! the text in the field changes.

use dioxus::prelude::*;

use crate::picker::Choice;

/// Draws a button for each choice. A click puts the choice's `value` into
/// `text`. Give the [`TextField`](crate::form::TextField) above the buttons the
/// same `text`. A person can still type any other text there.
#[component]
pub fn Suggestions(
    /// The `data-control` of each button starts with this name. Use a different
    /// name for each row of buttons on the page.
    name: &'static str,
    /// Screen readers announce this text as the name of the row of buttons. An
    /// example is "Common lengths".
    label: String,
    choices: Vec<Choice>,
    text: Signal<String>,
) -> Element {
    if choices.is_empty() {
        return rsx! {};
    }

    let mut text = text;

    rsx! {
        div { class: "suggestions", role: "group", aria_label: label,
            for Choice { value , label } in choices {
                button {
                    key: "{value}",
                    r#type: "button",
                    class: "suggestion",
                    "data-control": "{name}-{value}",
                    onclick: move |_| text.set(value.clone()),
                    {label}
                }
            }
        }
    }
}
