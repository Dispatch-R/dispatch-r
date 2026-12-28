//! Reads the settings that a person confirmed when they installed Dispatch-R.
//! The settings are in a [TOML](https://toml.io/) file.
//! `docs/architecture/0005-inventory.md` has an example. We refuse a file with
//! a mistake in it. One wrong setting can make a car look lost.

use std::collections::BTreeMap;
use std::error::Error;
use std::num::NonZeroU8;
use std::{fmt, iter};

use dispatchrr_equipment::{CopyForm, LabelCodes, LayoutSettings, PlaceSettings, Role};
use serde::Deserialize;

/// A mistake in a settings file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsError {
    /// The line with the mistake. The first line is 1. If `label_codes` or
    /// `copy_numbers` is missing, the line is 1.
    pub line: usize,
    /// What is wrong, in English.
    pub problem: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsFile {
    label_codes: CodesInFile,
    copy_numbers: CopiesInFile,
    #[serde(default)]
    places: BTreeMap<String, PlaceInFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlaceInFile {
    role: Option<Role>,
    label_codes: Option<CodesInFile>,
}

// `InComment(4)` is for label codes with four digits.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum CodesInFile {
    None,
    AfterRoadNumber(NonZeroU8),
    InComment(NonZeroU8),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum CopiesInFile {
    Plain,
    Parentheses,
}

/// Reads the text of a settings file. The caller then has to compare the
/// settings with the layout by calling [`LayoutSettings::check_places`].
///
/// # Errors
///
/// Returns a [`SettingsError`] if the file has a mistake in it.
pub fn read_settings(text: &str) -> Result<LayoutSettings, SettingsError> {
    let file: SettingsFile = toml::from_str(text).map_err(|error| settings_error(text, &error))?;

    let label_codes = file.label_codes.into();
    let places = place_settings(file.places);

    // If label codes have one digit, the `2` in `3150-2` looks like a label
    // code. By INV-14 in `docs/requirements/inventory.md`, a copy number must
    // not look like a label code. The `(2)` in `3150-(2)` does not.
    let place_codes = places.values().filter_map(|place| place.label_codes);
    let has_short_codes = iter::once(label_codes)
        .chain(place_codes)
        .any(|codes| codes == LabelCodes::AfterRoadNumber(NonZeroU8::MIN));

    let copy_form = match file.copy_numbers {
        CopiesInFile::Plain if !has_short_codes => CopyForm::Plain,
        CopiesInFile::Plain | CopiesInFile::Parentheses => CopyForm::Parentheses,
    };

    Ok(LayoutSettings {
        label_codes,
        copy_form,
        places,
    })
}

fn settings_error(text: &str, error: &toml::de::Error) -> SettingsError {
    let start = error.span().map_or(0, |span| span.start);
    let line_breaks = text.bytes().take(start).filter(|&byte| byte == b'\n');

    SettingsError {
        line: line_breaks.count() + 1,
        problem: error.message().to_owned(),
    }
}

fn place_settings(places: BTreeMap<String, PlaceInFile>) -> BTreeMap<String, PlaceSettings> {
    let places = places.into_iter().map(|(id, place)| {
        let settings = PlaceSettings {
            role: place.role,
            label_codes: place.label_codes.map(Into::into),
        };
        (id, settings)
    });
    places.collect()
}

impl From<CodesInFile> for LabelCodes {
    fn from(codes: CodesInFile) -> Self {
        match codes {
            CodesInFile::None => LabelCodes::Unused,
            CodesInFile::AfterRoadNumber(digits) => LabelCodes::AfterRoadNumber(digits),
            CodesInFile::InComment(digits) => LabelCodes::InComment(digits),
        }
    }
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.problem)
    }
}

impl Error for SettingsError {}
