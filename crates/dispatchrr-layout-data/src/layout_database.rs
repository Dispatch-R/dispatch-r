//! Opens the database of a layout.

use std::path::Path;

use dispatchrr_core::PermanentId;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use rusqlite_migration::{M, Migrations};

use crate::OpenError;

mod compare;
mod copy;
mod join;
mod open_copy;
mod repair;
mod requests;
mod row_checksum;
#[cfg(test)]
mod tests;

pub use compare::CopyState;
pub use copy::CopyError;
pub use join::Clash;
pub use repair::LostValue;

// Each migration changes the tables of an older database to the tables of a
// newer Dispatch-R. Never change a migration after a release. People have
// databases that the migration has already changed. If even one space in the
// text of a table changes, `open_copy` refuses every older copy. Add a new
// migration to the end. If the tables have foreign keys, call
// `foreign_key_check` on the new migration. Each table needs a column
// `checksum`. See this crate's README.
//
// TODO: Make a backup of a person's database before a new migration changes it.
// Without the backup, a person cannot go back to the older Dispatch-R.
const MIGRATIONS: &[M<'static>] = &[M::up(
    "CREATE TABLE layout (
        only_row INTEGER PRIMARY KEY CHECK (only_row = 1),
        id TEXT NOT NULL,
        -- The program reads the number as a `u32`.
        copy_number INTEGER NOT NULL DEFAULT 0 CHECK (copy_number <= 4294967295),
        checksum INTEGER NOT NULL AS (row_checksum(only_row, id, copy_number)) STORED
    ) STRICT;

    -- The number gives the order of the saves in this database. The number is
    -- not the key, because another install can give the same number to a
    -- different request.
    CREATE TABLE request (
        id TEXT PRIMARY KEY,
        number INTEGER NOT NULL,
        fingerprint TEXT NOT NULL,
        sender TEXT NOT NULL,
        saved_at TEXT NOT NULL,
        save_mark BLOB NOT NULL UNIQUE,
        checksum INTEGER NOT NULL AS (row_checksum(id, number, fingerprint, sender, saved_at, save_mark)) STORED
    ) STRICT, WITHOUT ROWID;
    CREATE INDEX request_by_number ON request (number);

    CREATE TABLE change (
        request TEXT NOT NULL REFERENCES request (id),
        position INTEGER NOT NULL,
        type TEXT NOT NULL,
        record TEXT NOT NULL,
        was TEXT,
        now TEXT,
        is_waiting INTEGER NOT NULL,
        checksum INTEGER NOT NULL AS (row_checksum(request, position, type, record, was, now, is_waiting)) STORED,
        PRIMARY KEY (request, position)
    ) STRICT, WITHOUT ROWID;
    -- This index has every row. An index with only the waiting rows would not
    -- show that a row is missing. See `repair.rs`.
    CREATE INDEX change_by_waiting ON change (is_waiting);

    CREATE TABLE fact (
        record TEXT NOT NULL,
        name TEXT NOT NULL,
        -- If a request removes a fact, the row stays and has no value. Another
        -- install can then find out that the fact was removed.
        value ANY,
        -- The request that set the value or removed the fact.
        request TEXT NOT NULL REFERENCES request (id),
        checksum INTEGER NOT NULL AS (row_checksum(record, name, value, request)) STORED,
        PRIMARY KEY (record, name)
    ) STRICT, WITHOUT ROWID;

    -- If two installs changed a fact in different ways, this table has the
    -- value that was not kept. The column `request` has the request that set
    -- this value. After a person picks a value, the column `answer` has the
    -- request that saved the choice.
    CREATE TABLE clash (
        record TEXT NOT NULL,
        name TEXT NOT NULL,
        value ANY,
        request TEXT NOT NULL REFERENCES request (id),
        answer TEXT REFERENCES request (id),
        checksum INTEGER NOT NULL AS (row_checksum(record, name, value, request, answer)) STORED,
        PRIMARY KEY (record, name, request)
    ) STRICT, WITHOUT ROWID;",
)];

// SQLite cannot open a database on many network shares with its usual lock.
// With the lock `unix-excl` (https://sqlite.org/vfs.html), SQLite can open the
// database there. Some shares do not pass this lock on to other computers. See
// this crate's README for what the caller does about it.
#[cfg(unix)]
const FILE_LOCK: &str = "unix-excl";
#[cfg(windows)]
const FILE_LOCK: &str = "win32";

/// The open database of one layout. While it is open, SQLite keeps every other
/// program on this computer out of the file.
#[derive(Debug)]
pub struct LayoutDatabase {
    connection: Connection,
}

