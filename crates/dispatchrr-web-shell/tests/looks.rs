//! Tests the list of looks that a person can choose for the page.

mod common;

use dioxus::prelude::*;
use dispatchrr_web_shell::looks::{choose_look, find_look};
use dispatchrr_web_shell::settings::Settings;
use dispatchrr_web_shell::words::{TEXT_FILES, Words};

use common::{LOOKS, use_settings};

#[component]
fn Panel(count: usize, chosen: &'static str) -> Element {
    let words = Words::new(TEXT_FILES, &["en-GB".to_owned()])?;
    use_context_provider(|| words);
    choose_look(Settings {
        looks: LOOKS.get(..count).unwrap_or_default(),
        look: use_signal(|| chosen),
        ..use_settings()
    })
}

#[test]
fn a_person_can_choose_between_two_looks() {
    let panel = dioxus_ssr::render_element(rsx! { Panel { count: 2, chosen: "real" } });
    let choices: Vec<_> = panel.split("<label").skip(1).collect();
    let [friendly, real] = choices[..] else {
        panic!("{panel}");
    };
    assert!(
        friendly.contains(r#"data-setting="dr-look=friendly""#),
        "{friendly}"
    );
    assert!(friendly.contains("Friendly"), "{friendly}");
    assert!(!friendly.contains("checked=true"), "{friendly}");
    assert!(real.contains(r#"data-setting="dr-look=real""#), "{real}");
    assert!(real.contains("Realistic"), "{real}");
    assert!(real.contains("checked=true"), "{real}");
}

#[test]
fn a_page_with_one_look_offers_no_choice() {
    let panel = dioxus_ssr::render_element(rsx! { Panel { count: 1, chosen: "friendly" } });
    assert!(!panel.contains("<input"), "{panel}");
}

#[test]
fn a_page_without_a_saved_look_uses_the_first_one() {
    let found = |saved| find_look(LOOKS, saved).map(|look| look.name);
    assert_eq!(found(Some("real")), Some("real"));
    assert_eq!(found(Some("cartoon")), Some("friendly"));
    assert_eq!(found(None), Some("friendly"));
}
