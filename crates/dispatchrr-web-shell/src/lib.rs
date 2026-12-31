//! Draws the frame around every screen in Dispatch-R's web page. This crate
//! also draws the parts of a form.

// The workspace sets this too. Repeating it here keeps the rule if this crate's
// Cargo.toml stops using the workspace lints.
#![forbid(unsafe_code)]

pub mod backup_message;
mod bottom_bar;
pub mod browser;
pub mod form;
pub mod frame;
mod home;
mod icons;
pub mod looks;
pub mod option_group;
pub mod picker;
mod popup;
pub mod requests;
pub mod settings;
pub mod suggestions;
pub mod views;
pub mod words;

pub use home::Home;
