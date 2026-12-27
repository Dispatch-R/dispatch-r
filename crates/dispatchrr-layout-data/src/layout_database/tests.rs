//! The values come from <https://sqlite.org/pragma.html>.

use std::error::Error;
use std::slice::from_ref;

use rusqlite::{Connection, OpenFlags};
use rusqlite_migration::M;

use super::{LayoutDatabase, connect, prepare};
use crate::OpenError;

// SQLite keeps these settings only while the file is open.
#[test]
fn an_open_database_waits_until_each_change_is_on_the_disk() -> Result<(), Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("layout.sqlite3");
    let database = LayoutDatabase::create(&file, "3jzfcijpj2z2a".parse()?)?;
    let setting = |name| -> rusqlite::Result<i64> {
        database
            .connection
            .pragma_query_value(None, name, |row| row.get(0))
    };
    assert_eq!(setting("synchronous")?, 2, "2 means FULL");
    assert_eq!(setting("fullfsync")?, 1);
    assert_eq!(setting("foreign_keys")?, 1);
    Ok(())
}

// SQLite recommends these settings (https://sqlite.org/security.html).
#[test]
fn an_opened_copy_has_the_settings_for_files_from_an_unknown_source() -> Result<(), Box<dyn Error>>
{
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("copy.sqlite3");
    let id = "3jzfcijpj2z2a".parse()?;
    LayoutDatabase::create(&file, id)?.close()?;
    let connection = LayoutDatabase::open_copy(&file, id)?.connection;
    let setting = |name| connection.pragma_query_value(None, name, |row| row.get::<_, i64>(0));
    assert_eq!(setting("trusted_schema")?, 0);
    assert_eq!(setting("cell_size_check")?, 1);
    Ok(())
}

// If foreign keys are on, SQLite deletes the tracks of every yard when a
// migration drops the yard table (https://sqlite.org/foreignkeys.html).
#[test]
fn a_migration_that_replaces_a_table_keeps_the_rows_that_belong_to_it() -> Result<(), Box<dyn Error>>
{
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("layout.sqlite3");
    let tables = M::up(
        "CREATE TABLE yard (id INTEGER PRIMARY KEY);
         CREATE TABLE track (yard INTEGER REFERENCES yard ON DELETE CASCADE);
         INSERT INTO yard VALUES (1);
         INSERT INTO track VALUES (1);",
    );
    let new_yard_table = M::up(
        "CREATE TABLE new_yard (id INTEGER PRIMARY KEY, name TEXT);
         INSERT INTO new_yard (id) SELECT id FROM yard;
         DROP TABLE yard;
         ALTER TABLE new_yard RENAME TO yard;",
    );
    prepare(Connection::open(&file)?, from_ref(&tables))?;
    let connection = prepare(Connection::open(&file)?, &[tables, new_yard_table])?;
    let tracks: i64 = connection.query_row("SELECT count(*) FROM track", [], |row| row.get(0))?;
    assert_eq!(tracks, 1);
    Ok(())
}

// If a file is write-protected, SQLite opens the file only for reading and
// reports no error (https://sqlite.org/c3ref/open.html).
#[test]
fn a_database_that_can_only_be_read_is_refused() -> Result<(), Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("layout.sqlite3");
    LayoutDatabase::create(&file, "3jzfcijpj2z2a".parse()?)?.close()?;
    let answer = connect(&file, OpenFlags::SQLITE_OPEN_READ_ONLY);
    assert!(matches!(answer, Err(OpenError::ReadOnly)), "{answer:?}");
    Ok(())
}
