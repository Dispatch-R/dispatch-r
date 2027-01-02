//! Puts the sample layout in a data folder, with settings for label codes.

use std::fs;
use std::path::{Path, PathBuf};

use crate::common::copy_layout;
use crate::server::{TestResult, write_install_settings};

// A label code is the last four digits of a road number.
const SETTINGS: &str = "label_codes = { after_road_number = 4 }\ncopy_numbers = 'plain'\n";

/// Returns the layout's folder. This function adds the text `places` to
/// `layout.toml`, for example to make a track the repair track.
pub fn prepare_with_places(data_folder: &Path, places: &str) -> TestResult<PathBuf> {
    write_install_settings(data_folder)?;
    let settings = format!("{SETTINGS}{places}");
    fs::write(data_folder.join("layout.toml"), settings)?;
    let layout = data_folder.join("layout");
    copy_layout("sample.jmri", &layout)?;
    Ok(layout)
}

/// Returns the layout's folder.
pub fn prepare(data_folder: &Path) -> TestResult<PathBuf> {
    prepare_with_places(data_folder, "")
}
