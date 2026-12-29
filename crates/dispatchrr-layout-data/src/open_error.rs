//! The reasons that a layout's database could not be opened.

use std::error::Error;
use std::fmt;

use dispatchrr_core::{PermanentId, PermanentIdError};
use rusqlite::ErrorCode;

/// The reason that a layout's database could not be opened.
#[derive(Debug)]
#[non_exhaustive]
pub enum OpenError {
    /// SQLite could not read or write the file.
    Database(rusqlite::Error),
    /// The file is damaged, or it is not a database. The error describes the
    /// first mistake.
    Damaged(String),
    /// The tables differ from the tables that Dispatch-R makes.
    WrongTables,
    /// Another program uses the database.
    InUse,
    /// The tables could not be brought up to date.
    Tables(rusqlite_migration::Error),
    /// A newer version of Dispatch-R wrote the database.
    NewerProgram,
    /// The database belongs to another layout. The error holds the ID of that
    /// layout.
    OtherLayout(PermanentId),
    /// The database has no layout in it.
    NoLayout,
    /// The database can be read, but it cannot be changed.
    ReadOnly,
    /// The ID of the layout could not be read.
    LayoutId(PermanentIdError),
    /// SQLite cannot use a write-ahead log in this folder. The error holds the
    /// name of the mode that SQLite uses instead.
    NoWriteAheadLog(String),
}

impl OpenError {
    /// Returns true if the same step can work later, for example after a person
    /// deletes some files from a full disk. Damage in the file never gives such
    /// an error.
    #[must_use]
    pub fn can_work_later(&self) -> bool {
        let Self::Database(error) = self else {
            return matches!(self, Self::InUse);
        };

        matches!(
            error.sqlite_error_code(),
            Some(
                ErrorCode::DiskFull
                    | ErrorCode::SystemIoFailure
                    | ErrorCode::CannotOpen
                    | ErrorCode::PermissionDenied
                    | ErrorCode::DatabaseLocked
                    | ErrorCode::OutOfMemory
            )
        )
    }
}

impl From<rusqlite::Error> for OpenError {
    fn from(error: rusqlite::Error) -> Self {
        // SQLite returns a damaged time, ID, or text without an error. rusqlite
        // returns the error, because it cannot convert the damaged value.
        if matches!(
            error,
            rusqlite::Error::FromSqlConversionFailure(..)
                | rusqlite::Error::InvalidColumnType(..)
                | rusqlite::Error::Utf8Error(..)
        ) {
            return Self::Damaged(error.to_string());
        }

        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy) => Self::InUse,
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => {
                Self::Damaged(error.to_string())
            }
            _ => Self::Database(error),
        }
    }
}

impl From<rusqlite_migration::Error> for OpenError {
    fn from(error: rusqlite_migration::Error) -> Self {
        match error {
            rusqlite_migration::Error::RusqliteError { err, .. } => err.into(),
            other => Self::Tables(other),
        }
    }
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(error) => write!(f, "SQLite cannot use the database: {error}"),
            Self::Damaged(mistake) => write!(f, "the database is damaged: {mistake}"),
            Self::WrongTables => {
                write!(f, "the tables differ from the tables that Dispatch-R makes")
            }
            Self::InUse => write!(f, "another program uses the database"),
            Self::Tables(error) => write!(f, "the tables cannot be brought up to date: {error}"),
            Self::NewerProgram => write!(f, "a newer Dispatch-R wrote the database"),
            Self::OtherLayout(id) => write!(f, "the database belongs to the layout {id}"),
            Self::NoLayout => write!(f, "the database has no layout in it"),
            Self::ReadOnly => write!(f, "the database is write-protected"),
            Self::LayoutId(error) => write!(f, "the ID of the layout cannot be read: {error}"),
            Self::NoWriteAheadLog(mode) => write!(
                f,
                "SQLite cannot use a write-ahead log in this folder; it uses the mode {mode}"
            ),
        }
    }
}

impl Error for OpenError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            Self::Tables(error) => Some(error),
            Self::LayoutId(error) => Some(error),
            Self::Damaged(_)
            | Self::WrongTables
            | Self::InUse
            | Self::NewerProgram
            | Self::OtherLayout(_)
            | Self::NoLayout
            | Self::ReadOnly
            | Self::NoWriteAheadLog(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use dispatchrr_core::PermanentId;

    use super::OpenError;

    #[test]
    fn each_message_tells_a_person_what_is_wrong() {
        let id: PermanentId = "3jzfcijpj2z2a".parse().unwrap();

        for (error, message) in [
            (
                OpenError::Damaged("Page 3: never used".to_owned()),
                "the database is damaged: Page 3: never used",
            ),
            (
                OpenError::WrongTables,
                "the tables differ from the tables that Dispatch-R makes",
            ),
            (OpenError::InUse, "another program uses the database"),
            (
                OpenError::NewerProgram,
                "a newer Dispatch-R wrote the database",
            ),
            (
                OpenError::OtherLayout(id),
                "the database belongs to the layout 3jzfcijpj2z2a",
            ),
            (OpenError::NoLayout, "the database has no layout in it"),
            (OpenError::ReadOnly, "the database is write-protected"),
            (
                OpenError::NoWriteAheadLog("delete".to_owned()),
                "SQLite cannot use a write-ahead log in this folder; it uses the mode delete",
            ),
        ] {
            assert_eq!(error.to_string(), message);
            assert!(error.source().is_none(), "{error:?}");
        }
    }

    #[test]
    fn a_message_ends_with_the_reason_from_the_other_crate() {
        let not_an_id = "yard".parse::<PermanentId>().unwrap_err();

        for (error, start) in [
            (
                OpenError::Database(rusqlite::Error::InvalidQuery),
                "SQLite cannot use the database: ",
            ),
            (
                OpenError::Tables(rusqlite_migration::Error::InvalidUserVersion),
                "the tables cannot be brought up to date: ",
            ),
            (
                OpenError::LayoutId(not_an_id),
                "the ID of the layout cannot be read: ",
            ),
        ] {
            let reason = error.source().unwrap().to_string();
            assert_eq!(error.to_string(), format!("{start}{reason}"));
        }
    }

    #[test]
    fn only_a_fault_outside_the_file_can_work_later() {
        use rusqlite::ffi;

        for (code, can_work_later) in [
            (ffi::SQLITE_FULL, true),
            (ffi::SQLITE_IOERR_WRITE, true),
            (ffi::SQLITE_CANTOPEN, true),
            (ffi::SQLITE_PERM, true),
            (ffi::SQLITE_LOCKED, true),
            (ffi::SQLITE_BUSY, true),
            (ffi::SQLITE_NOMEM, true),
            (ffi::SQLITE_CORRUPT, false),
            (ffi::SQLITE_READONLY, false),
            (ffi::SQLITE_CONSTRAINT_UNIQUE, false),
        ] {
            let error = rusqlite::Error::SqliteFailure(ffi::Error::new(code), None);
            let error = OpenError::from(error);
            assert_eq!(error.can_work_later(), can_work_later, "{error}");
        }

        assert!(!OpenError::NoLayout.can_work_later());
    }
}
