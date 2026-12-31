//! This crate has the parts of the Dispatch-R server that open files, send web
//! pages, and handle sign-ins. [`last_good_copy`] keeps the records from the
//! last read that worked. [`layout_access`] opens the files in a layout's
//! folders and refuses any file outside them. It writes only in the layout's
//! `dispatch-r` folder. [`layout_files`] reads and writes a layout's files
//! during a save. [`network_share`] finds out if a path leads to another
//! computer. [`data_folder`] warns about a data folder on another computer.
//! [`running_mark`] keeps two running programs out of the same data folder.
//! [`in_use_mark`] keeps two installs from changing the same layout.
//! [`database_copy`] writes a copy of the layout's database into the layout's
//! folder. [`database_copier`] makes such a copy after each change. If these
//! copies fail, the web page finds the reason in [`backup_report`].
//! [`database_restore`] replaces a damaged database with the newest good copy.
//! [`known_layouts`] finds the database that belongs to a layout's folder.
//! [`open_layout`] opens the layout's database and compares it with the copy in
//! the layout's folder. [`layout_saver`] has a thread that opens that database
//! and copies its changes into the layout's folder. [`shared_database`] gives
//! the open database to the rest of the server. [`backups`] names the folders
//! of the backups and chooses which old versions to delete.
//!
//! [`prepared_answer`] sends the browser an answer that a module prepared.
//! [`request_address`] takes a request as JSON and sends back the answer.
//! [`web_page`] finds the file that a browser asks for. [`web_server`] sends
//! Dispatch-R's web pages to browsers. [`entry_point`] refuses requests that
//! come from outside the local network. [`install_settings`] reads the server's
//! port, its addresses, and the path of the layout's folder.
//!
//! [`sign_ins`] keeps the names and permissions of the people and computers
//! that may use Dispatch-R. [`password`] checks passwords.

// The workspace sets this too. Repeating it here keeps the rule if this crate's
// Cargo.toml stops using the workspace lints.
#![forbid(unsafe_code)]

pub mod backup_report;
pub mod backups;
pub mod data_folder;
pub mod database_copier;
pub mod database_copy;
pub mod database_restore;
pub mod entry_point;
mod file_changes;
pub mod in_use_mark;
pub mod install_settings;
pub mod known_layouts;
pub mod last_good_copy;
pub mod layout_access;
pub mod layout_files;
pub mod layout_saver;
mod lost_changes;
mod mark_file;
pub mod network_share;
pub mod open_layout;
pub mod password;
pub mod prepared_answer;
pub mod request_address;
pub mod running_mark;
pub mod shared_database;
pub mod sign_ins;
pub mod web_page;
pub mod web_server;
