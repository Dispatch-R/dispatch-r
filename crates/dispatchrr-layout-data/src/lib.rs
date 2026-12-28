//! This crate keeps the data of one layout in an [SQLite](https://sqlite.org/)
//! database. The database is in the data folder of Dispatch-R. See section 7 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the contents of
//! the database.

// The workspace sets this too. If this crate's Cargo.toml stops using the
// workspace lints, this line still applies.
#![forbid(unsafe_code)]

mod layout_database;
mod open_error;
mod saved_request;

pub use layout_database::{Clash, CopyError, CopyState, LayoutDatabase, LostValue};
pub use open_error::OpenError;
pub use saved_request::{
    RequestSender, RequestState, SaveError, SaveMark, SavedChange, SavedRequest, UndoValues,
    WaitingChange,
};
