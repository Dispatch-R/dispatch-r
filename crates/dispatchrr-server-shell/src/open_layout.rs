//! Opens the database of a layout and compares it with the copy in the layout's
//! folder. If a person has to answer a question first, the result is a
//! [`LayoutState`] other than `Open`. See sections 7 and 8 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.

use std::io;
use std::path::{Path, PathBuf};

use dispatchrr_core::PermanentId;
use dispatchrr_layout_data::{CopyState, LayoutDatabase, OpenError};
use time::UtcDateTime;

use crate::database_copier::Problem;
use crate::database_copy::copies_in_folder;
use crate::database_restore::{
    RestoreError, RestoredCopy, beside, is_bad_copy, read_copy, remove_database,
    request_after_join, restore_database,
};
use crate::known_layouts::KnownLayout;
use crate::layout_access::{
    AccessError, LayoutAccess, make_folders, move_and_flush, write_new_file,
};

/// The result of opening a layout.
#[derive(Debug)]
pub enum LayoutState {
    /// Nobody has set the folder up for Dispatch-R.
    NotSetUp,
    /// The database is open.
    Open(Box<OpenLayout>),
    /// A person has to decide what the folder is. It can be a separate layout,
    /// the same layout in a new place, or an older version of the layout.
    Unanswered,
    /// The database is damaged or missing, and the layout's folder has no good
    /// copy. A person has to agree to a new database.
    NoGoodCopy,
    /// The layout's folder is missing or cannot be read, and Dispatch-R has not
    /// used this folder before. The path of the folder may have a mistake.
    NewFolderMissing,
    /// The database is damaged or missing, and the layout's folder is missing
    /// or cannot be read. A person has to connect the drive or start the file
    /// server.
    FolderMissing,
    /// A newer Dispatch-R wrote the database or its copy.
    NewerProgram,
}

/// A layout with an open database.
#[derive(Debug)]
pub struct OpenLayout {
    /// The note beside the database.
    pub known: KnownLayout,
    /// The layout's database. If the newest copy in the layout's folder is good
    /// and could be read, the database has every change from that copy.
    pub database: LayoutDatabase,
    /// The copy that replaced a missing or damaged database.
    pub restored: Option<RestoredCopy>,
    /// False if the copy in the layout's folder could not be read, or if the
    /// folder may hold another layout. The caller then writes nothing in the
    /// folder. After a few minutes, the caller opens the layout again.
    pub is_compared: bool,
}

/// Opens the database of the layout in `access`. The database gets each change
/// that another install made. `backup_folder` is a new folder in the data
/// folder for the old database.
///
/// # Errors
///
/// Returns an error if a file in the data folder cannot be used. If another
/// program uses the database, the function returns an error too.
pub fn open_layout(
    data_folder: &Path,
    access: &LayoutAccess,
    backup_folder: &Path,
) -> Result<LayoutState, Problem> {
    let Some(known) = find_known(data_folder, access.layout_folder())? else {
        if !can_list(access, access.layout_folder()) {
            return Ok(LayoutState::NewFolderMissing);
        }

        let has_copy = !copies_in_folder(access)?.is_empty();
        return Ok(if has_copy {
            LayoutState::Unanswered
        } else {
            LayoutState::NotSetUp
        });
    };

    if !known.database_file().try_exists()? {
        return restore(known, access, backup_folder);
    }

    // `open_copy` looks for damage in the whole file. `open` does not.
    match LayoutDatabase::open_copy(&known.database_file(), known.id()) {
        Ok(database) => compare(known, database, None, access, backup_folder),
        Err(error) if is_bad_copy(&error) => {
            tracing::warn!("Dispatch-R restores the layout's database: {error}");
            restore(known, access, backup_folder)
        }
        Err(OpenError::NewerProgram) => Ok(LayoutState::NewerProgram),
        Err(error) => Err(error.into()),
    }
}

