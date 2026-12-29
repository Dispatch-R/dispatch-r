//! Draws a form, its text fields, and its Save and Cancel buttons. If a save
//! fails, the form lists the reasons above the fields. Each wrong field also
//! shows why its value was refused.
//!
//! Among the form crates for [Dioxus](https://dioxuslabs.com/), dioform draws
//! nothing, and the fields of dioxus-typed-forms never point to their messages.
//! The fields of dioxus-field do, but that crate has no list of problems.

use dioxus::core::queue_effect;
use dioxus::prelude::*;

use crate::browser::{BrowserTask, show_from_top};
use crate::words::message;

/// Holds one reason why a save failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Holds the `name` of the [`TextField`] that has the wrong value. If the
    /// save failed for another reason, this part is `None`.
    pub field: Option<&'static str>,
    /// Describes the problem in the reader's language.
    pub text: String,
}

/// Saves what the person typed. If the save fails, it returns the reasons.
pub type SaveTask = BrowserTask<Result<(), Vec<Problem>>>;

// Shares the problems of the last save with the fields of the form.
#[derive(Clone, Copy)]
struct FormProblems(Signal<Vec<Problem>>);

/// Draws a form around the fields and adds a Save button. If the caller passes
/// `on_cancel`, the form also has a Cancel button. A page may have only one
/// form.
#[component]
pub fn Form(
    save: Callback<(), SaveTask>,
    on_cancel: Option<EventHandler<()>>,
    children: Element,
) -> Element {
    let FormProblems(mut problems) = use_context_provider(|| FormProblems(Signal::new(Vec::new())));
    let mut saving = use_signal(|| false);
    // Screen readers announce only new messages. The key of each message
    // includes this value. The value changes with each failed save, which draws
    // new messages.
    let mut is_odd_save = use_signal(|| false);
    let save_failed = message("web-shell-save-failed")?;

    let start_save = move |event: FormEvent| {
        // Without this call, the browser loads the page again.
        event.prevent_default();

        if saving() {
            return;
        }

        saving.set(true);
        let save_failed = save_failed.clone();
        // If the caller removes the form during a save, the page stops this
        // task. The server may still finish the save.
        spawn(async move {
            let found = match save.call(()).await {
                Ok(()) => Vec::new(),
                Err(found) if found.is_empty() => vec![Problem {
                    field: None,
                    text: save_failed,
                }],
                Err(found) => found,
            };

            saving.set(false);
            is_odd_save.toggle();
            problems.set(found);
            queue_effect(|| show_from_top(".form-problems"));
        });
    };

    rsx! {
        form { class: "form", novalidate: true, onsubmit: start_save,
            div { class: "form-status", role: "status", "data-announce": "",
                if !problems.read().is_empty() {
                    ul { class: "form-problems", tabindex: "-1",
                        for (index, problem) in problems().into_iter().enumerate() {
                            li { key: "{is_odd_save}-{index}", {show_problem(index, problem)} }
                        }
                    }
                }
            }
            div { class: "form-fields", {children} }
            div { class: "form-buttons",
                button {
                    r#type: "submit",
                    class: "save-button",
                    // If the button had the `disabled` attribute during a save,
                    // the button would lose the keyboard focus.
                    aria_disabled: saving(),
                    "data-component": "primary-button",
                    "data-control": "save",
                    "data-submits": "",
                    {message("web-shell-save")?}
                }
                if let Some(on_cancel) = on_cancel {
                    button {
                        r#type: "button",
                        class: "cancel-button",
                        aria_disabled: saving(),
                        "data-component": "secondary-button",
                        "data-control": "cancel",
                        onclick: move |_| {
                            if !saving() {
                                on_cancel.call(());
                            }
                        },
                        {message("web-shell-cancel")?}
                    }
                }
                span { role: "status", "data-announce": "",
                    if saving() { {message("web-shell-saving")?} }
                }
            }
        }
    }
}

// If a problem names a field, the text of the problem is a link to that field.
fn show_problem(index: usize, problem: Problem) -> Element {
    let Problem { field, text } = problem;
    let Some(field) = field else {
        return rsx! { {text} };
    };

    rsx! {
        a {
            href: "#{field}",
            "data-control": "form-problem-{index}",
            // Without this call, the page looks for a view with this name.
            onclick: move |click| {
                click.prevent_default();
                show_from_top(&format!("#{field}"));
            },
            {text}
        }
    }
}

/// Lists the types of text that can go in a [`TextField`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TextKind {
    /// The field holds one line of text.
    #[default]
    Line,
    /// The field holds a number. A phone shows its number keyboard.
    Number,
    /// The field holds several lines of text.
    Lines,
}

/// Draws a text field with its label above it. While the field is empty, it
/// shows `example`. `name` is the `id` of the field, and no other element on
/// the page may have the same `id`.
#[component]
pub fn TextField(
    name: &'static str,
    label: String,
    example: String,
    #[props(default)] kind: TextKind,
    text: Signal<String>,
) -> Element {
    let mut text = text;
    let problems = field_problems(name);
    let is_wrong = (!problems.is_empty()).then_some("true");
    let reasons = is_wrong.map(|_| format!("{name}-problems"));
    let on_input = move |event: FormEvent| text.set(event.value());

    rsx! {
        div { class: "field", "data-kind": if kind == TextKind::Lines { "lines" },
            label { class: "field-name", r#for: name, {label} }
            if kind == TextKind::Lines {
                textarea {
                    id: name,
                    class: "field-text",
                    rows: "2",
                    autocomplete: "off",
                    placeholder: example,
                    value: text,
                    aria_invalid: is_wrong,
                    aria_describedby: reasons.clone(),
                    "data-control": name,
                    oninput: on_input,
                }
            } else {
                input {
                    id: name,
                    class: "field-text",
                    r#type: "text",
                    inputmode: (kind == TextKind::Number).then_some("decimal"),
                    autocomplete: "off",
                    placeholder: example,
                    value: text,
                    aria_invalid: is_wrong,
                    aria_describedby: reasons.clone(),
                    "data-control": name,
                    oninput: on_input,
                }
            }
            if let Some(reasons) = reasons {
                div { id: reasons, class: "field-problems",
                    for problem in problems {
                        p { {problem} }
                    }
                }
            }
        }
    }
}

/// Lists the reasons why the last save refused the value of this field.
pub(crate) fn field_problems(name: &str) -> Vec<String> {
    let problems = try_consume_context().map(|FormProblems(problems)| problems());
    let mut problems = problems.unwrap_or_default();
    problems.retain(|problem| problem.field == Some(name));
    problems.into_iter().map(|problem| problem.text).collect()
}
