//! Saves requests and reads them back. See section 2 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules. The
//! home program is another program that uses the layout's folder, such as
//! [JMRI](https://www.jmri.org/).

use std::collections::BTreeMap;

use dispatchrr_core::{PermanentId, RequestStamp};
use rusqlite::types::FromSqlError;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use serde::Serialize;
use serde_json::Value;
use time::UtcOffset;

use super::LayoutDatabase;
use crate::{
    RequestSender, RequestState, SaveError, SaveMark, SavedChange, SavedRequest, WaitingChange,
};

impl LayoutDatabase {
    /// Saves the request with its changes and facts. If the call fails, nothing
    /// of the request is saved. The caller first compares the old value of each
    /// change with the layout.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError::AlreadySaved`] if this request was saved before.
    /// Returns [`SaveError::IdTaken`] if a different request has the ID.
    /// Returns [`SaveError::Database`] if `SQLite` cannot save the request.
    pub fn save(&mut self, request: &SavedRequest) -> Result<(), SaveError> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        match find_state(&transaction, &request.stamp, request.sender)? {
            RequestState::New => {}
            RequestState::Repeat => return Err(SaveError::AlreadySaved),
            RequestState::IdTaken => return Err(SaveError::IdTaken),
        }

        save_facts(&transaction, &request.facts)?;
        save_request(&transaction, request)?;
        transaction.commit()?;
        Ok(())
    }

    /// Looks for a saved request that has the ID in `stamp`. If there is one,
    /// this function compares the fingerprints and the senders.
    ///
    /// # Errors
    ///
    /// Returns an error if `SQLite` cannot read the database.
    pub fn state_of(
        &self,
        stamp: &RequestStamp,
        sender: RequestSender,
    ) -> rusqlite::Result<RequestState> {
        find_state(&self.connection, stamp, sender)
    }

    /// Returns the names and values of the facts about a record.
    ///
    /// # Errors
    ///
    /// Returns an error if `SQLite` cannot read the database.
    pub fn facts(&self, record: PermanentId) -> rusqlite::Result<BTreeMap<String, Value>> {
        self.connection
            .prepare_cached("SELECT name, value FROM fact WHERE record = ?1")?
            .query_map([record.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    /// Returns the mark of the newest save. A new layout has no mark.
    ///
    /// # Errors
    ///
    /// Returns an error if `SQLite` cannot read the database.
    pub fn save_mark(&self) -> rusqlite::Result<Option<SaveMark>> {
        self.connection
            .query_row(
                "SELECT save_mark FROM request ORDER BY number DESC, id DESC LIMIT 1",
                [],
                |row| row.get(0).map(SaveMark),
            )
            .optional()
    }

    /// Returns every change that the home program's files do not have yet. The
    /// oldest change comes first.
    ///
    /// TODO: take a change off this list once the home program's files have it.
    /// Until then, every change stays on the list.
    ///
    /// # Errors
    ///
    /// Returns an error if `SQLite` cannot read the database.
    pub fn waiting_changes(&self) -> rusqlite::Result<Vec<WaitingChange>> {
        self.connection
            .prepare(
                "SELECT request, position, type, record, was, now, is_waiting
                 FROM change JOIN request ON request.id = change.request
                 WHERE is_waiting
                 ORDER BY number, request, position",
            )?
            .query_map([], read_change)?
            .collect()
    }
}

fn find_state(
    connection: &Connection,
    stamp: &RequestStamp,
    sender: RequestSender,
) -> rusqlite::Result<RequestState> {
    let saved: Option<(Value, Value)> = connection
        .query_row(
            "SELECT fingerprint, sender FROM request WHERE id = ?1",
            [stamp.id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(match saved {
        None => RequestState::New,
        Some((fingerprint, saved_sender))
            if fingerprint == to_json(stamp.fingerprint)? && saved_sender == to_json(sender)? =>
        {
            RequestState::Repeat
        }
        Some(_) => RequestState::IdTaken,
    })
}

fn to_json(value: impl Serialize) -> rusqlite::Result<Value> {
    serde_json::to_value(value)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

fn save_facts(
    transaction: &Transaction<'_>,
    facts: &BTreeMap<PermanentId, BTreeMap<String, Value>>,
) -> rusqlite::Result<()> {
    let mut remove =
        transaction.prepare_cached("DELETE FROM fact WHERE record = ?1 AND name = ?2")?;
    let mut set = transaction.prepare_cached(
        "INSERT INTO fact (record, name, value) VALUES (?1, ?2, ?3)
         ON CONFLICT DO UPDATE SET value = excluded.value",
    )?;

    for (record, facts) in facts {
        let record = record.to_string();

        for (name, value) in facts {
            if value.is_null() {
                remove.execute(params![record, name])?;
            } else {
                set.execute(params![record, name, value])?;
            }
        }
    }

    Ok(())
}

fn save_request(transaction: &Transaction<'_>, request: &SavedRequest) -> rusqlite::Result<()> {
    let id = request.stamp.id.to_string();
    transaction.execute(
        "INSERT INTO request (id, number, fingerprint, sender, saved_at, save_mark)
         VALUES (?1, (SELECT ifnull(max(number), 0) + 1 FROM request), ?2, ?3, ?4, ?5)",
        params![
            id,
            to_json(request.stamp.fingerprint)?,
            to_json(request.sender)?,
            request.saved_at.to_offset(UtcOffset::UTC),
            request.save_mark.0,
        ],
    )?;
    let mut add = transaction.prepare_cached(
        "INSERT INTO change (request, position, type, record, was, now, is_waiting)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;

    for (position, change) in (0_u32..).zip(&request.changes) {
        add.execute(params![
            id,
            position,
            change.type_name,
            change.record.to_string(),
            change.was,
            change.now,
            change.is_waiting,
        ])?;
    }

    Ok(())
}

fn read_change(row: &Row<'_>) -> rusqlite::Result<WaitingChange> {
    Ok(WaitingChange {
        request: read_id(row, "request")?,
        position: row.get("position")?,
        change: SavedChange {
            type_name: row.get("type")?,
            record: read_id(row, "record")?,
            was: row.get("was")?,
            now: row.get("now")?,
            is_waiting: row.get("is_waiting")?,
        },
    })
}

fn read_id(row: &Row<'_>, column: &str) -> rusqlite::Result<PermanentId> {
    let text: String = row.get(column)?;
    text.parse()
        .map_err(|error| FromSqlError::other(error).into())
}