/// Makes an empty database for the layout in `access`. Call this function only
/// if [`open_layout`] returned [`LayoutState::NotSetUp`]. This function also
/// makes the folder `dispatch-r` in the layout's folder.
///
/// # Errors
///
/// Returns an error if the layout's folder is empty or cannot be read. A drive
/// that is not connected can look like an empty folder. Also returns an error
/// if the folder `dispatch-r` or the database cannot be made.
pub fn set_up_layout(
    data_folder: &Path,
    access: &LayoutAccess,
    new_id: PermanentId,
) -> Result<(), Problem> {
    let location = access.layout_folder();
    let contents = access.list(location)?.unwrap_or_default();

    if contents.is_empty() {
        return Err("its folder is empty. Its drive may not be connected".into());
    }

    // A layout that cannot be changed needs no database and no backup.
    access.make_extras_folder()?;
    // If an earlier call stopped partway, the layout keeps the ID of that call.
    let earlier = KnownLayout::all(data_folder)?
        .into_iter()
        .find(|layout| layout.was_at(location));
    let layout_id = earlier.map_or(new_id, |layout| layout.id());
    let known = KnownLayout::open_at(data_folder, layout_id, location)?;
    // If Dispatch-R stops partway, `find_known` must not find half a database.
    let new_file = beside(&known.database_file(), ".new");
    LayoutDatabase::create(&new_file, layout_id)?.close()?;
    move_and_flush(&new_file, &known.database_file())?;
    Ok(())
}

/// The folders that can hold a layout's database or a copy of the database.
#[derive(Debug, Clone)]
pub struct DatabaseFolders {
    /// The data folder of this install.
    pub data_folder: PathBuf,
    /// The layout's folder. Another install puts a copy of its database there.
    pub access: LayoutAccess,
}

impl DatabaseFolders {
    /// Returns false if the layout has no database and no copy of one. If a
    /// folder cannot be read, or if the layout's folder is empty, the answer is
    /// true.
    pub fn may_have_database(&self) -> bool {
        // A drive that is not connected can look like an empty folder.
        let layout_folder = self.access.layout_folder();
        let contents = self.access.list(layout_folder).ok().flatten();
        let has_files = contents.is_some_and(|contents| !contents.is_empty());
        let known = find_known(&self.data_folder, layout_folder);
        let copies = copies_in_folder(&self.access);
        let has_no_copy = copies.is_ok_and(|copies| copies.is_empty());
        !(has_files && matches!(known, Ok(None)) && has_no_copy)
    }
}

// Dispatch-R writes the note before it makes the database. If Dispatch-R stops
// between the two, the layout is not set up yet.
pub(crate) fn find_known(data_folder: &Path, location: &Path) -> io::Result<Option<KnownLayout>> {
    let known = KnownLayout::all(data_folder)?
        .into_iter()
        .find(|layout| layout.was_at(location));

    let Some(known) = known else {
        return Ok(None);
    };

    let is_set_up = known.mark_of_last_copy().is_some() || known.database_file().try_exists()?;
    Ok(is_set_up.then_some(known))
}

fn restore(
    mut known: KnownLayout,
    access: &LayoutAccess,
    backup_folder: &Path,
) -> Result<LayoutState, Problem> {
    if !holds_layout(&known, access) {
        return Ok(LayoutState::FolderMissing);
    }

    // `restore_database` skips the copy of another layout like a damaged copy.
    if is_other_layout(&known, access)? {
        return Ok(LayoutState::Unanswered);
    }

    let file = known.database_file();

    let restored = match restore_database(access, known.id(), &file, backup_folder) {
        Ok(Some(restored)) => restored,
        Ok(None) => return Ok(LayoutState::NoGoodCopy),
        Err(RestoreError::LayoutFolder(error)) => {
            tracing::warn!("The copies of the database cannot be read: {error}");
            return Ok(LayoutState::FolderMissing);
        }
        Err(RestoreError::Copy(OpenError::NewerProgram)) => return Ok(LayoutState::NewerProgram),
        Err(error) => return Err(error.into()),
    };

    let database = LayoutDatabase::open(&file, known.id())?;

    // The restored copy can lack the save mark that is in the note. If the note
    // kept that mark, the next start would ask a person about the folder.
    if let Some(mark) = restored.save_mark {
        known.set_mark_of_last_copy(mark)?;
    }

    // The newest copy may not be the restored copy, because `restore_database`
    // skips a copy that it cannot read.
    compare(known, database, Some(restored), access, backup_folder)
}

// If a network share is not connected, the layout's folder can be missing or
// look empty. If Dispatch-R runs in a container, the folder can also hold
// another layout.
fn holds_layout(known: &KnownLayout, access: &LayoutAccess) -> bool {
    let had_copy = known.mark_of_last_copy().is_some();
    can_list(access, access.layout_folder())
        && (!had_copy || can_list(access, &access.extras_folder()))
}

fn can_list(access: &LayoutAccess, folder: &Path) -> bool {
    match access.list(folder) {
        Ok(contents) => contents.is_some(),
        Err(error) => {
            tracing::warn!("The layout's folder cannot be read: {error}");
            false
        }
    }
}

