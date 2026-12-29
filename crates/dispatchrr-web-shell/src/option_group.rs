//! Draws radio buttons. A person picks one of a few options.

use dioxus::prelude::*;

use crate::settings::saved_as;

/// Describes one of the options that a person can pick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupOption<T> {
    /// The caller gets this value if the person picks the option.
    pub value: T,
    /// Names the option in the page's code. Use a different name for each
    /// option of a group.
    pub name: &'static str,
    /// Holds the words of the option.
    pub label: String,
    /// Holds a short text, such as a label code. The group shows this text
    /// after the words of the option.
    pub detail: Option<String>,
}

/// Selects how an [`OptionGroup`] looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupShape {
    /// Each option has a row of its own.
    Rows,
    /// The options look like push buttons beside each other. Only screen
    /// readers read the label of the group. Use this shape only if the options
    /// and the field beside them make the choice clear.
    Buttons,
}

/// Lets a person pick one of a few options in a form. The page may have only
/// one group with this `name`.
#[component]
pub fn OptionGroup<T: Copy + PartialEq + 'static>(
    name: &'static str,
    label: String,
    shape: GroupShape,
    options: Vec<GroupOption<T>>,
    picked: Signal<T>,
) -> Element {
    let (class, label_class) = match shape {
        GroupShape::Rows => ("option-rows", "field-name"),
        GroupShape::Buttons => ("option-buttons", "hidden-text"),
    };

    let options = draw_options(name, "option", options, picked, None)?;

    rsx! {
        fieldset { class,
            legend { class: label_class, {label} }
            {options}
        }
    }
}

/// Draws a radio button for each option. `class` is the CSS class of each
/// option. If a person picks an option, this function calls `save` with the
/// name of the group and the name of the option.
pub(crate) fn draw_options<T: Copy + PartialEq + 'static>(
    group: &'static str,
    class: &'static str,
    options: Vec<GroupOption<T>>,
    mut picked: Signal<T>,
    save: Option<fn(&str, &str)>,
) -> Element {
    rsx! {
        for option in options {
            label { key: "{option.name}", class, r#for: "{group}-{option.name}",
                input {
                    id: "{group}-{option.name}",
                    r#type: "radio",
                    name: group,
                    value: option.name,
                    checked: picked() == option.value,
                    "data-control": "{group}-{option.name}",
                    "data-setting": save.map(|_| format!("{}={}", saved_as(group), option.name)),
                    onchange: move |_| {
                        picked.set(option.value);

                        if let Some(save) = save {
                            save(group, option.name);
                        }
                    },
                }
                span { {option.label} }
                if let Some(detail) = option.detail {
                    span { class: "option-detail", {detail} }
                }
            }
        }
    }
}
