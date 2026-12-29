//! This example opens a page with three buttons. Each button opens a list of
//! choices. One list is short, one has a text field, and one is so long that
//! the page draws only part of it.
//!
//! ```sh
//! dx serve --web --package dispatchrr-web-shell --example picker
//! ```

use dioxus::prelude::*;
use dispatchrr_core::{FluentArgs, TextFile};
use dispatchrr_web_shell::browser::show_page;
use dispatchrr_web_shell::looks::Look;
use dispatchrr_web_shell::picker::{Choice, Picker};
use dispatchrr_web_shell::words::{TEXT_FILES, message, message_with};

const EXAMPLE_TEXT_FILES: &[TextFile] = &[
    TextFile {
        language: "en-GB",
        path: "crates/dispatchrr-web-shell/i18n/en-GB/example-picker.ftl",
        text: include_str!("../i18n/en-GB/example-picker.ftl"),
    },
    TextFile {
        language: "en-US",
        path: "crates/dispatchrr-web-shell/i18n/en-US/example-picker.ftl",
        text: include_str!("../i18n/en-US/example-picker.ftl"),
    },
];

const LOOKS: &[Look] = &[dispatchrr_look_friendly::LOOK];

const ROADS: [&str; 6] = ["ATSF", "CNW", "GN", "NP", "PRR", "SP"];

fn main() {
    dioxus::launch(page);
}

fn page() -> Element {
    let files = [
        TEXT_FILES,
        dispatchrr_look_friendly::TEXT_FILES,
        EXAMPLE_TEXT_FILES,
    ]
    .concat();
    show_page(&files, "", LOOKS, || rsx! { Example {} }, &[])
}

#[component]
fn Example() -> Element {
    let heading = message("example-picker")?;
    let mut road = use_signal(|| None);
    let mut track = use_signal(|| None);
    let mut place = use_signal(|| Some("bin-1-case-1".to_owned()));
    let roads = ROADS.map(|road| choice(road, road)).to_vec();
    let tracks = (1..=20).map(|track| choice(&format!("track-{track}"), &format!("Track {track}")));

    rsx! {
        document::Title { "{heading} - Dispatch-R" }
        h1 { {heading} }
        div { style: "display: grid; gap: 1rem",
            Picker {
                id: "road",
                name: message("example-road")?,
                find: message("example-find-road")?,
                more: |count| message_with("example-more-roads", &number_of_choices(count)),
                nothing_matches: message("example-no-road-matches")?,
                choices: roads,
                picked: road(),
                on_pick: move |value| road.set(Some(value)),
            }
            Picker {
                id: "track",
                name: message("example-track")?,
                find: message("example-find-track")?,
                more: |count| message_with("example-more-tracks", &number_of_choices(count)),
                nothing_matches: message("example-no-track-matches")?,
                choices: tracks.collect::<Vec<_>>(),
                picked: track(),
                on_pick: move |value| track.set(Some(value)),
            }
            Picker {
                id: "kept-at",
                name: message("example-kept-at")?,
                find: message("example-find-place")?,
                more: |count| message_with("example-more-places", &number_of_choices(count)),
                nothing_matches: message("example-no-place-matches")?,
                choices: places(),
                picked: place(),
                on_pick: move |value| place.set(Some(value)),
            }
        }
    }
}

fn places() -> Vec<Choice> {
    let bins = (1..=10).flat_map(|bin| (1..=8).map(move |case| (bin, case)));
    let places = bins.map(|(bin, case)| {
        choice(
            &format!("bin-{bin}-case-{case}"),
            &format!("Storage bin {bin} › Case A{case}"),
        )
    });
    places.collect()
}

fn choice(value: &str, label: &str) -> Choice {
    Choice {
        value: value.to_owned(),
        label: label.to_owned(),
    }
}

fn number_of_choices(count: usize) -> FluentArgs<'static> {
    let mut args = FluentArgs::new();
    args.set("count", count);
    args
}
