//! The tests in this folder draw pages. This module makes the settings for
//! those pages.

use dioxus::prelude::*;
use dispatchrr_web_shell::looks::Look;
use dispatchrr_web_shell::settings::{Settings, Theme};

/// The looks that a person can pick on a test page.
pub const LOOKS: &[Look] = &[
    Look {
        name: "friendly",
        label: || Ok("Friendly".to_owned()),
        style_sheet: "",
    },
    Look {
        name: "real",
        label: || Ok("Realistic".to_owned()),
        style_sheet: "",
    },
];

/// Returns the settings for a test page. The page does not save a person's
/// choices.
pub fn use_settings() -> Settings {
    Settings {
        looks: LOOKS,
        look: use_signal(|| "friendly"),
        theme: use_signal(Theme::default),
        save: |_, _| {},
    }
}
