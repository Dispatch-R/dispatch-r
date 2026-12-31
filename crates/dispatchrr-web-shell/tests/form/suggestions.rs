//! Checks the buttons that fill in a text field.

use dioxus::core::NoOpMutations;
use dioxus::prelude::*;
use dioxus_html::{SerializedHtmlEventConverter, set_event_converter};
use dispatchrr_web_shell::form::TextField;
use dispatchrr_web_shell::picker::Choice;
use dispatchrr_web_shell::suggestions::Suggestions;

use crate::events::{click, control, send};
use crate::form_data;

#[component]
fn Page(lengths: Vec<&'static str>) -> Element {
    let text = use_signal(String::new);
    let choices = lengths.iter().map(|length| Choice {
        value: (*length).to_owned(),
        label: format!("[{length} ft]"),
    });

    rsx! {
        TextField { name: "length", label: "[Length]", example: "", text }
        Suggestions {
            name: "common-length",
            label: "[Common lengths]",
            choices: choices.collect::<Vec<_>>(),
            text,
        }
    }
}

fn page(lengths: Vec<&'static str>) -> VirtualDom {
    set_event_converter(Box::new(SerializedHtmlEventConverter));
    VirtualDom::new_with_props(Page, PageProps { lengths })
}

fn text_in_field(page: &VirtualDom) -> Option<String> {
    let html = dioxus_ssr::render(page);
    let (_, field) = html.split_once(r#" value=""#)?;
    field.split('"').next().map(ToOwned::to_owned)
}

#[test]
fn a_click_replaces_the_text_in_the_field() {
    let mut page = page(vec!["40", "60"]);
    let changes = page.rebuild_to_vec();
    let field = control("length", &changes).unwrap();
    let sixty = control("common-length-60", &changes).unwrap();
    assert_eq!(text_in_field(&page).unwrap(), "");

    send(&page, field, "input", form_data("62"));
    page.render_immediate(&mut NoOpMutations);
    assert_eq!(text_in_field(&page).unwrap(), "62");
    click(&page, sixty);
    page.render_immediate(&mut NoOpMutations);
    assert_eq!(text_in_field(&page).unwrap(), "60");
}

#[test]
fn a_screen_reader_hears_what_the_buttons_are_for() {
    let mut page = page(vec!["40"]);
    page.rebuild_in_place();
    let html = dioxus_ssr::render(&page);
    let group = r#"role="group" aria-label="[Common lengths]""#;
    assert!(html.contains(group), "{html}");
    // Without `type="button"`, a click on the button would save the form.
    assert!(html.contains(r#"<button type="button""#), "{html}");
}

#[test]
fn a_field_without_suggestions_has_no_empty_group() {
    let mut page = page(vec![]);
    page.rebuild_in_place();
    let html = dioxus_ssr::render(&page);
    assert!(!html.contains("group"), "{html}");
}
