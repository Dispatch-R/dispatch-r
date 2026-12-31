//! Saves the good rows of a damaged database. See section 7 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.
//!
//! Dispatch-R starts with the newest good copy. That copy lacks the changes
//! that were made after it. This module removes the damaged rows from the
//! damaged database. `LayoutDatabase::join` then adds the missing changes to
//! the good copy.

use std::path::Path;

use rusqlite::{Connection, OpenFlags, Row};
use serde::{Deserialize, Serialize};
use time::UtcDateTime;

use super::open_copy::tables;
use super::row_checksum::tables_with_columns;
use super::{LayoutDatabase, connect};
use crate::{OpenError, SavedRequest};

/// A change or a fact that a repair could not save.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LostValue {
    /// The time of the request. If the request is damaged too, the time is
    /// `None`.
    pub saved_at: Option<UtcDateTime>,
    /// The ID of the record. The damage may have changed the ID.
    pub record: String,
    /// The type of the change or the name of the fact. The damage may have
    /// changed the text.
    pub name: String,
}

impl LayoutDatabase {
    /// Adds every good change that is only in `damaged`, and returns the lost
    /// values. The function changes the file `damaged`. The function gives the
    /// request `after_join` to [`LayoutDatabase::join`].
    ///
    /// # Errors
    ///
    /// Returns an [`OpenError`] if the structure of the file is damaged, if a
    /// missing row is found, or if the damage gave two requests the same ID.
    /// This database then stays as it was.
    pub fn repair(
        &mut self,
        damaged: &Path,
        after_join: &SavedRequest,
    ) -> Result<Vec<LostValue>, OpenError> {
        self.build_indexes_again(damaged)?;
        let lost = self.with_attached(damaged, remove_damaged_rows)?;
        // `join` checks the whole file before it uses a row.
        self.join(damaged, after_join)?;
        Ok(lost)
    }

