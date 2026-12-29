//! Copies the database into one file. See section 7 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.

use std::error::Error;
use std::fmt;
use std::path::Path;

use rusqlite::types::{ToSqlOutput, ValueRef};
use rusqlite::{Connection, ErrorCode, OpenFlags};

use super::row_checksum::{add_row_checksum, find_damaged_table};
use super::{FILE_LOCK, LayoutDatabase};

/// The reason that the database could not be copied.
#[derive(Debug)]
#[non_exhaustive]
pub enum CopyError {
    /// SQLite could not read the database or write the copy.
    Database(rusqlite::Error),
    /// The database or the finished copy is damaged. The error describes the
    /// damage.
    Damaged(String),
}

impl LayoutDatabase {
    /// Copies the database into `new_file` and returns the number of the copy.
    /// `newest_in_folder` is the highest number of a copy in the layout's
    /// folder. The new copy gets a higher number.
    ///
    /// # Errors
    ///
    /// Returns a [`CopyError`] if `new_file` already has contents, if `SQLite`
    /// cannot make the copy, or if the database or the copy is damaged.
    pub fn copy_into(&mut self, new_file: &Path, newest_in_folder: u32) -> Result<u32, CopyError> {
        // The next step changes a row. SQLite then calculates a new checksum
        // for that row. If the row were already damaged, the new checksum would
        // hide the damage.
        if let Some(table) = find_damaged_table(&self.connection)? {
            return Err(CopyError::Damaged(wrong_checksum(&table)));
        }

        // Save the copy's number in the database before SQLite makes the copy.
        // The copy then has its number in it too.
        let number = self.connection.query_one(
            "UPDATE layout SET copy_number = max(copy_number, ?1) + 1 RETURNING copy_number",
            [newest_in_folder],
            |row| row.get(0),
        )?;
        self.connection
            .execute("VACUUM INTO ?1", [sql_text(new_file)])?;
        check(new_file)?;
        Ok(number)
    }
}

// On Linux, the name of a folder can have bytes that are not UTF-8. SQLite
// takes those bytes as they are. If the path were changed to a `String`, such a
// folder could not be used.
pub(super) fn sql_text(path: &Path) -> ToSqlOutput<'_> {
    ToSqlOutput::Borrowed(ValueRef::Text(path.as_os_str().as_encoded_bytes()))
}

// SQLite uses `FILE_LOCK` only if the program opens the file for writing.
fn check(copy: &Path) -> Result<(), CopyError> {
    let connection =
        Connection::open_with_flags_and_vfs(copy, OpenFlags::SQLITE_OPEN_READ_WRITE, FILE_LOCK)?;
    add_row_checksum(&connection)?;

    if let Some(mistake) = find_mistake(&connection)? {
        return Err(CopyError::Damaged(mistake));
    }

    Ok(())
}

// SQLite's integrity check skips foreign keys
// (https://sqlite.org/pragma.html#pragma_integrity_check). Foreign keys need a
// check of their own.
pub(super) fn find_mistake(connection: &Connection) -> rusqlite::Result<Option<String>> {
    let answer: String = connection.query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))?;

    if answer != "ok" {
        return Ok(Some(answer));
    }

    if connection.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Ok(Some("a row refers to a missing row".to_owned()));
    }

    let table = find_damaged_table(connection)?;
    Ok(table.map(|table| wrong_checksum(&table)))
}

fn wrong_checksum(table: &str) -> String {
    format!("a row of the table `{table}` has a wrong checksum")
}

impl From<rusqlite::Error> for CopyError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

impl fmt::Display for CopyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(error) => write!(f, "SQLite cannot copy the database: {error}"),
            Self::Damaged(mistake) => write!(f, "the database or its copy is damaged: {mistake}"),
        }
    }
}

impl CopyError {
    /// Returns true if the database or its copy is damaged.
    pub fn is_damage(&self) -> bool {
        match self {
            Self::Damaged(_) => true,
            Self::Database(error) => matches!(
                error.sqlite_error_code(),
                Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
            ),
        }
    }

    /// Returns true if the disk of the database or of its copy is full.
    pub fn is_disk_full(&self) -> bool {
        matches!(self, Self::Database(error)
            if error.sqlite_error_code() == Some(ErrorCode::DiskFull))
    }
}

impl Error for CopyError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            Self::Damaged(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use dispatchrr_core::PermanentId;
    use rusqlite::Connection;
    use rusqlite::functions::FunctionFlags;

    use super::{CopyError, LayoutDatabase, add_row_checksum, check};

    #[test]
    fn a_copy_error_names_damage_and_a_full_disk() {
        let from_sqlite = |code| {
            let code = rusqlite::ffi::Error::new(code);
            CopyError::Database(rusqlite::Error::SqliteFailure(code, None))
        };

        for (error, is_damage, is_disk_full) in [
            (CopyError::Damaged("Page 3".to_owned()), true, false),
            (from_sqlite(rusqlite::ffi::SQLITE_CORRUPT), true, false),
            (from_sqlite(rusqlite::ffi::SQLITE_NOTADB), true, false),
            (from_sqlite(rusqlite::ffi::SQLITE_FULL), false, true),
            (from_sqlite(rusqlite::ffi::SQLITE_IOERR), false, false),
        ] {
            assert_eq!(error.is_damage(), is_damage, "{error:?}");
            assert_eq!(error.is_disk_full(), is_disk_full, "{error:?}");
        }
    }

    // `copy_into` changes the row of the table `layout`. SQLite then calculates
    // a new checksum for that row.
    #[test]
    fn a_damaged_row_is_found_before_it_gets_a_new_checksum() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("layout.sqlite3");
        let id: PermanentId = "3lzy4tq2wsk2b".parse().unwrap();
        let mut database = LayoutDatabase::create(&file, id).unwrap();

        // This stand-in for the real function gives the row a wrong checksum.
        let connection = &database.connection;
        connection
            .create_scalar_function("row_checksum", -1, FunctionFlags::SQLITE_INNOCUOUS, |_| {
                Ok(0)
            })
            .unwrap();
        connection
            .execute("UPDATE layout SET copy_number = 7", [])
            .unwrap();
        add_row_checksum(connection).unwrap();

        let copy = folder.path().join("copy.sqlite3");
        let answer = database.copy_into(&copy, 0);
        let Err(CopyError::Damaged(mistake)) = answer else {
            panic!("the damage was not found: {answer:?}");
        };
        assert_eq!(mistake, "a row of the table `layout` has a wrong checksum");
        assert!(!copy.exists());
    }

    #[test]
    fn a_copy_with_a_lost_page_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("copy.sqlite3");
        let connection = Connection::open(&file).unwrap();
        add_row_checksum(&connection).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE car (name TEXT, checksum INTEGER AS (row_checksum(name)) STORED);
                 CREATE INDEX by_name ON car (name);",
            )
            .unwrap();
        connection.close().unwrap();
        check(&file).unwrap();

        // The third page of this file is the index.
        let mut contents = fs::read(&file).unwrap();
        contents[8192..].fill(0);
        fs::write(&file, contents).unwrap();

        let answer = check(&file);
        let Err(CopyError::Damaged(mistake)) = answer else {
            panic!("the damage was not found: {answer:?}");
        };
        assert_ne!(mistake, "");
    }
}
