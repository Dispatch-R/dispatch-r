//! Replaces a missing or damaged database with the newest good copy. The copy
//! comes from the layout's folder. If no copy there is good, the copy comes
//! from the backups. See section 7 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.
//!
//! Close a damaged database before you call [`restore_database`]. If Dispatch-R
//! stops during the call, call the function again at the next start.
//!
//! TODO: call this code when the server opens a layout. If the layout comes
//! from another computer, the database is missing. The layout's history and
//! facts are then only in the copy.
//!
//! TODO: show the time of the copy on the first screen that somebody opens.
//! After a restore from the backups, the screen also asks the dispatcher to
//! issue the newer track warrants again. If the result is `None`, first check
//! that the folder holds the layout. If a network share is not connected, the
//! folder can look empty on this computer.

use std::error::Error;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::{fmt, io};

use dispatchrr_core::PermanentId;
use dispatchrr_layout_data::{LayoutDatabase, OpenError};
use time::UtcDateTime;

use crate::database_copy::{copies_in_backups, copies_in_folder};
use crate::layout_access::{
    AccessError, LayoutAccess, make_folders, move_and_flush, write_new_file,
};

/// SQLite keeps files beside a database. Their names are the name of the
/// database with one of these endings. The empty ending stands for the database
/// itself. The function [`move_to_backup`] needs the endings in this order.
const FILES_OF_A_DATABASE: [&str; 4] = ["", "-wal", "-shm", "-journal"];

/// The copy that is now the layout's database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoredCopy {
    /// The time of the newest save in the copy.
    pub saved_at: Option<UtcDateTime>,
    /// True if the copy came from the backups.
    pub is_from_backups: bool,
}

/// The reason that the database could not be restored.
#[derive(Debug)]
#[non_exhaustive]
pub enum RestoreError {
    /// The copies in the layout's folder could not be read.
    LayoutFolder(AccessError),
    /// A file in the data folder could not be read or changed.
    DataFolder(io::Error),
    /// A copy could not be opened. The copy may still be good.
    Copy(OpenError),
}

/// Puts the newest good copy in the place of `database_file`. Moves the old
/// database to `backup_folder`, a new folder in the data folder. If no copy is
/// good, nothing changes and the result is `None`. The data folder must exist.
///
/// # Errors
///
/// Returns a [`RestoreError`] if the layout's folder is missing, if a newer
/// Dispatch-R wrote a copy, or if a file in the data folder cannot be used. If
/// no copy is good and one of them cannot be read, the function also returns an
/// error.
pub fn restore_database(
    access: &LayoutAccess,
    layout_id: PermanentId,
    database_file: &Path,
    backup_folder: &Path,
) -> Result<Option<RestoredCopy>, RestoreError> {
    check_layout_folder(access)?;
    let good_copy = beside(database_file, ".restored");

    let Some(restored) = find_good_copy(access, layout_id, &good_copy)? else {
        return Ok(None);
    };

    move_to_backup(database_file, backup_folder)?;
    move_and_flush(&good_copy, database_file)?;
    Ok(Some(restored))
}

fn check_layout_folder(access: &LayoutAccess) -> Result<(), AccessError> {
    let folder = access.layout_folder();
    access.list(folder)?.ok_or_else(|| missing(folder))?;
    Ok(())
}

// Puts the newest good copy in `good_copy`.
fn find_good_copy(
    access: &LayoutAccess,
    layout_id: PermanentId,
    good_copy: &Path,
) -> Result<Option<RestoredCopy>, RestoreError> {
    let in_folder = copies_in_folder(access)?
        .into_iter()
        .map(|file| (file, false));
    let in_backups = copies_in_backups(access)?
        .into_iter()
        .map(|file| (file, true));
    let mut first_unreadable = None;

    for (file, is_from_backups) in in_folder.chain(in_backups) {
        remove_database(good_copy)?;

        let contents = match read_copy(access, &file) {
            Ok(contents) => contents,
            Err(error) => {
                // If the whole share is gone, stop here. This copy can still be
                // good, and an older copy would lose changes.
                check_layout_folder(access)?;
                tracing::warn!("A copy of the database was not used: {error}");
                first_unreadable.get_or_insert(error);
                continue;
            }
        };

        write_new_file(good_copy, &contents)?;

        match check_copy(good_copy, layout_id) {
            Ok(saved_at) => {
                return Ok(Some(RestoredCopy {
                    saved_at,
                    is_from_backups,
                }));
            }
            Err(error) if is_bad_copy(&error) => {
                tracing::warn!("{} is not a good copy: {error}", file.display());
            }
            Err(error) => return Err(RestoreError::Copy(error)),
        }
    }

    remove_database(good_copy)?;
    first_unreadable.map_or(Ok(None), |error| Err(error.into()))
}

fn read_copy(access: &LayoutAccess, file: &Path) -> Result<Vec<u8>, AccessError> {
    access.read(file)?.ok_or_else(|| missing(file))
}

fn missing(path: &Path) -> AccessError {
    AccessError::Unreadable(path.to_owned(), ErrorKind::NotFound.into())
}

fn check_copy(file: &Path, layout_id: PermanentId) -> Result<Option<UtcDateTime>, OpenError> {
    let database = LayoutDatabase::open_copy(file, layout_id)?;
    let saved_at = database.last_saved_at()?;
    database.close()?;
    Ok(saved_at)
}

// If the disk is full or a newer Dispatch-R wrote the copy, the copy can still
// be good. An older copy would then lose changes.
fn is_bad_copy(error: &OpenError) -> bool {
    matches!(
        error,
        OpenError::Damaged(_)
            | OpenError::WrongTables
            | OpenError::Tables(_)
            | OpenError::OtherLayout(_)
            | OpenError::NoLayout
            | OpenError::LayoutId(_)
    )
}

// The database moves first. If Dispatch-R stops after that, the database is
// missing, and the next start calls `restore_database` again. If the write-
// ahead log (`-wal`) moved first, the next start could open the database
// without its newest changes. The write-ahead log must not stay behind, because
// SQLite would add the changes in it to the good copy.
fn move_to_backup(database_file: &Path, backup_folder: &Path) -> io::Result<()> {
    for ending in FILES_OF_A_DATABASE {
        let file = beside(database_file, ending);

        if !file.try_exists()? {
            continue;
        }

        make_folders(&[backup_folder.to_owned()])?;
        let name = file.file_name().unwrap_or_default();
        move_and_flush(&file, &backup_folder.join(name))?;
    }

    Ok(())
}

fn remove_database(database_file: &Path) -> io::Result<()> {
    for ending in FILES_OF_A_DATABASE {
        match fs::remove_file(beside(database_file, ending)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }

    Ok(())
}

fn beside(file: &Path, ending: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

impl From<AccessError> for RestoreError {
    fn from(error: AccessError) -> Self {
        Self::LayoutFolder(error)
    }
}

impl From<io::Error> for RestoreError {
    fn from(error: io::Error) -> Self {
        Self::DataFolder(error)
    }
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the database cannot be restored: ")?;

        match self {
            Self::LayoutFolder(error) => write!(f, "{error}"),
            Self::DataFolder(error) => {
                write!(f, "a file in the data folder cannot be used: {error}")
            }
            Self::Copy(error) => write!(f, "{error}"),
        }
    }
}

impl Error for RestoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::LayoutFolder(error) => Some(error),
            Self::DataFolder(error) => Some(error),
            Self::Copy(error) => Some(error),
        }
    }
}
