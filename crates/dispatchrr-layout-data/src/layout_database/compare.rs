//! Compares a database with the copy in the layout's folder. See section 8 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.

use std::path::Path;

use rusqlite::{Connection, params};
use time::{Duration, UtcDateTime};

use super::LayoutDatabase;
use crate::{OpenError, SaveMark};

/// If a file server loses its power, it can lose the newest changes. Nobody has
/// measured how many minutes it can lose, and this limit is a guess. See
/// section 2 of the record for the reason that a limit exists.
const LONGEST_LOSS: Duration = Duration::minutes(10);

/// The changes in a copy, compared with the changes in the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyState {
    /// The database has every change that is in the copy. The copy can also be
    /// one that a file server brought back after it lost the last 10 minutes.
    NothingNew,
    /// The copy has every change that is in the database, and more.
    OnlyCopyChanged,
    /// The copy and the database each have changes that the other lacks.
    BothChanged,
    /// The copy does not have the save mark. A person may have put an older
    /// version of the layout's folder back.
    MarkMissing,
}

impl LayoutDatabase {
    /// Compares the database with a copy. `mark` is the save mark of the last
    /// copy that this install wrote into the layout's folder. `lost_touch_at`
    /// is the time when this install lost touch with that folder.
    ///
    /// TODO: compare the numbers of the two copies too. Another install can
    /// hand the layout over without changing anything else. Only the copy with
    /// the higher number then shows the hand-over. The database does not keep
    /// the hand-over yet.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`LayoutDatabase::open_copy`]. That function also
    /// changes the copy.
    pub fn compare(
        &self,
        copy: &Path,
        mark: SaveMark,
        lost_touch_at: UtcDateTime,
    ) -> Result<CopyState, OpenError> {
        self.with_copy(copy, |connection| {
            compare_with_copy(connection, mark, lost_touch_at)
        })
    }
}

fn compare_with_copy(
    connection: &Connection,
    mark: SaveMark,
    lost_touch_at: UtcDateTime,
) -> rusqlite::Result<CopyState> {
    let (has_mark, copy_changed, database_changed): (bool, bool, bool) = connection.query_row(
        "SELECT
             EXISTS (SELECT 1 FROM copy.request WHERE save_mark = ?1),
             EXISTS (SELECT id FROM copy.request EXCEPT SELECT id FROM main.request),
             EXISTS (SELECT id FROM main.request EXCEPT SELECT id FROM copy.request)",
        params![mark.0],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;

    if !has_mark && (copy_changed || !lost_only_recent_changes(connection, mark, lost_touch_at)?) {
        return Ok(CopyState::MarkMissing);
    }

    Ok(match (copy_changed, database_changed) {
        (false, _) => CopyState::NothingNew,
        (true, false) => CopyState::OnlyCopyChanged,
        (true, true) => CopyState::BothChanged,
    })
}

// The change with the save mark was the newest change in the last copy that
// this install wrote. This function skips the changes with a higher number.
// They were never in the folder, and the file server cannot have lost them.
fn lost_only_recent_changes(
    connection: &Connection,
    mark: SaveMark,
    lost_touch_at: UtcDateTime,
) -> rusqlite::Result<bool> {
    let oldest: Option<UtcDateTime> = connection.query_row(
        "SELECT min(lost.saved_at)
         FROM main.request AS newest JOIN main.request AS lost ON lost.number <= newest.number
         WHERE newest.save_mark = ?1 AND lost.id NOT IN (SELECT id FROM copy.request)",
        params![mark.0],
        |row| row.get(0),
    )?;

    Ok(oldest.is_some_and(|oldest| lost_touch_at - oldest <= LONGEST_LOSS))
}
