//! Opens a copy of a database that comes from a layout's folder. The layout may
//! have come from a stranger. See section 7 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.

use std::path::Path;

use dispatchrr_core::PermanentId;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use rusqlite_migration::{Migrations, SchemaVersion};

use super::{LayoutDatabase, MIGRATIONS, connect, copy::find_mistake, prepare_for};
use crate::OpenError;

impl LayoutDatabase {
    /// Checks a copy of the database of the layout `layout_id` and opens it.
    /// This function changes `file`. The caller first copies the file from the
    /// layout's folder into the data folder.
    ///
    /// # Errors
    ///
    /// Returns [`OpenError::Damaged`] if the file is damaged. Returns
    /// [`OpenError::WrongTables`] if its tables differ from the tables that
    /// Dispatch-R makes. Returns the errors of [`LayoutDatabase::open`] too.
    pub fn open_copy(file: &Path, layout_id: PermanentId) -> Result<Self, OpenError> {
        Self::check_and_open(file, layout_id).map_err(find_damage)
    }

    fn check_and_open(file: &Path, layout_id: PermanentId) -> Result<Self, OpenError> {
        let connection = connect(file, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        // SQLite recommends these settings for a file from an unknown source
        // (https://sqlite.org/security.html).
        connection.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA cell_size_check = ON;")?;
        check_tables(&connection)?;

        if let Some(mistake) = find_mistake(&connection)? {
            return Err(OpenError::Damaged(mistake));
        }

        Self::with_layout(prepare_for(layout_id, connection)?)
    }
}

// The first page of the file has two numbers that describe the file format. If
// one of them is damaged, SQLite reports a read-only database or returns its
// general error code. SQLite calls the general code `SQLITE_ERROR`, and
// rusqlite calls it `Unknown`.
fn find_damage(error: OpenError) -> OpenError {
    let OpenError::Database(cause) = &error else {
        return error;
    };

    match cause.sqlite_error_code() {
        Some(ErrorCode::Unknown | ErrorCode::ReadOnly) => OpenError::Damaged(cause.to_string()),
        _ => error,
    }
}

// A stranger can add a trigger to a database. SQLite would run that trigger
// when Dispatch-R saves a change.
fn check_tables(connection: &Connection) -> Result<(), OpenError> {
    let migrations = Migrations::from_slice(MIGRATIONS);
    let version = migrations.current_version(connection)?;

    if matches!(version, SchemaVersion::Outside(_)) {
        return Err(OpenError::NewerProgram);
    }

    let mut example = Connection::open_in_memory()?;
    migrations.to_version(&mut example, version.into())?;

    if tables(connection)? != tables(&example)? {
        return Err(OpenError::WrongTables);
    }

    Ok(())
}

type TableEntry = (String, String, Option<String>);

fn tables(connection: &Connection) -> rusqlite::Result<Vec<TableEntry>> {
    connection
        .prepare("SELECT type, name, sql FROM sqlite_schema ORDER BY type, name")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect()
}
