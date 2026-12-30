//! These types hold what Dispatch-R saves about each request that it carries
//! out.
//!
//! The home program is another program that uses the files in the layout's
//! folder. [JMRI](https://www.jmri.org/) is one example.

use std::collections::BTreeMap;
use std::fmt;

use dispatchrr_core::{PermanentId, RequestStamp};
use serde::Serialize;
use serde_json::Value;
use time::UtcDateTime;

/// The caller makes a new random mark for each save. If two copies of a layout
/// have different marks, something was saved in one of them after the copy was
/// made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveMark(pub [u8; 16]);

/// A request, its changes, and the new facts that come with them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedRequest {
    /// The ID and the fingerprint of the request.
    pub stamp: RequestStamp,
    /// Who sent the request.
    pub sender: RequestSender,
    /// The time of the save.
    pub saved_at: UtcDateTime,
    /// The new mark that the layout gets with this save.
    pub save_mark: SaveMark,
    /// The changes in the order that the request lists them.
    pub changes: Vec<SavedChange>,
    /// The names and values of the new facts about each record. The home
    /// program has no place for these facts. If a value is `null`, the record
    /// loses that fact.
    pub facts: BTreeMap<PermanentId, BTreeMap<String, Value>>,
}

/// The sender of a saved request.
///
/// TODO: add shared computers, API tokens, and automations, because they can
/// also change a layout. Save only a fingerprint of a computer or a token. The
/// database will be copied into the layout's folder, and a stranger can read
/// that copy. For a shared computer, also save the name that the person gave.
/// Mark the name as not verified. See section 1 of
/// `docs/architecture/0001-architecture-outline.md` for the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RequestSender {
    /// The ID of a person who has a record in the layout.
    Person(PermanentId),
    /// Dispatch-R saved this request after it joined the changes of two
    /// installs. The request has no changes of its own.
    Join,
    /// Dispatch-R saved which cars and locomotives are new or gone in the home
    /// program's files. The request saves these facts. It changes no values.
    NewItems,
    /// The request came from the home network. The database has no name for the
    /// sender, because Dispatch-R has no sign-in yet.
    HomeNetwork,
}

/// One of the changes in a request. See section 2 of
/// `docs/architecture/0012-the-public-interface.md` for the fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedChange {
    /// The type of the change, such as `equipment/change_item`.
    pub type_name: String,
    /// The ID of the changed thing.
    pub record: PermanentId,
    /// The old values. A change that adds something has no old values.
    pub was: Option<Value>,
    /// The new values. A change that deletes something has no new values.
    pub now: Option<Value>,
    /// True if the home program's files need the change and do not have it yet.
    ///
    /// TODO: record which values of the change still wait. JMRI keeps some
    /// values of a locomotive in its roster and others in Operations, and one
    /// of these files can be written before the other. If this flag is cleared
    /// too early, the other file never gets its values.
    pub is_waiting: bool,
}

impl SavedChange {
    /// Returns the values for a new request that undoes this change. Returns
    /// `None` if the log does not have both the old and the new values. The
    /// caller refuses to undo a value that was written to a decoder.
    ///
    /// TODO: undo the changes that have only old or only new values. A person
    /// can add or delete a car by mistake too. Undoing an addition deletes the
    /// car. Undoing a deletion brings the car back from the trash.
    #[must_use]
    pub fn undo(&self) -> Option<UndoValues> {
        let was = self.was.as_ref()?.as_object()?;
        let now = self.now.as_ref()?.as_object()?;

        if !now.keys().all(|name| was.contains_key(name)) {
            return None;
        }

        // Some old values stayed the same. The new request still needs them. To
        // take a car off a shop track, a request also gives the car's place.
        let mut current = was.clone();
        current.extend(now.clone());
        Some(UndoValues {
            was: current.into(),
            now: was.clone().into(),
        })
    }
}

/// The values that a request needs to undo a change. If the layout no longer
/// has the values in `was`, the answer to the request is a conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoValues {
    /// The values that the layout must still have.
    pub was: Value,
    /// The values that the layout gets back.
    pub now: Value,
}

/// A change that the home program's files do not have yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingChange {
    /// The ID of the request that made the change.
    pub request: PermanentId,
    /// The place of the change in its request. The first change has the number
    /// 0.
    pub position: u32,
    /// The change itself.
    pub change: SavedChange,
}

/// Whether a request was saved before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestState {
    /// No saved request has this ID.
    New,
    /// The same sender sent the same request before.
    Repeat,
    /// A request with this ID came from another sender or had other contents.
    IdTaken,
}

/// The reason that a request was not saved.
#[derive(Debug)]
#[non_exhaustive]
pub enum SaveError {
    /// The same request was saved before.
    AlreadySaved,
    /// A different request with this ID was saved before.
    IdTaken,
    /// SQLite could not save the request.
    Database(rusqlite::Error),
}

impl From<rusqlite::Error> for SaveError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadySaved => write!(f, "the request was saved before"),
            Self::IdTaken => write!(f, "a different request has this ID"),
            Self::Database(error) => write!(f, "SQLite cannot save the request: {error}"),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AlreadySaved | Self::IdTaken => None,
            Self::Database(error) => Some(error),
        }
    }
}
