//! Keeps the list of the changes that a repair of the database could not save.
//! The list is in a file beside the database. If Dispatch-R stops before a
//! screen has shown the list, the list is still there after the next start.
//!
//! TODO: show the list on the first screen that somebody opens. If the database
//! could not be repaired, show the time of the copy too. Then remove the
//! changes that the screen has shown. If a lost value is a track warrant, the
//! screen asks the dispatcher to issue the warrant again. If the copy came from
//! the backups and the database could not be repaired, the screen asks the
//! dispatcher to issue again every track warrant that is newer than the copy.
//! Keep a change with a warrant in the list until the dispatcher has seen it.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use dispatchrr_layout_data::LostValue;
use serde::{Deserialize, Serialize};
use time::UtcDateTime;

use crate::data_folder::replace_file;
use crate::database_restore::RestoredCopy;
use crate::layout_access::{make_folders, move_and_flush};

// If a repair fails after it has written the list, the next try finds the same
// damage. The set stores each value once.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct LostChanges {
    values: BTreeSet<LostValue>,
    copies: BTreeSet<GoodCopy>,
}

// This copy replaced the database at the time `used_at`. Every change between
// `saved_at` and `used_at` is lost.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct GoodCopy {
    saved_at: Option<UtcDateTime>,
    used_at: UtcDateTime,
    is_from_backups: bool,
}

/// Adds the changes that are not in `restored` to the list in `file`. If the
/// list cannot be read, this function moves it to `backup_folder` and starts a
/// new list.
pub(crate) fn add_lost_changes(
    file: &Path,
    restored: &RestoredCopy,
    backup_folder: &Path,
) -> io::Result<()> {
    if restored.lost.as_ref().is_some_and(Vec::is_empty) {
        return Ok(());
    }

    let mut list = match read(file) {
        Ok(list) => list,
        Err(error) if error.kind() == ErrorKind::NotFound => LostChanges::default(),
        Err(error) => {
            let moved = backup_folder.join("lost-changes.json");
            make_folders(&[PathBuf::from(backup_folder)])?;
            move_and_flush(file, &moved)?;
            tracing::warn!(
                "The list of lost changes cannot be read, and is now in {}: {error}",
                moved.display()
            );
            LostChanges::default()
        }
    };

    if let Some(lost) = &restored.lost {
        list.values.extend(lost.iter().cloned());
    } else {
        // The same copy can be used twice. The new entry then covers the time
        // of the old entry too.
        list.copies
            .retain(|copy| copy.saved_at != restored.saved_at);
        list.copies.insert(GoodCopy {
            saved_at: restored.saved_at,
            used_at: UtcDateTime::now(),
            is_from_backups: restored.is_from_backups,
        });
    }

    replace_file(file, &serde_json::to_vec(&list)?)
}

fn read(file: &Path) -> io::Result<LostChanges> {
    Ok(serde_json::from_slice(&fs::read(file)?)?)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use dispatchrr_layout_data::LostValue;
    use serde_json::{Value, json};
    use time::macros::utc_datetime;

    use super::add_lost_changes;
    use crate::database_restore::RestoredCopy;

    fn restored(lost: Option<Vec<&str>>) -> RestoredCopy {
        let lost_value = |name: &str| LostValue {
            saved_at: Some(utc_datetime!(1970-01-02 0:00)),
            record: "3lzy4tq2wsk2b".to_owned(),
            name: name.to_owned(),
        };
        RestoredCopy {
            saved_at: Some(utc_datetime!(1970-01-01 1:00)),
            save_mark: None,
            is_from_backups: true,
            lost: lost.map(|names| names.into_iter().map(lost_value).collect()),
        }
    }

    #[test]
    fn the_list_keeps_each_lost_change_once() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("lost-changes.json");
        let add = |lost| add_lost_changes(&file, &restored(lost), folder.path()).unwrap();

        add(Some(vec![]));
        assert!(!file.exists());

        for lost in [Some(vec!["color"]), Some(vec!["color", "note"]), None, None] {
            add(lost);
        }

        let mut list: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let used_at = list["copies"][0]["used_at"].take();
        assert!(used_at.as_str().unwrap() > "2026", "{used_at}");
        let time = "1970-01-02 00:00:00.0";
        let value = |name| json!({"record": "3lzy4tq2wsk2b", "name": name, "saved_at": time});
        let expected = json!({
            "values": [value("color"), value("note")],
            "copies": [{"saved_at": "1970-01-01 01:00:00.0", "used_at": null, "is_from_backups": true}],
        });
        assert_eq!(list, expected);
    }

    #[test]
    fn a_list_that_cannot_be_read_goes_to_the_backup_folder() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("lost-changes.json");
        let backup = folder.path().join("backup");
        fs::write(&file, "damaged").unwrap();

        add_lost_changes(&file, &restored(None), &backup).unwrap();

        let list: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(list["copies"].as_array().unwrap().len(), 1);
        let damaged = fs::read_to_string(backup.join("lost-changes.json"));
        assert_eq!(damaged.unwrap(), "damaged");
    }
}
