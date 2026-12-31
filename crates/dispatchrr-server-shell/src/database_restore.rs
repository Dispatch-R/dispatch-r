//! Replaces a missing or damaged database with the newest good copy. The copy
//! comes from the layout's folder. If no copy there is good, the copy comes
//! from the backups. The good changes that are only in the damaged database are
//! then added to the copy. See section 7 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.
//!
//! Close a damaged database before you call [`restore_database`], and check
//! that the folder holds the layout. If a network share is not connected, the
//! folder can look empty on this computer. If Dispatch-R stops during the call,
//! call the function again at the next start.
//!
//! The changes that are lost go into the file `lost-changes.json` beside the
//! database.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs::{self, File};
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};
use std::{fmt, io, slice};

use dispatchrr_core::{PermanentId, PermanentIdMaker, RequestStamp};
use dispatchrr_layout_data::{
    LayoutDatabase, LostValue, OpenError, RequestSender, SaveMark, SavedRequest,
};
use serde_json::{Value, json};
use time::UtcDateTime;

use crate::database_copier::Problem;
use crate::database_copy::{copies_in_backups, copies_in_folder, copy_database};
use crate::file_changes::before_change;
use crate::layout_access::{
    AccessError, LayoutAccess, make_folders, move_and_flush, write_new_file,
};
use crate::lost_changes::add_lost_changes;

/// SQLite keeps files beside a database. Their names are the name of the
/// database with one of these endings. The empty ending stands for the database
/// itself. The function [`set_database_aside`] needs the endings in this order.
const FILES_OF_A_DATABASE: [&str; 4] = ["", "-wal", "-shm", "-journal"];

/// The copy that is now the layout's database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredCopy {
    /// The time of the newest save in the copy.
    pub saved_at: Option<UtcDateTime>,
    /// The mark of the newest save in the copy.
    pub save_mark: Option<SaveMark>,
    /// True if the copy came from the backups.
    pub is_from_backups: bool,
    /// The lost values. If the database was missing or could not be repaired,
    /// this is `None`, and every change after `saved_at` is lost.
    pub lost: Option<Vec<LostValue>>,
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
    /// The database could not be repaired now, for example because the disk is
    /// full. The damaged database is still in its place.
    Repair(Problem),
}

/// Replaces `database_file` with the newest good copy and the good changes from
/// the old file. Moves the old file to the new folder `backup_folder`. If no
/// copy is good, nothing changes, and the result is `None`.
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
    let backup = backup_folder.join(database_file.file_name().unwrap_or_default());

    let set_aside = beside(database_file, ".damaged");
    finish_earlier_restore(database_file, &set_aside, backup_folder)?;
    let good_copy = beside(database_file, ".restored");

    let Some(mut restored) = find_good_copy(access, layout_id, &good_copy)? else {
        return Ok(None);
    };

    let repaired = beside(database_file, ".repaired");
    remove_database(&repaired)?;
    let mut new_database = &good_copy;

    if database_file.try_exists()? {
        if backup.try_exists()? {
            return Err(io::Error::from(ErrorKind::AlreadyExists).into());
        }

        // If Dispatch-R stops during the repair, the damaged database is still
        // in its place. The next start then tries again. After an error, the
        // caller can also try again without a new start.
        match add_good_changes(database_file, &good_copy, &repaired, layout_id) {
            Ok(lost) => restored.lost = lost,
            Err(error) => {
                try_to_remove(&good_copy);
                try_to_remove(&repaired);
                return Err(RestoreError::Repair(error));
            }
        }

        if restored.lost.is_some() {
            new_database = &repaired;
        }
    }

    // Save the list before the good copy replaces the database. If Dispatch-R
    // stops after saving the list, the next start repairs the database again.
    let list = database_file.with_file_name("lost-changes.json");

    if let Err(error) = add_lost_changes(&list, &restored, backup_folder) {
        try_to_remove(&good_copy);
        try_to_remove(&repaired);
        return Err(error.into());
    }

    set_database_aside(database_file, &set_aside)?;
    move_and_flush(new_database, database_file)?;
    try_to_remove(&good_copy);
    try_to_remove(&repaired);

    // The new database is in its place. An error here would keep the lost
    // values out of the log.
    if let Err(error) = move_files(&FILES_OF_A_DATABASE, &set_aside, &backup) {
        tracing::warn!("The damaged database is not in the backup folder: {error}");
    }

    Ok(Some(restored))
}

