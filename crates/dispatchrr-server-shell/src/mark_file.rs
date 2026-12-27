//! Reads and writes the small files that running programs leave for each other
//! on a network share.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::thread;
use std::time::Duration;

#[cfg(target_os = "linux")]
use rustix::fs::{Advice, fadvise};

pub(crate) fn read_latest(file: &Path) -> io::Result<Vec<u8>> {
    let mut opened = File::open(file)?;
    #[cfg(target_os = "linux")]
    drop_cached_copy(&opened)?;
    let mut contents = Vec::new();
    opened.read_to_end(&mut contents)?;
    Ok(contents)
}

// A program on the file server itself can also change the file. A Linux
// computer that uses the share does not find out about that change. Without
// this call, Linux keeps returning the cached copy.
//
// TODO: Find out if Windows and Macs need a call like this one too. Without
// that call, two programs could use the same data folder or change the same
// layout.
#[cfg(target_os = "linux")]
fn drop_cached_copy(file: &File) -> io::Result<()> {
    Ok(fadvise(file, 0, None, Advice::DontNeed)?)
}

// Dispatch-R saves most files under a temporary name and then renames them.
// This function writes into the same file. If the file were renamed, a Linux
// computer could keep reading its cached copy of the earlier file. The new
// contents should have the length of the old contents. If a program reads the
// file at that moment, it finds either the old contents or the new contents.
pub(crate) fn write_in_place(file: &Path, contents: &[u8]) -> io::Result<()> {
    let mut opened = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(file)?;
    opened.write_all(contents)?;
    opened.set_len(contents.len().try_into().map_err(io::Error::other)?)?;
    opened.sync_all()
}

#[expect(
    clippy::disallowed_methods,
    reason = "a network share does not always report a change to a file"
)]
pub(crate) fn wait(time: Duration) {
    thread::sleep(time);
}
