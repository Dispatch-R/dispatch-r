//! Replaces a file in the data folder in one step.
//!
//! The data folder can be on a network share. Some shares do not let a program
//! flush a folder. The crate `atomic-write-file`
//! (<https://crates.io/crates/atomic-write-file>) returns an error on such a
//! share after it has replaced the file. This module skips that error.
//!
//! TODO: use this function to save the sign-ins too. If the share cannot flush
//! a folder, a person who adds a sign-in gets an error, although Dispatch-R has
//! saved the sign-in.

use std::io::{self, Write as _};
use std::path::Path;

use tempfile::NamedTempFile;

use crate::file_changes::before_change;
use crate::layout_access::flush_folder_of;

/// Replaces the contents of a file. If the power fails, the file has the old or
/// the new contents. Never call this function for a file in a layout's folder,
/// because another program may have changed that file.
pub(crate) fn replace_file(file: &Path, contents: &[u8]) -> io::Result<()> {
    before_change()?;
    let mut new_file = NamedTempFile::new_in(file.parent().unwrap_or(file))?;
    new_file.write_all(contents)?;
    new_file.as_file().sync_all()?;
    new_file.persist(file)?;
    flush_folder_of(file)
}