// If Dispatch-R stopped before the new database was in its place, the damaged
// database goes back there. The repair then starts again. If the new database
// was already in its place, only the backup of the damaged database is missing.
fn finish_earlier_restore(
    database_file: &Path,
    set_aside: &Path,
    backup_folder: &Path,
) -> io::Result<()> {
    if database_file.try_exists()? {
        let backup = backup_folder.join("earlier.sqlite3");
        return move_files(&FILES_OF_A_DATABASE, set_aside, &backup);
    }

    // The database comes last. If Dispatch-R stops again, the database is still
    // missing, and the next start continues here.
    let [database, others @ ..] = &FILES_OF_A_DATABASE;
    move_files(others, set_aside, database_file)?;
    move_files(&[database], set_aside, database_file)
}

// Writes the good copy with the good changes into the new file `repaired`. If
// the damage makes a repair impossible, the result is `None`. After any other
// error, the repair can still work later.
fn add_good_changes(
    damaged: &Path,
    good_copy: &Path,
    repaired: &Path,
    layout_id: PermanentId,
) -> Result<Option<Vec<LostValue>>, Problem> {
    // The repair changes the file that it reads. For this reason, it reads a
    // copy of the damaged file. The copy needs no `-shm` file, because SQLite
    // makes a new one.
    for ending in ["", "-wal"] {
        let file = beside(damaged, ending);

        if !file.try_exists()? {
            continue;
        }

        let mut contents = Vec::new();

        // If the file opens but cannot be read, a part of the disk is broken.
        // That part stays broken at the next start.
        if let Err(error) = File::open(file)?.read_to_end(&mut contents) {
            tracing::warn!("The damaged database cannot be read: {error}");
            return Ok(None);
        }

        write_new_file(&beside(repaired, ending), &contents)?;
    }

    let mut database = LayoutDatabase::open(good_copy, layout_id)?;

    let lost = match database.repair(repaired, &request_after_join()?) {
        Ok(lost) => lost,
        Err(error) if error.can_work_later() => return Err(error.into()),
        Err(error) => {
            tracing::warn!("The damaged database cannot be repaired: {error}");
            return Ok(None);
        }
    };

    // If the disk is full, SQLite can leave the newest changes in the
    // write-ahead log. `copy_database` puts everything in one file.
    remove_database(repaired)?;
    let newest_in_folder = 0;
    let whole = copy_database(&mut database, repaired, newest_in_folder)?;
    database.close()?;
    write_new_file(repaired, &whole.contents)?;
    Ok(Some(lost))
}

pub(crate) fn request_after_join() -> Result<SavedRequest, Problem> {
    own_request(RequestSender::Join, BTreeMap::new())
}

// Dispatch-R can save facts that it found out by itself. This function makes a
// request with such facts.
pub(crate) fn own_request(
    sender: RequestSender,
    facts: BTreeMap<PermanentId, BTreeMap<String, Value>>,
) -> Result<SavedRequest, Problem> {
    let now = UtcDateTime::now();
    let micros = (now - UtcDateTime::UNIX_EPOCH).whole_microseconds();
    let [first, second, ..] = getrandom::u64()?.to_le_bytes();
    let id = PermanentIdMaker::new(u16::from_le_bytes([first, second])).make(micros.try_into()?)?;
    Ok(SavedRequest {
        stamp: RequestStamp::of(&json!({ "id": id }))?,
        sender,
        saved_at: now,
        save_mark: new_save_mark()?,
        changes: vec![],
        facts,
    })
}