impl LayoutDatabase {
    /// Opens the database of the layout `layout_id` in `file`.
    ///
    /// # Errors
    ///
    /// Returns an [`OpenError`] if the file is missing or write-protected, if
    /// another program uses it, if it has no layout or another layout in it, or
    /// if a newer Dispatch-R wrote it. Returns [`OpenError::Damaged`] if
    /// `SQLite` finds damage. This function does not look for damage in the
    /// whole file.
    pub fn open(file: &Path, layout_id: PermanentId) -> Result<Self, OpenError> {
        let connection = connect(file, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        Self::with_layout(prepare_for(layout_id, connection)?)
    }

    /// Makes the database of a new layout in `file`. If an earlier call for the
    /// same layout stopped partway, this call finishes the work.
    ///
    /// # Errors
    ///
    /// Returns [`OpenError::OtherLayout`] if the file already has another
    /// layout. Returns another [`OpenError`] if the file cannot be used.
    pub fn create(file: &Path, layout_id: PermanentId) -> Result<Self, OpenError> {
        let connection = connect(file, OpenFlags::default())?;
        let connection = prepare_for(layout_id, connection)?;
        connection.execute(
            "INSERT INTO layout (only_row, id) VALUES (1, ?1) ON CONFLICT DO NOTHING",
            [layout_id.to_string()],
        )?;
        Ok(Self { connection })
    }

    /// Closes the database. If the `LayoutDatabase` is dropped without this
    /// call, the error from closing is lost.
    ///
    /// # Errors
    ///
    /// Returns [`OpenError::Database`] if `SQLite` cannot close the file.
    pub fn close(self) -> Result<(), OpenError> {
        self.connection
            .close()
            .map_err(|(_, error)| OpenError::Database(error))
    }

    fn with_layout(connection: Connection) -> Result<Self, OpenError> {
        read_layout_id(&connection)?.ok_or(OpenError::NoLayout)?;
        Ok(Self { connection })
    }
}

// The write protection is checked before SQLite reads the file. Otherwise,
// SQLite can leave other write-protected files beside the database.
fn connect(file: &Path, flags: OpenFlags) -> Result<Connection, OpenError> {
    let connection = Connection::open_with_flags_and_vfs(file, flags, FILE_LOCK)?;
    row_checksum::add_row_checksum(&connection)?;
    // SQLite takes the lock at the first read, and keeps it until the file is
    // closed.
    connection.pragma_update(None, "locking_mode", "EXCLUSIVE")?;

    if connection.is_readonly("main")? {
        return Err(OpenError::ReadOnly);
    }

    Ok(connection)
}

// If the file has another layout, its tables stay as they are.
fn prepare_for(layout_id: PermanentId, connection: Connection) -> Result<Connection, OpenError> {
    // A newer Dispatch-R may have removed a column that this version reads.
    if Migrations::from_slice(MIGRATIONS).pending_migrations(&connection)? < 0 {
        return Err(OpenError::NewerProgram);
    }

    match read_layout_id(&connection)? {
        Some(found) if found != layout_id => Err(OpenError::OtherLayout(found)),
        _ => prepare(connection, MIGRATIONS),
    }
}

fn read_layout_id(connection: &Connection) -> Result<Option<PermanentId>, OpenError> {
    if !connection.table_exists(None, "layout")? {
        return Ok(None);
    }

    let id: Option<String> = connection
        .query_row("SELECT id FROM layout", [], |row| row.get(0))
        .optional()?;
    id.map(|id| id.parse().map_err(OpenError::LayoutId))
        .transpose()
}

fn prepare(mut connection: Connection, migrations: &[M<'_>]) -> Result<Connection, OpenError> {
    // Without `fullfsync`, a Mac can report that a change is saved before the
    // disk has written it (https://sqlite.org/pragma.html#pragma_fullfsync).
    connection.execute_batch("PRAGMA synchronous = FULL; PRAGMA fullfsync = ON;")?;

    // A migration often copies a table and drops the original. If foreign keys
    // were on, SQLite would also delete the rows of other tables that belong to
    // the dropped table.
    connection.pragma_update(None, "foreign_keys", false)?;
    Migrations::from_slice(migrations).to_latest(&mut connection)?;
    connection.pragma_update(None, "foreign_keys", true)?;

    // If SQLite cannot use a write-ahead log, it answers with another mode and
    // reports no error.
    let mode: String =
        connection.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;

    if mode != "wal" {
        return Err(OpenError::NoWriteAheadLog(mode));
    }

    Ok(connection)
}
