//! Describes whether Dispatch-R can copy the layout's changes into the layout's
//! folder. The server sends this description to the web page. On the screen,
//! such a copy is called a backup. See section 7 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.

use serde::{Deserialize, Serialize};

/// The server sends this answer when the page asks about the backups.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupState {
    /// If this is false, the server has not finished a try since it started.
    /// Nobody can tell then whether the last change has a backup.
    pub was_tried: bool,
    /// If the last try worked, there is no failure.
    pub failure: Option<BackupFailure>,
}

/// Describes backups that fail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupFailure {
    /// The reason that the last try failed.
    pub reason: BackupProblem,
    /// How many tries in a row have failed.
    pub failed_tries: u32,
    /// Every change from before this time has a backup. The number counts the
    /// milliseconds since the start of 1970. If the server finds no backup, the
    /// value is `None`.
    pub last_backup: Option<i64>,
    /// If this is false, a change may be lost. The database can be damaged, its
    /// disk can be full, or Dispatch-R could not check it since it started.
    pub are_changes_saved: bool,
}

/// The reason that a backup failed. Each reason needs a different repair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupProblem {
    /// The disk that has the layout's folder is full.
    FolderDiskFull,
    /// The layout's folder cannot be opened. Its drive may not be connected.
    FolderNotFound,
    /// Dispatch-R is not allowed to write in the layout's folder.
    NoPermission,
    /// The disk of the computer that runs Dispatch-R is full.
    OwnDiskFull,
    /// The database on the computer that runs Dispatch-R is damaged.
    DamagedData,
    /// The backup failed for another reason, which is in the log.
    Other,
}