pub(crate) fn new_save_mark() -> io::Result<SaveMark> {
    let mut mark = [0; 16];
    getrandom::fill(&mut mark)?;
    Ok(SaveMark(mark))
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
            Ok((saved_at, save_mark)) => {
                return Ok(Some(RestoredCopy {
                    saved_at,
                    save_mark,
                    is_from_backups,
                    lost: None,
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

pub(crate) fn read_copy(access: &LayoutAccess, file: &Path) -> Result<Vec<u8>, AccessError> {
    access.read(file)?.ok_or_else(|| missing(file))
}

fn missing(path: &Path) -> AccessError {
    AccessError::Unreadable(path.to_owned(), ErrorKind::NotFound.into())
}

fn check_copy(
    file: &Path,
    layout_id: PermanentId,
) -> Result<(Option<UtcDateTime>, Option<SaveMark>), OpenError> {
    let database = LayoutDatabase::open_copy(file, layout_id)?;
    let newest_save = (database.last_saved_at()?, database.save_mark()?);
    database.close()?;
    Ok(newest_save)
}

// If the disk is full or a newer Dispatch-R wrote the copy, the copy can still
// be good. An older copy would then lose changes.
pub(crate) fn is_bad_copy(error: &OpenError) -> bool {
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
fn set_database_aside(database_file: &Path, set_aside: &Path) -> io::Result<()> {
    move_files(&FILES_OF_A_DATABASE, database_file, set_aside)
}

fn move_files(endings: &[&str], from: &Path, to: &Path) -> io::Result<()> {
    let folder = to.parent().unwrap_or(to).to_owned();

    for ending in endings {
        let file = beside(from, ending);

        if file.try_exists()? {
            make_folders(slice::from_ref(&folder))?;
            move_and_flush(&file, &beside(to, ending))?;
        }
    }

    Ok(())
}

pub(crate) fn remove_database(database_file: &Path) -> io::Result<()> {
    for ending in FILES_OF_A_DATABASE {
        before_change()?;

        match fs::remove_file(beside(database_file, ending)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }

    Ok(())
}

// The next try removes the file again. For this reason, the caller needs no
// error.
fn try_to_remove(database_file: &Path) {
    if let Err(error) = remove_database(database_file) {
        tracing::warn!("A temporary file is left: {error}");
    }
}

pub(crate) fn beside(file: &Path, ending: &str) -> PathBuf {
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
            Self::Repair(error) => write!(f, "it cannot be repaired now: {error}"),
        }
    }
}

impl Error for RestoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::LayoutFolder(error) => Some(error),
            Self::DataFolder(error) => Some(error),
            Self::Copy(error) => Some(error),
            Self::Repair(error) => Some(error.as_ref()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};

    use dispatchrr_core::PermanentId;
    use dispatchrr_layout_data::{LayoutDatabase, RequestSender};
    use serde_json::json;
    use tempfile::TempDir;

    use super::{
        RestoreError, RestoredCopy, add_good_changes, own_request, restore_database,
        set_database_aside,
    };
    use crate::file_changes::for_tests::{Trouble, with_trouble};
    use crate::layout_access::LayoutAccess;

    const LAYOUT: &str = "3lzy4tq2wsk2b";

    // `Club.jmri` is the layout's folder, and `data` is Dispatch-R's data
    // folder. The copy has the color of a car. The database also has two notes.
    // One of them is damaged.
    struct Computer {
        folder: TempDir,
        layout: PermanentId,
    }

    impl Computer {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            fs::create_dir(folder.path().join("data")).unwrap();
            fs::create_dir_all(folder.path().join("Club.jmri/dispatch-r")).unwrap();
            let layout = LAYOUT.parse().unwrap();
            let computer = Self { folder, layout };

            let mut database = LayoutDatabase::create(&computer.database(), layout).unwrap();
            let copy = computer.path("Club.jmri/dispatch-r/layout-1.sqlite3");
            save(&mut database, layout, "color", "red");
            database.copy_into(&copy, 0).unwrap();
            save(&mut database, layout, "good note", "new wheels");
            save(&mut database, layout, "bad note", "old wheels");
            database.close().unwrap();

            let mut contents = fs::read(computer.database()).unwrap();
            let mut places = contents.windows(10);
            let place = places.rposition(|text| text == b"old wheels").unwrap();
            contents[place] ^= 1;
            fs::write(computer.database(), contents).unwrap();
            computer
        }

        fn path(&self, name: &str) -> PathBuf {
            self.folder.path().join(name)
        }

        fn database(&self) -> PathBuf {
            self.path("data/layout.sqlite3")
        }

        fn restore(&self, backup: &str) -> Result<Option<RestoredCopy>, RestoreError> {
            let access = LayoutAccess::new(self.path("Club.jmri"), vec![]);
            restore_database(
                &access,
                self.layout,
                &self.database(),
                &self.path("data").join(backup),
            )
        }

        // Returns the names of the facts in the database. Returns `None` if the
        // database is missing or damaged.
        fn names(&self) -> Option<Vec<String>> {
            let database = LayoutDatabase::open_copy(&self.database(), self.layout).ok()?;
            Some(database.facts(self.layout).unwrap().into_keys().collect())
        }

        fn has_damaged_database(&self) -> bool {
            let places = [
                "data/layout.sqlite3.damaged",
                "data/first/layout.sqlite3",
                "data/second/layout.sqlite3",
                "data/second/earlier.sqlite3",
            ];
            places.iter().any(|name| is_damaged(&self.path(name)))
        }
    }

    fn save(database: &mut LayoutDatabase, layout: PermanentId, name: &str, value: &str) {
        let facts = BTreeMap::from([(name.to_owned(), json!(value))]);
        let facts = BTreeMap::from([(layout, facts)]);
        let request = own_request(RequestSender::NewItems, facts).unwrap();
        database.save(&request).unwrap();
    }

    fn is_damaged(file: &Path) -> bool {
        fs::read(file).is_ok_and(|contents| contents.windows(9).any(|text| text == b"ld wheels"))
    }

    // Lets one change to a file fail during a restore. The next start then
    // opens the layout. Returns false if the restore ended before that change.
    fn can_fail_without_a_loss(number: usize, trouble: Trouble) -> bool {
        let computer = Computer::new();
        let restore = || computer.restore("first");
        let (first, has_failed) = with_trouble(number, trouble, restore);
        let case = format!("{trouble:?} at change {number}: {first:?}");

        if computer.names().is_none() {
            let second = computer.restore("second").unwrap().unwrap();
            assert_eq!(second.lost.map(|lost| lost.len()), Some(1), "{case}");
        }

        assert_eq!(computer.names().unwrap(), ["color", "good note"], "{case}");
        assert!(computer.has_damaged_database(), "{case}");
        let list = fs::read_to_string(computer.path("data/lost-changes.json")).unwrap();
        assert_eq!(list.matches("bad note").count(), 1, "{case}");
        assert!(has_failed || first.is_ok(), "{case}");
        has_failed
    }

    #[test]
    fn no_failure_during_a_restore_costs_a_good_change() {
        // A restore makes more changes than this. The loop must not end early.
        let fewest_changes = 10;

        for trouble in [Trouble::OneFailure, Trouble::Stop] {
            let numbers = 0..;
            let changes = numbers.take_while(|number| can_fail_without_a_loss(*number, trouble));
            assert!(changes.count() > fewest_changes);
        }
    }

    // SQLite cannot make its write-ahead log, because a folder has that name.
    #[test]
    fn if_sqlite_cannot_write_the_repair_can_work_later() {
        let folder = tempfile::tempdir().unwrap();
        let [damaged, good_copy, repaired] =
            ["damaged", "good", "repaired"].map(|name| folder.path().join(name));
        let id = "3lzy4tq2wsk2b".parse().unwrap();

        for file in [&damaged, &good_copy] {
            let database = LayoutDatabase::create(file, id).unwrap();
            database.close().unwrap();
        }

        fs::create_dir(folder.path().join("repaired-wal")).unwrap();

        let error = add_good_changes(&damaged, &good_copy, &repaired, id).unwrap_err();

        assert!(error.to_string().contains("SQLite"), "{error}");
    }

    // If the database is missing, the next start restores it again. If only the
    // `-wal` file were missing, the next start would lose changes.
    #[test]
    fn the_database_moves_before_its_log() {
        let folder = tempfile::tempdir().unwrap();
        let database = folder.path().join("layout.sqlite3");
        let log = folder.path().join("layout.sqlite3-wal");
        fs::write(&database, "damaged").unwrap();
        fs::write(&log, "log").unwrap();
        fs::write(folder.path().join("aside-wal"), "an older one").unwrap();

        let answer = set_database_aside(&database, &folder.path().join("aside"));

        assert!(answer.is_err());
        assert!(!database.exists());
        assert!(log.exists());
    }
}
