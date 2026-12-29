//! Lets a person choose how the page looks.

use dioxus::prelude::*;
use dispatchrr_core::MessageError;

use crate::option_group::GroupOption;
use crate::settings::{Settings, draw_choices};
use crate::words::message;

pub(crate) const LOOK_SETTING: &str = "look";

/// A look, such as Friendly, sets the fonts, borders, and colors of every
/// screen.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    /// The name that the browser saves for this look, such as `friendly`.
    pub name: &'static str,
    /// Returns the look's name in the reader's language. The settings panel
    /// shows this name in the list of looks.
    pub label: fn() -> Result<String, MessageError>,
    /// The CSS with the look's colors, fonts, and borders.
    pub style_sheet: &'static str,
}

/// Finds the look that a person saved. If the person has not saved a look, or
/// if the page no longer has the saved look, this function returns the first
/// look in the list.
///
/// TODO: Return the layout's default look instead of the first look. The person
/// who sets up the layout needs a place to choose the default look.
pub fn find_look<'a>(looks: &'a [Look], saved: Option<&str>) -> Option<&'a Look> {
    let found = looks.iter().find(|look| Some(look.name) == saved);
    found.or_else(|| looks.first())
}

/// Draws the list of looks. If there are fewer than two looks, this function
/// draws nothing.
///
/// # Errors
///
/// If a message is missing from the translation files, this function returns a
/// [`MessageError`].
pub fn choose_look(settings: Settings) -> Element {
    if settings.looks.len() < 2 {
        return VNode::empty();
    }

    let choices = settings.looks.iter().map(|look| {
        let label = (look.label)()?;
        Ok(GroupOption {
            value: look.name,
            name: look.name,
            label,
            detail: None,
        })
    });
    let choices = choices.collect::<Result<Vec<_>, MessageError>>()?;
    let heading = message("web-shell-look")?;
    draw_choices(
        LOOK_SETTING,
        &heading,
        choices,
        settings.look,
        settings.save,
    )
}
