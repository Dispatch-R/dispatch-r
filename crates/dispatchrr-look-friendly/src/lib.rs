//! Draws Dispatch-R's screens in the Friendly look. The look has plain colors
//! and buttons that are easy to see.

// The workspace forbids unsafe code too. If this crate's Cargo.toml stops using
// the workspace lints, this line still forbids unsafe code.
#![forbid(unsafe_code)]

use dispatchrr_core::TextFile;
use dispatchrr_web_shell::looks::Look;
use dispatchrr_web_shell::words::message;

/// These text files have the name of the look.
pub const TEXT_FILES: &[TextFile] = &[
    TextFile {
        language: "en-GB",
        path: "crates/dispatchrr-look-friendly/i18n/en-GB/dispatchrr-look-friendly.ftl",
        text: include_str!("../i18n/en-GB/dispatchrr-look-friendly.ftl"),
    },
    TextFile {
        language: "en-US",
        path: "crates/dispatchrr-look-friendly/i18n/en-US/dispatchrr-look-friendly.ftl",
        text: include_str!("../i18n/en-US/dispatchrr-look-friendly.ftl"),
    },
];

/// The Friendly look. A page puts this value in its list of looks.
pub const LOOK: Look = Look {
    name: "friendly",
    label: || message("look-friendly-name"),
    style_sheet: concat!(
        include_str!("friendly.css"),
        include_str!("form.css"),
        include_str!("picker.css")
    ),
};
