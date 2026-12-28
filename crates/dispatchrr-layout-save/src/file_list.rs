//! The list of files that one save writes for the home program. The home
//! program is another program that uses the files in the layout's folder. See
//! section 2 of `docs/architecture/0007-saving-changes-to-a-layout.md` for the
//! rules.

use std::path::PathBuf;

use dispatchrr_core::PermanentId;

use crate::{FailureReason, FileFingerprint, LeftBehind};

/// The list of all files that one save changes. The caller stores the list on
/// the disk before the save changes the first file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileList {
    /// The ID of the save. Every temporary name of the save has this ID in it.
    pub id: PermanentId,
    /// The save copies each old file into this folder. No other save uses the
    /// folder.
    pub backup_folder: PathBuf,
    /// The save changes the files in this order.
    pub files: Vec<ListedFile>,
}

/// One file that a save creates, replaces, or removes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedFile {
    /// The path from the layout's folder to the file.
    pub path: PathBuf,
    /// The fingerprint that the file had when Dispatch-R read it. If the save
    /// creates the file, there is no fingerprint.
    pub old: Option<FileFingerprint>,
    /// The new contents. If the save removes the file, there are none.
    pub new: Option<Vec<u8>>,
}

/// What a save did with the files on its list.
#[must_use]
#[derive(Debug)]
pub struct ListOutcome<E> {
    /// If every file on the list has its new contents, the result is `Ok`.
    pub result: Result<(), FailureReason<E>>,
    /// The temporary files that could not be renamed or removed.
    pub left_behind: LeftBehind<E>,
    /// The temporary names of new files with other contents than the list has.
    /// Such a file may be half written, or another program may have changed it.
    /// It can also be the old file after a swap.
    pub incomplete: Vec<PathBuf>,
    /// The problems of the clean-up after a failure. Show them to the person. A
    /// file of the home program may still have only its temporary name.
    pub not_cleaned_up: Vec<FailureReason<E>>,
}
