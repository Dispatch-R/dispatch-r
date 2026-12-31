//! Gives the open database of the layout to the code that reads and saves
//! changes. The thread of [`layout_saver`](crate::layout_saver) opens and
//! closes the database.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use dispatchrr_core::{PermanentId, RequestStamp};
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, SavedChange, SavedRequest};
use serde_json::Value;
use time::UtcDateTime;

use crate::database_copier::{Problem, RunningCopier};
use crate::database_restore::{new_save_mark, own_request};
use crate::running_mark::RunningMark;

/// Reads the open database of a layout and saves changes in it. After each
/// save, the copier makes a new copy of the database.
#[derive(Debug)]
pub struct OpenDatabase {
    layout_id: PermanentId,
    database: Arc<Mutex<LayoutDatabase>>,
    copier: RunningCopier,
    running_mark: Arc<RunningMark>,
}

impl OpenDatabase {
    pub(crate) fn new(
        layout_id: PermanentId,
        database: Arc<Mutex<LayoutDatabase>>,
        copier: RunningCopier,
        running_mark: Arc<RunningMark>,
    ) -> Self {
        Self {
            layout_id,
            database,
            copier,
            running_mark,
        }
    }

    /// Returns the ID of the open layout. If a request names another layout,
    /// the caller has to refuse the request.
    pub fn layout_id(&self) -> PermanentId {
        self.layout_id
    }

    /// Reads from the database. If a copy is being made, this function waits.
    pub fn read<T>(&self, work: impl FnOnce(&LayoutDatabase) -> T) -> T {
        work(&self.lock())
    }

    /// Saves facts that Dispatch-R itself found out.
    ///
    /// # Errors
    ///
    /// Returns an error if another program has taken the data folder, or if the
    /// facts cannot be saved. None of them is then saved.
    pub fn save_facts(
        &self,
        sender: RequestSender,
        facts: BTreeMap<PermanentId, BTreeMap<String, Value>>,
    ) -> Result<(), Problem> {
        self.save(&own_request(sender, facts)?)
    }

    /// Saves the changes of a request.
    ///
    /// # Errors
    ///
    /// Returns an error if another program has taken the data folder, if a
    /// saved request has the same ID, or if the database cannot be written.
    /// None of the changes is then saved.
    pub fn save_changes(
        &self,
        stamp: RequestStamp,
        sender: RequestSender,
        changes: Vec<SavedChange>,
    ) -> Result<(), Problem> {
        self.save(&SavedRequest {
            stamp,
            sender,
            saved_at: UtcDateTime::now(),
            save_mark: new_save_mark()?,
            changes,
            facts: BTreeMap::new(),
        })
    }

    // Asks for a new copy at once if the last copy failed.
    pub(crate) fn try_again_now(&self) {
        self.copier.try_again_now();
    }

    fn save(&self, request: &SavedRequest) -> Result<(), Problem> {
        self.running_mark.check()?;
        self.lock().save(request)?;
        self.copier.database_changed();
        Ok(())
    }

    // If a thread panics during a save, SQLite takes back the whole save. The
    // database can still be used after that.
    fn lock(&self) -> MutexGuard<'_, LayoutDatabase> {
        self.database.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The server uses this type to reach the open database. If you clone a value
/// of this type, both values give you the same database.
#[derive(Debug, Clone, Default)]
pub struct SharedDatabase(Arc<Mutex<Option<OpenDatabase>>>);

impl SharedDatabase {
    /// Runs `work` with the open database. Returns `None` if no database is
    /// open. The database stays open until `work` ends. If `work` calls `with`
    /// again, it waits forever.
    pub fn with<T>(&self, work: impl FnOnce(&OpenDatabase) -> T) -> Option<T> {
        self.lock().as_ref().map(work)
    }

    pub(crate) fn open(&self, database: OpenDatabase) {
        *self.lock() = Some(database);
    }

    // Closes the database for new changes. The caller gets the copier and has
    // to make the last copy with it.
    pub(crate) fn close(&self) -> Option<RunningCopier> {
        self.lock().take().map(|database| database.copier)
    }

    fn lock(&self) -> MutexGuard<'_, Option<OpenDatabase>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