fn is_other_layout(known: &KnownLayout, access: &LayoutAccess) -> Result<bool, Problem> {
    let Ok(Some(contents)) = read_newest_copy(access) else {
        return Ok(false);
    };

    with_file(known, &contents, |file| {
        let opened = LayoutDatabase::open_copy(file, known.id());
        Ok(matches!(opened, Err(OpenError::OtherLayout(_))))
    })
}

fn compare(
    known: KnownLayout,
    mut database: LayoutDatabase,
    restored: Option<RestoredCopy>,
    access: &LayoutAccess,
    backup_folder: &Path,
) -> Result<LayoutState, Problem> {
    let copy = match read_newest_copy(access) {
        Ok(copy) => copy,
        Err(error) => {
            tracing::warn!("The copy in the layout's folder was not compared: {error}");
            return Ok(open(known, database, restored, false));
        }
    };

    let Some(contents) = copy else {
        let is_compared = holds_layout(&known, access);
        return Ok(open(known, database, restored, is_compared));
    };

    let state = with_file(&known, &contents, |file| {
        compare_and_join(&known, &mut database, file, &contents, backup_folder)
    })?;

    Ok(state.unwrap_or_else(|| open(known, database, restored, true)))
}

fn open(
    known: KnownLayout,
    database: LayoutDatabase,
    restored: Option<RestoredCopy>,
    is_compared: bool,
) -> LayoutState {
    LayoutState::Open(Box::new(OpenLayout {
        known,
        database,
        restored,
        is_compared,
    }))
}

// Returns `None` if the database is ready to use.
fn compare_and_join(
    known: &KnownLayout,
    database: &mut LayoutDatabase,
    copy: &Path,
    contents: &[u8],
    backup_folder: &Path,
) -> Result<Option<LayoutState>, Problem> {
    // If Dispatch-R stopped right after its first copy, the note has no mark.
    let mark = match known.mark_of_last_copy() {
        Some(mark) => Some(mark),
        None => database.save_mark()?,
    };

    // Without a time in the note, a person has to decide if the folder is an
    // older version.
    let lost_touch_at = known.last_contact().unwrap_or(UtcDateTime::MAX);

    let copy_state = match mark {
        Some(mark) => database.compare(copy, mark, lost_touch_at),
        None => compare_with_empty(copy, known.id()),
    };

    match copy_state {
        Ok(CopyState::NothingNew) => Ok(None),
        Ok(CopyState::OnlyCopyChanged | CopyState::BothChanged) => {
            make_folders(&[backup_folder.to_owned()])?;
            database.copy_into(&backup_folder.join("before-join.sqlite3"), 0)?;
            write_new_file(&backup_folder.join("copy-before-join.sqlite3"), contents)?;
            database.join(copy, &request_after_join()?)?;
            Ok(None)
        }
        Ok(CopyState::MarkMissing) | Err(OpenError::OtherLayout(_)) => {
            Ok(Some(LayoutState::Unanswered))
        }
        Err(error) if is_bad_copy(&error) => {
            tracing::warn!("The copy in the layout's folder is damaged: {error}");
            Ok(None)
        }
        Err(OpenError::NewerProgram) => Ok(Some(LayoutState::NewerProgram)),
        Err(error) => Err(error.into()),
    }
}

// A new database has no save mark until somebody makes the first change.
fn compare_with_empty(copy: &Path, layout_id: PermanentId) -> Result<CopyState, OpenError> {
    let mark = LayoutDatabase::open_copy(copy, layout_id)?.save_mark()?;
    Ok(mark.map_or(CopyState::NothingNew, |_| CopyState::MarkMissing))
}

fn read_newest_copy(access: &LayoutAccess) -> Result<Option<Vec<u8>>, AccessError> {
    let copies = copies_in_folder(access)?;
    copies
        .first()
        .map(|file| read_copy(access, file))
        .transpose()
}

// SQLite cannot open a database on some network shares, and `open_copy` changes
// the file that it opens. For these reasons, the copy is first written into the
// data folder.
fn with_file<T>(
    known: &KnownLayout,
    contents: &[u8],
    work: impl FnOnce(&Path) -> Result<T, Problem>,
) -> Result<T, Problem> {
    let file = beside(&known.database_file(), ".compared");
    remove_database(&file)?;
    write_new_file(&file, contents)?;
    let result = work(&file);
    remove_database(&file)?;
    result
}
