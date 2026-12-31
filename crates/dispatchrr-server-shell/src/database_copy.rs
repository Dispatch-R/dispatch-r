//! Writes a copy of a layout's database into the layout's folder. See section 7
//! of `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.
//!
//! TODO: also make a copy before Dispatch-R saves the home program's files,
//! hands the layout over, checks the layout out, or issues a track warrant. The
//! copy has to be in the folder before the next step starts.

use std::cmp::Reverse;
use std::error::Error;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

use dispatchrr_layout_data::{CopyError, LayoutDatabase};
use time::UtcDateTime;

use crate::backups::{backup_folders, outdated};
use crate::file_changes::before_change;
use crate::layout_access::{AccessError, EXTRAS_FOLDER, LayoutAccess};

const FINISHED: &str = ".sqlite3";
const UNFINISHED: &str = ".sqlite3.new";

/// If a file has a higher number, the next copy ignores that number. A file
/// with the highest `u32` would leave no number for the next copy. If
/// Dispatch-R makes one copy each second, it reaches this limit after 30 years.
const HIGHEST_NUMBER: u32 = 1_000_000_000;

/// A copy of a layout's database.
#[derive(Debug)]
pub struct DatabaseCopy {
    number: u32,
    pub(crate) contents: Vec<u8>,
}

/// The reason that a copy could not be finished.
#[derive(Debug)]
#[non_exhaustive]
pub enum DatabaseCopyError {
    /// SQLite could not copy the database.
    Database(CopyError),
    /// The temporary file could not be read or removed.
    TemporaryFile(io::Error),
    /// A file in the layout's folder could not be read or changed.
    Folder(AccessError),
    /// The new copy is saved, but an older copy could not be moved to the
    /// backups.
    OlderCopy(AccessError),
    /// The new file in the layout's folder differs from the copy that was made
    /// on this computer. The error has the path of the new file.
    Damaged(PathBuf),
}

/// Returns the highest number of a copy in the layout's folder. Ignores each
/// number above 1,000,000,000. If no copy is left, the number is 0. Call this
/// function before [`copy_database`].
///
/// # Errors
///
/// Returns an [`AccessError`] if the folder cannot be read.
pub fn newest_copy_number(access: &LayoutAccess) -> Result<u32, AccessError> {
    let copies = numbered_copies(access, &access.extras_folder())?;
    Ok(newest_number(copies.iter().map(|(number, _)| *number)).unwrap_or(0))
}

fn newest_number(numbers: impl Iterator<Item = u32>) -> Option<u32> {
    numbers.filter(|number| *number <= HIGHEST_NUMBER).max()
}

/// Copies the database into `temporary_file` on this computer. The number of
/// the copy is higher than `newest_in_folder`. Nobody can save a change until
/// this function returns. It never waits for the layout's folder.
///
/// # Errors
///
/// Returns a [`DatabaseCopyError`] if the copy cannot be made.
pub fn copy_database(
    database: &mut LayoutDatabase,
    temporary_file: &Path,
    newest_in_folder: u32,
) -> Result<DatabaseCopy, DatabaseCopyError> {
    // If Dispatch-R stopped during an earlier copy, the temporary file of that
    // copy is still there.
    remove_if_present(temporary_file)?;
    let number = database.copy_into(temporary_file, newest_in_folder)?;
    let contents = fs::read(temporary_file).map_err(DatabaseCopyError::TemporaryFile)?;
    remove_if_present(temporary_file)?;
    Ok(DatabaseCopy { number, contents })
}

fn remove_if_present(file: &Path) -> Result<(), DatabaseCopyError> {
    match before_change().and_then(|()| fs::remove_file(file)) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(DatabaseCopyError::TemporaryFile(error))
        }
        _ => Ok(()),
    }
}

