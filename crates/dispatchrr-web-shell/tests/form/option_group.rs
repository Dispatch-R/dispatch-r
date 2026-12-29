//! Checks the groups of options in a form.

use dioxus::core::{ElementId, NoOpMutations};
use dioxus::prelude::*;
use dioxus_html::{SerializedHtmlEventConverter, set_event_converter};
use dispatchrr_web_shell::option_group::{GroupOption, GroupShape, OptionGroup};

use crate::events::{control, send};
use crate::form_data;

#[component]
fn Page() -> Element {
    rsx! {
        OptionGroup {
            name: "label",
            label: "[Label]",
            shape: GroupShape::Rows,
            options: options(Some("[0048]")),
            picked: use_signal(|| 1),
        }
        OptionGroup {
            name: "unit",
            label: "[Unit]",
            shape: GroupShape::Buttons,
            options: options(None),
            picked: use_signal(|| 2),
        }
    }
}

fn options(detail: Option<&str>) -> Vec<GroupOption<u8>> {
    let first = GroupOption {
        value: 1,
        name: "first",
        label: "[First]".to_owned(),
        detail: detail.map(ToOwned::to_owned),
    };
    let second = GroupOption {
        value: 2,
        name: "second",
        label: "[Second]".to_owned(),
        detail: None,
    };
    vec![first, second]
}

/// Lists the picked radio buttons, such as `unit-second`.
fn picked(page: &VirtualDom) -> Vec<&'static str> {
    let html = dioxus_ssr::render(page);
    let is_picked = |name: &&str| {
        let control = format!(r#"data-control="{name}""#);
        let tag = html.split('<').find(|tag| tag.contains(&control));
        let tag = tag.unwrap_or_default();
        assert!(tag.contains(r#"type="radio""#), "{tag}");
        tag.contains("checked=true")
    };
    let names = ["label-first", "label-second", "unit-first", "unit-second"];
    names.into_iter().filter(is_picked).collect()
}

fn pick(page: &mut VirtualDom, control: Option<ElementId>) {
    assert!(control.is_some(), "the page has no such radio button");
    send(page, control.unwrap_or_default(), "change", form_data(""));
    page.render_immediate(&mut NoOpMutations);
}

#[test]
fn a_person_picks_one_option_of_each_choice() {
    set_event_converter(Box::new(SerializedHtmlEventConverter));
    let mut page = VirtualDom::new(Page);
    let changes = page.rebuild_to_vec();
    let label_second = control("label-second", &changes);
    let unit_first = control("unit-first", &changes);
    assert_eq!(picked(&page), ["label-first", "unit-second"]);

    pick(&mut page, label_second);
    assert_eq!(picked(&page), ["label-second", "unit-second"]);
    pick(&mut page, unit_first);
    assert_eq!(picked(&page), ["label-second", "unit-first"]);
}

#[test]
fn a_choice_shows_its_label_and_its_options() {
    let mut page = VirtualDom::new(Page);
    page.rebuild_in_place();
    let page = dioxus_ssr::render(&page);
    let rows = r#"<legend class="field-name">[Label]</legend>"#;
    let buttons = r#"<legend class="hidden-text">[Unit]</legend>"#;
    let option = r#"</span><span class="option-detail">[0048]</span></label>"#;
    let option = format!("<span>[First]{option}");
    // The browser joins the radio buttons with the same name into a group.
    let radio = r#"type="radio" name="unit" value="second""#;

    // The accessibility checklist asks for a label with a `for` attribute.
    let label = r#"<label class="option" for="unit-second"><input id="unit-second""#;

    for text in [rows, buttons, option.as_str(), radio, label] {
        assert!(page.contains(text), "{text} is missing: {page}");
    }

    assert_eq!(page.matches("option-detail").count(), 1);
}