    // If a value in an index is damaged, the index no longer fits its table.
    // SQLite's integrity check would then refuse the file.
    fn build_indexes_again(&self, damaged: &Path) -> Result<(), OpenError> {
        let connection = connect(damaged, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        connection.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA cell_size_check = ON;")?;

        if tables(&connection)? != tables(&self.connection)? {
            return Err(OpenError::WrongTables);
        }

        // `REINDEX` also builds the tables without row numbers again. After
        // that, the integrity check no longer finds a missing row.
        if let Some(mistake) = find_missing_rows(&connection)? {
            return Err(OpenError::Damaged(mistake));
        }

        connection.execute_batch("REINDEX")?;
        connection.close().map_err(|(_, error)| error)?;
        Ok(())
    }
}

// These messages of SQLite are about a wrong value in a row or in an index. All
// other messages can mean that a row is missing. The list of lost values would
// then not be complete.
const MESSAGES_ABOUT_VALUES: [&str; 6] = [
    " missing from index ",
    " values differ from index ",
    "non-unique entry in index ",
    "row not in PRIMARY KEY order for ",
    " value in ",
    "CHECK constraint failed in ",
];

// If the power fails, a disk can keep an older version of a page. Each row on
// that page has the right checksum, but the newest rows are missing. If the
// number of rows then differs from the number of entries in an index, SQLite
// reports the wrong number. If the older page repeats a row, the numbers can be
// equal, but `REINDEX` returns an error. The tables `fact` and `clash` have no
// index. SQLite does not find an older page of these tables.
fn find_missing_rows(connection: &Connection) -> rusqlite::Result<Option<String>> {
    // Without a number, SQLite stops after 100 messages.
    let mut check = connection.prepare("PRAGMA integrity_check(1000000000)")?;
    let messages = check.query_map([], |row| row.get::<_, String>(0))?;

    for message in messages {
        let message = message?;
        let is_about_a_value = MESSAGES_ABOUT_VALUES
            .iter()
            .any(|part| message.contains(part));

        if message != "ok" && !is_about_a_value {
            return Ok(Some(message));
        }
    }

    Ok(None)
}

// The damaged database is attached under the name `copy`.
fn remove_damaged_rows(connection: &Connection) -> rusqlite::Result<Vec<LostValue>> {
    let transaction = connection.unchecked_transaction()?;

    for (table, columns) in tables_with_columns(&transaction)? {
        transaction.execute_batch(&format!(
            "CREATE TABLE temp.bad_{table} AS
                 SELECT * FROM copy.{table} WHERE checksum IS NOT row_checksum({columns})"
        ))?;
    }

    // The good copy has the older requests. If a damaged row has the ID or the
    // save mark of an older request, that request replaces the row.
    transaction.execute_batch(
        "UPDATE copy.layout SET (id, copy_number) = (SELECT id, copy_number FROM main.layout)
             WHERE EXISTS (SELECT 1 FROM bad_layout);
         UPDATE OR IGNORE copy.request AS bad
             SET id = good.id, number = good.number, fingerprint = good.fingerprint,
                 sender = good.sender, saved_at = good.saved_at, save_mark = good.save_mark
             FROM main.request AS good
             WHERE bad.id IN (SELECT id FROM bad_request)
                 AND (good.id = bad.id OR good.save_mark = bad.save_mark);
         CREATE TABLE temp.good_request AS
             SELECT id FROM copy.request
             WHERE id IN (SELECT id FROM main.request)
                 OR id NOT IN (SELECT id FROM bad_request);",
    )?;

    let lost = list_lost_values(&transaction)?;

    // The rows of `request` go last, because the other tables refer to them.
    transaction.execute_batch(
        "DELETE FROM copy.change
             WHERE (request, position) IN (SELECT request, position FROM bad_change)
                 OR request NOT IN (SELECT id FROM good_request);
         DELETE FROM copy.fact
             WHERE (record, name) IN (SELECT record, name FROM bad_fact)
                 OR request NOT IN (SELECT id FROM good_request);
         DELETE FROM copy.clash
             WHERE (record, name, request) IN (SELECT record, name, request FROM bad_clash)
                 OR request NOT IN (SELECT id FROM good_request);
         UPDATE copy.clash SET answer = NULL
             WHERE answer NOT IN (SELECT id FROM good_request);
         DELETE FROM copy.request WHERE id NOT IN (SELECT id FROM good_request);
         DROP TABLE temp.good_request;",
    )?;

    for (table, _) in tables_with_columns(&transaction)? {
        transaction.execute_batch(&format!("DROP TABLE temp.bad_{table}"))?;
    }

    transaction.commit()?;
    Ok(lost)
}

// If a removed row is not in the good copy, its value is lost. The damage can
// change the ID of a newer request in `fact` into the ID of an older request.
// To find that case, the query also compares the checksum and the value of the
// fact. If the damage is in the ID of an older row, the list also has a value
// that is not lost.
fn list_lost_values(connection: &Connection) -> rusqlite::Result<Vec<LostValue>> {
    connection
        .prepare(
            "SELECT saved_at, record, type
             FROM copy.change AS lost LEFT JOIN copy.request
                 ON id = request AND id IN (SELECT id FROM good_request)
             WHERE ((request, position) IN (SELECT request, position FROM bad_change)
                     OR request NOT IN (SELECT id FROM good_request))
                 AND (request, position) NOT IN (SELECT request, position FROM main.change)
             UNION ALL
             SELECT saved_at, record, name
             FROM copy.fact AS lost LEFT JOIN copy.request
                 ON id = request AND id IN (SELECT id FROM good_request)
             WHERE ((record, name) IN (SELECT record, name FROM bad_fact)
                     OR request NOT IN (SELECT id FROM good_request))
                 AND NOT EXISTS (
                     SELECT 1 FROM main.fact AS good
                     WHERE (good.record, good.name, good.request)
                             = (lost.record, lost.name, lost.request)
                         AND (good.checksum = lost.checksum OR good.value IS lost.value))
             UNION ALL
             SELECT saved_at, record, name
             FROM copy.clash AS lost LEFT JOIN copy.request
                 ON id = request AND id IN (SELECT id FROM good_request)
             WHERE ((record, name, request) IN (SELECT record, name, request FROM bad_clash)
                     OR request NOT IN (SELECT id FROM good_request))
                 AND (record, name, request)
                     NOT IN (SELECT record, name, request FROM main.clash)",
        )?
        .query_map([], |row| {
            Ok(LostValue {
                saved_at: row.get(0)?,
                record: read_damaged_text(row, 1)?,
                name: read_damaged_text(row, 2)?,
            })
        })?
        .collect()
}

// The damage may have left text that is not valid UTF-8.
fn read_damaged_text(row: &Row<'_>, column: usize) -> rusqlite::Result<String> {
    let bytes = row.get_ref(column)?.as_bytes().unwrap_or_default();
    Ok(String::from_utf8_lossy(bytes).into_owned())
}
