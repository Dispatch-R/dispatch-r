//! The whole page of Dispatch-R, with Home and the shop, drawn without a
//! browser. The page downloads from the running server.

use std::time::Duration;

use dioxus::prelude::*;
use dispatchrr_inventory_screens::{LayoutItems, SHOP};
use dispatchrr_web_shell::Home;
use dispatchrr_web_shell::backup_message::Backups;
use dispatchrr_web_shell::frame::show_frame;
use dispatchrr_web_shell::requests::RequestTimes;
use dispatchrr_web_shell::words::Words;

use crate::download::download;
use crate::page_settings::use_settings;
use crate::screen;
use crate::server::LONGEST_WAIT;

pub const TIMES: RequestTimes = RequestTimes {
    pause: Duration::from_millis(50),
    longest_answer: LONGEST_WAIT,
};

#[component]
fn Page() -> Element {
    let files = [
        dispatchrr_web_shell::words::TEXT_FILES,
        dispatchrr_equipment::TEXT_FILES,
        dispatchrr_inventory_screens::TEXT_FILES,
    ];
    let words = Words::new(&files.concat(), &[])?;
    use_context_provider(|| words);
    use_context_provider(|| {
        let time_or_day = |minute| Ok(format!("[8:{minute:02} PM]"));
        Backups::new(download, time_or_day, TIMES)
    });
    use_context_provider(|| {
        let date_and_time = |_| Ok(("[a day]".to_owned(), "[a time]".to_owned()));
        LayoutItems::new(download, date_and_time, TIMES)
    });
    let fragment: Signal<String> = use_context();
    show_frame(Home, &[SHOP], &fragment(), use_settings())
}

// The state is the end of the web address, such as `#shop`.
pub type Screen = screen::Screen<String>;

/// Opens the page at the end of a web address, such as `#home`.
pub fn open_page(address: &str) -> Screen {
    let mut page = Screen::draw(VirtualDom::new(Page), address.to_owned());
    page.longest_wait = LONGEST_WAIT;
    page
}