/// Writes the copy into the layout's folder and returns the path of the new
/// file. Moves the older copies to `backup_folder`. Wait for one call to finish
/// before you start the next call for the same layout.
///
/// # Errors
///
/// Returns a [`DatabaseCopyError`] if a step fails. After a failed step, each
/// older copy is either in the layout's folder or in `backup_folder`.
pub fn write_database_copy(
    access: &LayoutAccess,
    copy: &DatabaseCopy,
    backup_folder: &Path,
) -> Result<PathBuf, DatabaseCopyError> {
    write_and_check(access, copy, backup_folder, |file| access.read(file))
}

fn write_and_check(
    access: &LayoutAccess,
    copy: &DatabaseCopy,
    backup_folder: &Path,
    read_back: impl Fn(&Path) -> Result<Option<Vec<u8>>, AccessError>,
) -> Result<PathBuf, DatabaseCopyError> {
    remove_unfinished_copies(access)?;
    let extras = access.extras_folder();
    let unfinished = extras.join(format!("layout-{}{UNFINISHED}", copy.number));
    access.write_new(&unfinished, &copy.contents)?;

    // Read the new copy back before an older copy moves. A file server can lose
    // part of a file.
    if read_back(&unfinished)?.as_ref() != Some(&copy.contents) {
        return Err(DatabaseCopyError::Damaged(unfinished));
    }

    let finished = extras.join(format!("layout-{}{FINISHED}", copy.number));
    access.rename(&unfinished, &finished)?;

    move_older_copies(access, copy.number, backup_folder).map_err(DatabaseCopyError::OlderCopy)?;
    Ok(finished)
}

fn move_older_copies(
    access: &LayoutAccess,
    newest: u32,
    backup_folder: &Path,
) -> Result<(), AccessError> {
    for (number, file) in numbered_copies(access, &access.extras_folder())? {
        if number < newest {
            let backup = backup_folder
                .join(EXTRAS_FOLDER)
                .join(format!("layout-{number}{FINISHED}"));
            access.rename(&file, &backup)?;
        }
    }

    Ok(())
}

/// Deletes old copies of the database from the backups. The newest copy always
/// stays. See section 6 of
/// `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.
///
/// # Errors
///
/// Returns an [`AccessError`] if a folder cannot be read or a file cannot be
/// deleted.
pub fn delete_old_backups(access: &LayoutAccess, now: UtcDateTime) -> Result<(), AccessError> {
    let mut copies = Vec::new();

    for (time, backup_folder) in backup_folders(access)? {
        for (number, file) in numbered_copies(access, &backup_folder.join(EXTRAS_FOLDER))? {
            copies.push((time, (number, backup_folder.clone(), file)));
        }
    }

    // The clock can be wrong, so the newest copy is found by its number.
    let newest = newest_number(copies.iter().map(|(_, (number, ..))| *number));
    copies.retain(|(_, (number, ..))| Some(*number) != newest);

    for (_, backup_folder, file) in outdated(copies, now) {
        access.remove(&file)?;
        access.remove_empty_folder(&backup_folder.join(EXTRAS_FOLDER))?;
        access.remove_empty_folder(&backup_folder)?;
    }

    Ok(())
}

/// Removes the copies that were not finished because Dispatch-R stopped. If
/// Dispatch-R may write to the layout's folder, call this function at the
/// start.
///
/// # Errors
///
/// Returns an [`AccessError`] if the folder cannot be read or a file cannot be
/// removed.
pub fn remove_unfinished_copies(access: &LayoutAccess) -> Result<(), AccessError> {
    let files = access.list(&access.extras_folder())?.unwrap_or_default();

    for file in files {
        if copy_number(&file, UNFINISHED).is_some() {
            access.remove(&file)?;
        }
    }

    Ok(())
}

/// Lists the copies in the layout's folder. The newest copy comes first.
pub(crate) fn copies_in_folder(access: &LayoutAccess) -> Result<Vec<PathBuf>, AccessError> {
    let copies = numbered_copies(access, &access.extras_folder())?;
    Ok(newest_first(copies))
}

