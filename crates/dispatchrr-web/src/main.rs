//! Dispatch-R's web page. A browser runs this program.

// The workspace sets this too. Repeating it here keeps the rule if this crate's
// Cargo.toml stops using the workspace lints.
#![forbid(unsafe_code)]

use dioxus::prelude::*;
use dispatchrr_core::TextFile;
use dispatchrr_inventory_screens::{LayoutItems, SHOP};
use dispatchrr_web_shell::Home;
use dispatchrr_web_shell::backup_message::Backups;
use dispatchrr_web_shell::browser::{download, show_page};
use dispatchrr_web_shell::frame::Job;
use dispatchrr_web_shell::looks::Look;
use dispatchrr_web_shell::requests::RequestTimes;
use dispatchrr_web_shell::words::{self, date_and_time, time_or_day};

const JOBS: &[Job] = &[SHOP];

const LOOKS: &[Look] = &[dispatchrr_look_friendly::LOOK];

fn main() {
    #[cfg(feature = "markers")]
    show_markers();
    dioxus::launch(page);
}

#[cfg(feature = "markers")]
fn show_markers() {
    use tracing_subscriber::filter::filter_fn;
    use tracing_subscriber::prelude::*;

    // [Dioxus](https://dioxuslabs.com/) has markers of its own. If the page
    // recorded those markers too, the page would slow down.
    let is_ours = filter_fn(|marker| marker.target().starts_with("dispatchrr"));
    let markers = tracing_web::performance_layer().with_filter(is_ours);
    tracing_subscriber::registry().with(markers).init();
}

fn page() -> Element {
    use_context_provider(|| Backups::new(download, time_or_day, RequestTimes::default()));
    use_context_provider(|| LayoutItems::new(download, date_and_time, RequestTimes::default()));
    let style_sheet = dispatchrr_inventory_screens::STYLE_SHEET;
    show_page(&text_files(), style_sheet, LOOKS, Home, JOBS)
}

fn text_files() -> Vec<TextFile> {
    let files = [
        words::TEXT_FILES,
        dispatchrr_equipment::TEXT_FILES,
        dispatchrr_inventory_screens::TEXT_FILES,
        dispatchrr_look_friendly::TEXT_FILES,
    ];
    files.concat()
}

#[cfg(test)]
mod tests {
    use super::text_files;

    #[test]
    fn the_page_has_the_words_of_every_crate_that_it_uses() {
        let keys = [
            "web-shell-home",
            "equipment-type-boxcar",
            "inventory-road-number",
            "look-friendly-name",
        ];

        for key in keys {
            let has_key = text_files().iter().any(|file| file.text.contains(key));
            assert!(has_key, "{key}");
        }
    }
}
