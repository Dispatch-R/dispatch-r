//! Joins the changes that two installs made to the same layout. See section 8
//! of `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.

use std::path::Path;

use dispatchrr_core::PermanentId;
use rusqlite::Transaction;
use serde_json::Value;

use super::LayoutDatabase;
use super::requests::{read_id, save_request};
use crate::{OpenError, SavedRequest};

/// A fact that two installs changed in different ways. If a value is `None`,
/// that install removed the fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clash {
    /// The record that the fact is about.
    pub record: PermanentId,
    /// The name of the fact.
    pub name: String,
    /// The value that the fact has now.
    pub kept: Option<Value>,
    /// The value from the other install.
    pub other: Option<Value>,
}

impl LayoutDatabase {
    /// Adds every request that is only in `copy`. If both databases had
    /// changes, the join also saves `after_join`. See this crate's README for
    /// the rules of a join.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`LayoutDatabase::open_copy`]. If joining fails,
    /// this database stays as it was.
    pub fn join(&mut self, copy: &Path, after_join: &SavedRequest) -> Result<(), OpenError> {
        self.with_copy(copy, |connection| {
            join_copy(connection.unchecked_transaction()?, after_join)
        })
    }

    /// Returns each fact that two installs changed in different ways. If a
    /// person picks a value, the caller saves a request that sets the fact. The
    /// fact is then off this list.
    ///
    /// TODO: also list the values that the home program holds, such as the
    /// place of a car. These values are not facts in this database yet. If two
    /// installs move the same car, a person has to pick one of the moves before
    /// Dispatch-R writes it to the home program's files.
    ///
    /// # Errors
    ///
    /// Returns an error if `SQLite` cannot read the database.
    pub fn clashes(&self) -> rusqlite::Result<Vec<Clash>> {
        self.connection
            .prepare(
                "SELECT record, name, fact.value AS kept, clash.value AS other
                 FROM clash JOIN fact USING (record, name)
                 WHERE clash.answer IS NULL AND fact.value IS NOT clash.value
                 ORDER BY record, name, clash.request",
            )?
            .query_map([], |row| {
                Ok(Clash {
                    record: read_id(row, "record")?,
                    name: row.get("name")?,
                    kept: row.get("kept")?,
                    other: row.get("other")?,
                })
            })?
            .collect()
    }
}

// A request is missing from a database if its ID is not in the table `request`.
// Both installs may have given the same number to different requests. Each
// added request gets a new number above the highest number in this database.
fn join_copy(transaction: Transaction<'_>, after_join: &SavedRequest) -> rusqlite::Result<()> {
    transaction.execute_batch(
        "CREATE TABLE temp.only_here AS
             SELECT id FROM main.request WHERE id NOT IN (SELECT id FROM copy.request);
         CREATE TABLE temp.only_in_copy AS
             SELECT id FROM copy.request WHERE id NOT IN (SELECT id FROM main.request);

         INSERT INTO main.request (id, number, fingerprint, sender, saved_at, save_mark)
             SELECT
                 id,
                 (SELECT ifnull(max(number), 0) FROM main.request)
                     + row_number() OVER (ORDER BY number, id),
                 fingerprint, sender, saved_at, save_mark
             FROM copy.request WHERE id IN only_in_copy;
         INSERT INTO main.change (request, position, type, record, was, now, is_waiting)
             SELECT request, position, type, record, was, now, is_waiting
             FROM copy.change WHERE request IN only_in_copy;

         INSERT INTO main.clash (record, name, value, request)
             SELECT record, name, here.value, here.request
             FROM main.fact AS here JOIN copy.fact AS there USING (record, name)
             WHERE here.request IN only_here
                 AND there.request IN only_in_copy
                 AND here.value IS NOT there.value
             ON CONFLICT DO NOTHING;
         INSERT INTO main.clash (record, name, value, request, answer)
             SELECT record, name, value, request, answer FROM copy.clash WHERE true
             ON CONFLICT DO UPDATE SET answer = ifnull(answer, excluded.answer);
         INSERT INTO main.fact (record, name, value, request)
             SELECT record, name, value, request
             FROM copy.fact WHERE request IN only_in_copy
             ON CONFLICT DO UPDATE SET value = excluded.value, request = excluded.request;

         UPDATE main.layout
             SET copy_number = max(copy_number, (SELECT copy_number FROM copy.layout));",
    )?;

    let both_changed: bool = transaction.query_row(
        "SELECT EXISTS (SELECT 1 FROM temp.only_here)
             AND EXISTS (SELECT 1 FROM temp.only_in_copy)",
        [],
        |row| row.get(0),
    )?;

    if both_changed {
        save_request(&transaction, after_join)?;
    }

    transaction.execute_batch("DROP TABLE temp.only_here; DROP TABLE temp.only_in_copy;")?;
    transaction.commit()
}