/// Lists the copies in the backups. The newest copy comes first.
pub(crate) fn copies_in_backups(access: &LayoutAccess) -> Result<Vec<PathBuf>, AccessError> {
    let mut copies = Vec::new();

    for (_, backup_folder) in backup_folders(access)? {
        copies.extend(numbered_copies(access, &backup_folder.join(EXTRAS_FOLDER))?);
    }

    Ok(newest_first(copies))
}

fn newest_first(mut copies: Vec<(u32, PathBuf)>) -> Vec<PathBuf> {
    copies.retain(|(number, _)| *number <= HIGHEST_NUMBER);
    copies.sort_by_key(|(number, _)| Reverse(*number));
    copies.into_iter().map(|(_, file)| file).collect()
}

fn numbered_copies(
    access: &LayoutAccess,
    folder: &Path,
) -> Result<Vec<(u32, PathBuf)>, AccessError> {
    let files = access.list(folder)?.unwrap_or_default();
    let numbered = files
        .into_iter()
        .filter_map(|file| Some((copy_number(&file, FINISHED)?, file)));
    Ok(numbered.collect())
}

fn copy_number(file: &Path, ending: &str) -> Option<u32> {
    let name = file.file_name()?.to_str()?;
    let digits = name.strip_prefix("layout-")?.strip_suffix(ending)?;
    let number: u32 = digits.parse().ok()?;
    // Dispatch-R never writes a name such as `layout-007.sqlite3`.
    (number.to_string() == digits).then_some(number)
}

impl From<CopyError> for DatabaseCopyError {
    fn from(error: CopyError) -> Self {
        Self::Database(error)
    }
}

impl From<AccessError> for DatabaseCopyError {
    fn from(error: AccessError) -> Self {
        Self::Folder(error)
    }
}

impl fmt::Display for DatabaseCopyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(error) => write!(f, "{error}"),
            Self::TemporaryFile(error) => {
                write!(f, "the temporary file of the copy cannot be used: {error}")
            }
            Self::Folder(error) => write!(f, "the copy of the database cannot be saved: {error}"),
            Self::OlderCopy(error) => write!(
                f,
                "the new copy of the database is saved, but an older copy was not moved: {error}"
            ),
            Self::Damaged(file) => write!(
                f,
                "the copy of the database was not saved correctly in {}",
                file.display()
            ),
        }
    }
}

impl Error for DatabaseCopyError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            Self::TemporaryFile(error) => Some(error),
            Self::Folder(error) | Self::OlderCopy(error) => Some(error),
            Self::Damaged(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{DatabaseCopy, DatabaseCopyError, write_and_check};
    use crate::layout_access::LayoutAccess;

    // A file server that loses its power can lose the end of a file, or the
    // whole file.
    #[test]
    fn older_copies_stay_if_the_new_copy_is_damaged() {
        for damaged in [None, Some(b"tw".to_vec())] {
            let layout = tempfile::tempdir().unwrap();
            let extras = layout.path().join("dispatch-r");
            fs::create_dir(&extras).unwrap();
            fs::write(extras.join("layout-1.sqlite3"), "one").unwrap();
            let access = LayoutAccess::new(layout.path().to_owned(), vec![]);
            let copy = DatabaseCopy {
                number: 2,
                contents: b"two".to_vec(),
            };
            let backups = extras.join("backups");

            let answer = write_and_check(&access, &copy, &backups, |_| Ok(damaged.clone()));

            let failure = answer.unwrap_err();
            let file = extras.join("layout-2.sqlite3.new");
            assert!(matches!(&failure, DatabaseCopyError::Damaged(path) if *path == file));
            assert!(failure.to_string().contains(&file.display().to_string()));
            assert!(!extras.join("layout-2.sqlite3").exists());
            let older = fs::read_to_string(extras.join("layout-1.sqlite3")).unwrap();
            assert_eq!(older, "one");
        }
    }
}
