//! Draws the frame around every screen in the Realistic look. The list of jobs
//! looks like a wooden letter board. The bottom bar looks like a steel panel,
//! and the settings panel looks like a card from a file drawer.
//!
//! The list of cars and locomotives looks like a printed form on a clipboard,
//! and the search box above the list looks like a strip of paper.
//!
//! TODO: Draw the Home page, the forms, the pickers, and the message about
//! failed backups. This look has no styles for them yet. Until these parts are
//! drawn, only example pages should offer this look.

// The workspace forbids unsafe code too. If this crate's Cargo.toml stops using
// the workspace lints, this line still forbids unsafe code.
#![forbid(unsafe_code)]

use dispatchrr_core::TextFile;
use dispatchrr_web_shell::looks::Look;
use dispatchrr_web_shell::words::message;

/// The name of the look is in these text files.
pub const TEXT_FILES: &[TextFile] = &[
    TextFile {
        language: "en-GB",
        path: "crates/dispatchrr-look-realistic/i18n/en-GB/dispatchrr-look-realistic.ftl",
        text: include_str!("../i18n/en-GB/dispatchrr-look-realistic.ftl"),
    },
    TextFile {
        language: "en-US",
        path: "crates/dispatchrr-look-realistic/i18n/en-US/dispatchrr-look-realistic.ftl",
        text: include_str!("../i18n/en-US/dispatchrr-look-realistic.ftl"),
    },
];

/// The Realistic look. A page puts this value in its list of looks.
pub const LOOK: Look = Look {
    name: "real",
    label: || message("look-realistic-name"),
    style_sheet: concat!(
        include_str!("realistic.css"),
        include_str!("list.css"),
        include_str!("search.css")
    ),
};
