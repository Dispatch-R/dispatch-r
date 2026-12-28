//! Finds a damaged value in a database. SQLite's integrity check looks only at
//! the structure of the file. If damage turns one valid value into another,
//! SQLite reports no error.
//!
//! Each table has a column `checksum`. SQLite calculates the checksum again
//! each time it writes the row. We also looked at these projects:
//!
//! - SQLite's extension [`cksumvfs`](https://sqlite.org/cksumvfs.html) adds a
//!   checksum to each page of the file. The extension is written in C. This
//!   project allows no `unsafe` code, and a call to C code is `unsafe`.
//! - The crate [`redblue-sqlite`](https://crates.io/crates/redblue-sqlite) adds
//!   one checksum to the whole file. The crate removes the checksum at the
//!   first change and adds a new one when the file is closed. After a power
//!   failure, the database has no checksum.
//! - The crate [`sqlite-hashes`](https://crates.io/crates/sqlite-hashes) has
//!   functions for checksums, but they refuse numbers. SQLite also does not
//!   allow these functions in the definition of a table.

use rusqlite::functions::{Context, FunctionFlags};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension};

/// Adds the SQL function `row_checksum`. SQLite needs this function to write a
/// row, but not to read one. Other programs can still show the tables.
pub(super) fn add_row_checksum(connection: &Connection) -> rusqlite::Result<()> {
    // `open_copy` turns `trusted_schema` off. A table can then use only the
    // functions that are marked as innocuous.
    let flags = FunctionFlags::from_iter([
        FunctionFlags::SQLITE_UTF8,
        FunctionFlags::SQLITE_DETERMINISTIC,
        FunctionFlags::SQLITE_INNOCUOUS,
    ]);
    connection.create_scalar_function("row_checksum", -1, flags, |row| Ok(checksum(row)))
}

// Never change this calculation after a release. If it changes, Dispatch-R
// takes every older database for a damaged one.
fn checksum(row: &Context<'_>) -> u32 {
    let mut hasher = crc32fast::Hasher::new();

    for column in 0..row.len() {
        let number;

        let (type_number, bytes): (u8, &[u8]) = match row.get_raw(column) {
            ValueRef::Null => (0, &[]),
            ValueRef::Integer(value) => {
                number = value.to_le_bytes();
                (1, &number)
            }
            ValueRef::Real(value) => {
                number = value.to_le_bytes();
                (2, &number)
            }
            ValueRef::Text(text) => (3, text),
            ValueRef::Blob(blob) => (4, blob),
        };

        // Without the length, a letter could move from one column to the next,
        // and the checksum would stay the same.
        hasher.update(&[type_number]);
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }

    hasher.finalize()
}

/// Returns the name of a table that has a row with a wrong checksum.
pub(super) fn find_damaged_table(connection: &Connection) -> rusqlite::Result<Option<String>> {
    for (table, columns) in tables_with_columns(connection)? {
        let query = format!("SELECT 1 FROM {table} WHERE checksum IS NOT row_checksum({columns})");

        if connection
            .query_row(&query, [], |_| Ok(()))
            .optional()?
            .is_some()
        {
            return Ok(Some(table));
        }
    }

    Ok(None)
}

// Returns the name of each table, and the names of its columns as one text.
// `pragma_table_info` leaves out the column `checksum`, because SQLite
// calculates that column.
pub(super) fn tables_with_columns(
    connection: &Connection,
) -> rusqlite::Result<Vec<(String, String)>> {
    connection
        .prepare(
            "SELECT entry.name, group_concat(info.name, ', ' ORDER BY info.cid)
             FROM sqlite_schema AS entry JOIN pragma_table_info(entry.name) AS info
             WHERE entry.type = 'table'
             GROUP BY entry.name",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use rusqlite_migration::Migrations;

    use super::super::MIGRATIONS;
    use super::{add_row_checksum, tables_with_columns};

    // If a table left a column out, `open_copy` would refuse every database
    // that has a row in that table.
    #[test]
    fn each_checksum_uses_all_columns_of_its_table() -> Result<(), Box<dyn std::error::Error>> {
        let mut connection = Connection::open_in_memory()?;
        add_row_checksum(&connection)?;
        Migrations::from_slice(MIGRATIONS).to_latest(&mut connection)?;
        let tables = tables_with_columns(&connection)?;
        assert_ne!(tables, Vec::new());

        for (table, columns) in tables {
            let query = "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?1";
            let text: String = connection.query_row(query, [&table], |row| row.get(0))?;
            let expected = format!("AS (row_checksum({columns})) STORED");
            assert!(text.contains(&expected), "{table}: {expected}");
        }

        Ok(())
    }

    // The function `zlib.crc32` of [Python](https://www.python.org/) gave the
    // expected numbers.
    #[test]
    fn the_calculation_never_changes() -> rusqlite::Result<()> {
        let connection = Connection::open_in_memory()?;
        add_row_checksum(&connection)?;

        for (values, expected) in [
            ("NULL", 3_859_354_798_u32),
            ("7, -1.5, 'yard', x'00ff'", 849_198_666),
            ("'ab', 'c'", 1_668_063_704),
            ("'a', 'bc'", 4_075_672_498),
        ] {
            let query = format!("SELECT row_checksum({values})");
            let answer: u32 = connection.query_row(&query, [], |row| row.get(0))?;
            assert_eq!(answer, expected, "{values}");
        }

        Ok(())
    }
}
