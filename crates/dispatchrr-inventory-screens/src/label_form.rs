//! Draws the form that gives a car a label code. The form also changes the code
//! of a car that already has one.

use dioxus::prelude::*;
use dispatchrr_core::{FluentArgs, MessageError, PermanentId};
use dispatchrr_equipment::{CarChange, ChangeProblem, InventoryItem, ItemKeys};
use dispatchrr_web_shell::browser::BrowserTask;
use dispatchrr_web_shell::form::{Form, Problem, SaveTask, TextField, TextKind};
use dispatchrr_web_shell::words::{message, message_with};
use serde_json::{Map, Value};

use crate::item_text::{label_code, name};

// This is the `id` of the text field.
const FIELD: &str = "label-code";

/// Sends one change to the server. If the server refuses the change, the error
/// has the reason. If nothing was saved for another reason, such as a broken
/// connection, the error is `None`.
pub type ChangeTask = BrowserTask<Result<(), Option<ChangeProblem>>>;

/// Connects the label form to the server.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LabelMaker {
    /// Looks up the next free label code, such as `0048`. If the layout has run
    /// out of codes, the answer is `None`.
    pub next_code: Callback<(), Option<String>>,
    /// Saves a change. Before the task ends, it also gets the newest list. The
    /// screen then shows the new label.
    pub save: Callback<CarChange, ChangeTask>,
}

/// Holds what the label form needs to know about a car.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CarToLabel {
    /// The permanent ID of the car.
    pub(crate) id: PermanentId,
    /// The next free label code.
    pub(crate) next_code: Option<String>,
}

impl LabelMaker {
    /// Looks up an item in the list. If the item cannot get a label here, the
    /// answer is `None`.
    // TODO: Let a person give a locomotive a label. `CarChange` can change only
    // cars.
    pub(crate) fn find(&self, item: &InventoryItem) -> Option<CarToLabel> {
        let uses_labels = item.needs_label_code || item.label_code.is_some();
        let is_car = matches!(item.keys, ItemKeys::Car(_));

        if !uses_labels || !is_car {
            return None;
        }

        // Without a permanent ID, nobody can change the car.
        Some(CarToLabel {
            id: item.id?,
            next_code: self.next_code.call(()),
        })
    }
}

/// Draws the form for `item`. After a save, the form calls `on_saved` with the
/// item and its new label code.
// TODO: Let a person take a label off a car, or give a car the label of a set.
#[component]
pub(crate) fn LabelForm(
    item: InventoryItem,
    car: CarToLabel,
    labels: LabelMaker,
    on_saved: EventHandler<InventoryItem>,
    on_cancel: EventHandler<()>,
) -> Element {
    let next_code = car.next_code.unwrap_or_default();
    let typed = use_signal(|| next_code.clone());
    let car_name = name(&item);

    let save = move |()| -> SaveTask {
        let (item, digits) = (item.clone(), next_code.len());

        Box::pin(async move {
            // If a person types `48`, the label is `0048`.
            let code = match typed().trim() {
                "" => return Err(refuse(message("inventory-fill-in-label"))),
                typed => format!("{typed:0>digits$}"),
            };

            let change = CarChange::Change {
                record: car.id,
                was: label_field(item.label_code.clone().unwrap_or_default()),
                now: label_field(code.clone()),
            };

            match labels.save.call(change).await {
                Ok(()) => {
                    on_saved.call(InventoryItem {
                        label_code: Some(code),
                        ..item
                    });
                    Ok(())
                }
                // The form has a message of its own for this case.
                Err(None) => Err(Vec::new()),
                Err(Some(problem)) => Err(refuse(describe(&problem, &code))),
            }
        })
    };

    rsx! {
        section { class: "label-form", aria_labelledby: "label-form-title", tabindex: "-1",
            h2 { id: "label-form-title",
                {message("inventory-label")?}
                " "
                span { class: "plate", translate: "no", {car_name} }
            }
            Form { save, on_cancel,
                TextField {
                    name: FIELD,
                    label: message("inventory-the-label")?,
                    example: "",
                    kind: TextKind::Number,
                    text: typed,
                }
            }
        }
    }
}

/// Tells a person that the label is saved, and what to write on it. The screen
/// moves the keyboard focus here.
#[component]
pub(crate) fn SavedLabel(item: InventoryItem) -> Element {
    let label = label_code(&item).unwrap_or_default();
    let mut args = FluentArgs::new();
    args.set("car", name(&item));
    args.set("label", label.as_str());

    rsx! {
        div { class: "saved-label", tabindex: "-1",
            p { {message_with("inventory-label-saved", &args)?} }
            p {
                {message("inventory-write-on-label")?}
                " "
                span { class: "label-code", translate: "no", {label} }
            }
        }
    }
}

fn label_field(code: String) -> Map<String, Value> {
    Map::from_iter([("label_code".to_owned(), Value::String(code))])
}

// TODO: Give each of the other reasons a message of its own. A comment with
// digits that look like a label code is one of these reasons. A person cannot
// see now that the comment is the problem.
fn describe(problem: &ChangeProblem, code: &str) -> Result<String, MessageError> {
    let mut args = FluentArgs::new();

    match problem {
        ChangeProblem::CodeInUse { .. } => {
            args.set("label", code);
            message_with("inventory-label-in-use", &args)
        }
        ChangeProblem::BadLabelCode { digits } => {
            args.set("digits", digits.get());
            message_with("inventory-label-digits", &args)
        }
        ChangeProblem::RefusedValues { .. } => message("inventory-label-too-long"),
        _ => message("inventory-label-refused"),
    }
}

// If a text is missing, the person sees the reason in its place.
fn refuse(text: Result<String, MessageError>) -> Vec<Problem> {
    vec![Problem {
        field: Some(FIELD),
        text: text.unwrap_or_else(|error| error.to_string()),
    }]
}
