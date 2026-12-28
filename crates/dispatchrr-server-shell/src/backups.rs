//! Names the folders in `dispatch-r/backups/` and chooses which old versions of
//! a file to delete. See section 6 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.
//!
//! This project needs its own code for the choice.
//! [restic](https://restic.net/) keeps backups in its own format, and a person
//! needs restic to restore a file.
//! [prune-backup](https://github.com/junzh0u/prune-backup) goes by the time
//! that the disk has for each file. If a person copies the layout's folder, the
//! copied files can get a new time.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use dispatchrr_core::PermanentId;
use time::error::Format;
use time::format_description::StaticFormatDescription;
use time::macros::format_description;
use time::{Duration, PlainDateTime, UtcDateTime};

use crate::layout_access::{AccessError, LayoutAccess};

/// Windows does not allow a colon in the name of a folder.
const TIME_FORMAT: StaticFormatDescription =
    format_description!("[year]-[month]-[day]T[hour]-[minute]-[second]Z");
const LONGEST_AGE: Duration = Duration::days(30);

/// Returns the path of the backup folder for one save. `save` is the ID of the
/// save. This function does not make the folder.
///
/// # Errors
///
/// Returns an error if the time cannot be written as text.
pub fn backup_folder(
    access: &LayoutAccess,
    time: UtcDateTime,
    save: PermanentId,
) -> Result<PathBuf, Format> {
    Ok(all_backups(access).join(backup_name(time, save)?))
}

pub(crate) fn backup_name(time: UtcDateTime, save: PermanentId) -> Result<String, Format> {
    let time = time.format(TIME_FORMAT)?;
    Ok(format!("{time}.{save}"))
}

/// Lists the backup folders with the time of each save. Leaves out every folder
/// with a name that [`backup_folder`] does not make.
///
/// # Errors
///
/// Returns an [`AccessError`] if the folder `backups` cannot be read.
pub fn backup_folders(access: &LayoutAccess) -> Result<Vec<(UtcDateTime, PathBuf)>, AccessError> {
    let folders = access.list(&all_backups(access))?.unwrap_or_default();
    let dated = folders
        .into_iter()
        .filter_map(|folder| Some((time_of(&folder)?, folder)));
    Ok(dated.collect())
}

/// Chooses which old versions of one file to delete. `versions` has the time of
/// the save that replaced each version. The caller leaves out the newest
/// version, because that version always stays.
#[must_use]
pub fn outdated<Version: Ord>(
    mut versions: Vec<(UtcDateTime, Version)>,
    now: UtcDateTime,
) -> Vec<Version> {
    versions.sort();
    let mut used_slots = BTreeSet::new();

    versions.retain(|(time, _)| {
        let age = now - *time;
        // The first version of each hour stays for 24 hours. After that, only
        // the first version of each day stays.
        let hour = (age <= Duration::DAY).then(|| time.hour());
        let is_first = used_slots.insert((time.date(), hour));
        !is_first || age > LONGEST_AGE
    });

    versions.into_iter().map(|(_, version)| version).collect()
}

fn all_backups(access: &LayoutAccess) -> PathBuf {
    access.extras_folder().join("backups")
}

fn time_of(folder: &Path) -> Option<UtcDateTime> {
    let (time, save) = folder.file_name()?.to_str()?.split_once('.')?;
    save.parse::<PermanentId>().ok()?;
    Some(PlainDateTime::parse(time, TIME_FORMAT).ok()?.as_utc())
}
