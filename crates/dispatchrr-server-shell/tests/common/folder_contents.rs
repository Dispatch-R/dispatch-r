//! Lists a folder, so that a test can find out if anything in it changed. The
//! tests of `layout_saver` and of the server program load this file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

/// Lists every file in the folder with its contents. The list also names every
/// folder. A test can then find a new folder that is empty.
pub fn contents(folder: &Path) -> io::Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut found = BTreeMap::from([(folder.to_owned(), vec![])]);

    for entry in fs::read_dir(folder)? {
        let path = entry?.path();

        if path.is_dir() {
            found.extend(contents(&path)?);
        } else {
            let bytes = fs::read(&path)?;
            found.insert(path, bytes);
        }
    }

    Ok(found)
}
