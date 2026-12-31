//! This example opens a page with a sample form. If you leave the road or the
//! number empty, the form refuses to save. If you fill in both, the save takes
//! half a second.
//!
//! ```sh
//! dx serve --web --package dispatchrr-web-shell --example form_parts
//! ```

use std::time::Duration;

use dioxus::prelude::*;
use dispatchrr_core::{FluentArgs, MessageError, TextFile};
use dispatchrr_web_shell::browser::show_page;
use dispatchrr_web_shell::form::{Form, Problem, SaveTask, TextField, TextKind};
use dispatchrr_web_shell::option_group::{GroupOption, GroupShape, OptionGroup};
use dispatchrr_web_shell::picker::Choice;
use dispatchrr_web_shell::suggestions::Suggestions;
use dispatchrr_web_shell::words::{TEXT_FILES, message, message_with};
use futures_timer::Delay;

const EXAMPLE_TEXT_FILES: &[TextFile] = &[
    TextFile {
        language: "en-GB",
        path: "crates/dispatchrr-web-shell/i18n/en-GB/example-form.ftl",
        text: include_str!("../i18n/en-GB/example-form.ftl"),
    },
    TextFile {
        language: "en-US",
        path: "crates/dispatchrr-web-shell/i18n/en-US/example-form.ftl",
        text: include_str!("../i18n/en-US/example-form.ftl"),
    },
];

const COMMON_LENGTHS: [&str; 4] = ["40", "50", "60", "86"];
const SAVE_TIME: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Unit {
    ScaleFeet,
    Inches,
    Metric,
}

fn main() {
    dioxus::launch(page);
}

fn page() -> Element {
    let look_files = dispatchrr_look_friendly::TEXT_FILES;
    let files = [TEXT_FILES, look_files, EXAMPLE_TEXT_FILES].concat();
    let looks = &[dispatchrr_look_friendly::LOOK];
    show_page(&files, "", looks, || rsx! { Example {} }, &[])
}

#[component]
fn Example() -> Element {
    let road = use_signal(String::new);
    let number = use_signal(String::new);
    let mut saves = use_signal(|| 0);
    let mut result = use_signal(String::new);
    let title = message("example-form-title")?;

    let save = move |()| -> SaveTask {
        Box::pin(async move {
            let problems = find_problems(&road(), &number());

            if !problems.is_empty() {
                return Err(problems);
            }

            Delay::new(SAVE_TIME).await;
            saves += 1;
            let mut args = FluentArgs::new();
            args.set("count", saves());
            result.set(text_or_problem(message_with("example-form-saved", &args)));
            Ok(())
        })
    };

    rsx! {
        document::Title { "{title} - Dispatch-R" }
        h1 { {title} }
        p { role: "status", {result} }
        Form {
            save,
            on_cancel: move |()| result.set(text_or_problem(message("example-form-cancel"))),
            Fields { road, number }
        }
    }
}

#[component]
fn Fields(road: Signal<String>, number: Signal<String>) -> Element {
    let description = use_signal(String::new);
    let length = use_signal(String::new);
    let unit = use_signal(|| Unit::ScaleFeet);
    let gets_label = use_signal(|| true);

    rsx! {
        TextField {
            name: "road",
            label: message("example-form-road")?,
            example: message("example-form-road-hint")?,
            text: road,
        }
        TextField {
            name: "number",
            label: message("example-form-number")?,
            example: message("example-form-number-hint")?,
            text: number,
        }
        TextField {
            name: "description",
            label: message("example-form-description")?,
            example: message("example-form-description-hint")?,
            kind: TextKind::Lines,
            text: description,
        }
        TextField {
            name: "length",
            label: message("example-form-length")?,
            example: message("example-form-length-hint")?,
            kind: TextKind::Number,
            text: length,
        }
        OptionGroup {
            name: "unit",
            label: message("example-form-unit")?,
            shape: GroupShape::Buttons,
            options: vec![
                option(Unit::ScaleFeet, "scale-feet", message("example-form-scale-feet")?),
                option(Unit::Inches, "inches", message("example-form-inches")?),
                option(Unit::Metric, "cm", message("example-form-cm")?),
            ],
            picked: unit,
        }
        // The common lengths are in scale feet.
        if unit() == Unit::ScaleFeet {
            Suggestions {
                name: "common-length",
                label: message("example-form-common-lengths")?,
                choices: COMMON_LENGTHS.into_iter().map(length_choice).collect::<Result<Vec<_>, _>>()?,
                text: length,
            }
        }
        OptionGroup {
            name: "label",
            label: message("example-form-label")?,
            shape: GroupShape::Rows,
            options: vec![
                GroupOption {
                    detail: Some("0048".to_owned()),
                    ..option(true, "new", message("example-form-new-label")?)
                },
                option(false, "none", message("example-form-no-label")?),
            ],
            picked: gets_label,
        }
    }
}

fn length_choice(length: &str) -> Result<Choice, MessageError> {
    let mut args = FluentArgs::new();
    args.set("length", length);
    Ok(Choice {
        value: length.to_owned(),
        label: message_with("example-form-feet", &args)?,
    })
}

fn option<T>(value: T, name: &'static str, label: String) -> GroupOption<T> {
    GroupOption {
        value,
        name,
        label,
        detail: None,
    }
}

fn find_problems(road: &str, number: &str) -> Vec<Problem> {
    let mut problems = Vec::new();

    if road.trim().is_empty() {
        problems.push(Problem {
            field: Some("road"),
            text: text_or_problem(message("example-form-needs-road")),
        });
    }

    if number.trim().is_empty() {
        problems.push(Problem {
            field: Some("number"),
            text: text_or_problem(message("example-form-needs-number")),
        });
    }

    problems
}

fn text_or_problem(text: Result<String, MessageError>) -> String {
    text.unwrap_or_else(|problem| problem.to_string())
}
