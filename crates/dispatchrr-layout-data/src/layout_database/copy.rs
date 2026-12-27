//! Copies the database into one file. See section 7 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.

use std::error::Error;
use std::fmt;
use std::path::Path;

use rusqlite::types::{ToSqlOutput, ValueRef};
use rusqlite::{Connection, OpenFlags};

use super::{FILE_LOCK, LayoutDatabase};

/// The reason that the database could not be copied.
#[derive(Debug)]
#[non_exhaustive]
pub enum CopyError {
    /// SQLite could not read the database or write the copy.
    Database(rusqlite::Error),
    /// SQLite found a mistake in the finished copy. The error describes the
    /// mistake.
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
    /// cannot make the copy, or if a check of the copy finds a mistake.
    pub fn copy_into(&mut self, new_file: &Path, newest_in_folder: u32) -> Result<u32, CopyError> {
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

    Ok(None)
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
            Self::Damaged(mistake) => write!(f, "the copy of the database is damaged: {mistake}"),
        }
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

    use rusqlite::Connection;

    use super::{CopyError, check};

    #[test]
    fn a_copy_with_a_lost_page_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("copy.sqlite3");
        let connection = Connection::open(&file).unwrap();
        connection
            .execute_batch("CREATE TABLE car (name TEXT); CREATE INDEX by_name ON car (name);")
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
