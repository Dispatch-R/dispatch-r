//! Tests for comparing a database with the copy in the layout's folder. The
//! rules are in section 8 of the record. The 10 minutes are in the same
//! section.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use dispatchrr_layout_data::{CopyState, LayoutDatabase, OpenError, SaveMark};
use tempfile::{TempDir, tempdir};
use time::Duration;
use time::macros::utc_datetime;

use crate::made_up_request::{FIRST, LAYOUT, SECOND, TestResult, after_join, database, move_car};

const THIRD: &str = "3mbq2x5kz7c2c";
const FOURTH: &str = "3mbq2x5kz7c2d";

struct Install {
    folder: TempDir,
    database: LayoutDatabase,
}

impl Install {
    /// The first request is already in the database.
    fn new() -> Result<Self, Box<dyn Error>> {
        let folder = tempdir()?;
        let database = database(&folder)?;
        let mut install = Self { folder, database };
        install.save(FIRST, 1, 0)?;
        Ok(install)
    }

    fn save(&mut self, id: &str, mark: u8, minutes_later: i64) -> TestResult {
        let mut request = move_car(id, "yard", mark)?;
        request.saved_at += Duration::minutes(minutes_later);
        self.database.save(&request)?;
        Ok(())
    }

    fn copy(&mut self) -> Result<PathBuf, Box<dyn Error>> {
        let copy = self.folder.path().join("copy.sqlite3");
        self.database.copy_into(&copy, 0)?;
        Ok(copy)
    }

    /// Another install opens a copy of the database and saves a request.
    fn copy_with_another_save(&mut self, id: &str, mark: u8) -> Result<PathBuf, Box<dyn Error>> {
        let copy = self.copy()?;
        let mut other = LayoutDatabase::open(&copy, LAYOUT.parse()?)?;
        other.save(&move_car(id, "shop", mark)?)?;
        other.close()?;
        Ok(copy)
    }

    fn compare(&self, copy: &Path, mark: u8) -> Result<CopyState, OpenError> {
        self.compare_after(copy, mark, 0)
    }

    /// The install lost touch with the folder `minutes` after the first save.
    fn compare_after(&self, copy: &Path, mark: u8, minutes: i64) -> Result<CopyState, OpenError> {
        let lost_touch_at = utc_datetime!(2026-12-24 18:30) + Duration::minutes(minutes);
        self.database
            .compare(copy, SaveMark([mark; 16]), lost_touch_at)
    }
}

#[test]
fn a_copy_with_the_same_or_fewer_changes_has_nothing_new() -> TestResult {
    let mut install = Install::new()?;
    let copy = install.copy()?;
    assert_eq!(install.compare(&copy, 1)?, CopyState::NothingNew);

    install.save(SECOND, 2, 60)?;
    assert_eq!(install.compare(&copy, 1)?, CopyState::NothingNew);
    Ok(())
}

#[test]
fn changes_from_another_install_are_new() -> TestResult {
    let mut install = Install::new()?;
    let copy = install.copy_with_another_save(SECOND, 2)?;
    assert_eq!(install.compare(&copy, 1)?, CopyState::OnlyCopyChanged);

    install.save(THIRD, 3, 60)?;
    assert_eq!(install.compare(&copy, 1)?, CopyState::BothChanged);
    Ok(())
}

// Someone put the folder from minute 0 back hours after the last change.
#[test]
fn an_older_version_of_the_folder_lacks_the_mark() -> TestResult {
    let mut install = Install::new()?;
    let old_copy = install.copy()?;
    install.save(SECOND, 2, 60)?;
    install.save(THIRD, 3, 65)?;
    let after = |minutes| install.compare_after(&old_copy, 3, minutes);
    assert_eq!(after(70)?, CopyState::NothingNew);
    assert_eq!(after(71)?, CopyState::MarkMissing);
    assert_eq!(after(300)?, CopyState::MarkMissing);
    Ok(())
}

#[test]
fn an_older_version_that_another_install_changed_lacks_the_mark() -> TestResult {
    let mut install = Install::new()?;
    let old_copy = install.copy_with_another_save(FOURTH, 4)?;
    install.save(SECOND, 2, 1)?;
    assert_eq!(install.compare(&old_copy, 2)?, CopyState::MarkMissing);
    Ok(())
}

// The last copy had the changes up to mark 3. The file server lost its power
// and brought an older copy back. The change with mark 4 was never in the
// folder. That change came from another install, so it has an older time.
#[test]
fn a_copy_that_lost_the_last_ten_minutes_has_nothing_new() -> TestResult {
    let mut install = Install::new()?;
    let old_copy = install.copy()?;
    install.save(SECOND, 2, 60)?;
    install.save(THIRD, 3, 70)?;
    install.save(FOURTH, 4, 20)?;
    assert_eq!(
        install.compare_after(&old_copy, 3, 70)?,
        CopyState::NothingNew
    );
    Ok(())
}

#[test]
fn a_mark_that_the_database_does_not_have_is_missing() -> TestResult {
    let mut install = Install::new()?;
    let copy = install.copy()?;
    assert_eq!(install.compare(&copy, 9)?, CopyState::MarkMissing);
    Ok(())
}

#[test]
fn the_same_copy_can_be_compared_and_then_joined() -> TestResult {
    let mut install = Install::new()?;
    let copy = install.copy_with_another_save(SECOND, 2)?;
    assert_eq!(install.compare(&copy, 1)?, CopyState::OnlyCopyChanged);
    install.database.join(&copy, &after_join(1)?)?;
    assert_eq!(install.compare(&copy, 1)?, CopyState::NothingNew);
    Ok(())
}

#[test]
fn a_file_that_is_not_a_copy_is_an_error() -> TestResult {
    let install = Install::new()?;
    let file = install.folder.path().join("copy.sqlite3");
    fs::write(&file, "not a database")?;
    let answer = install.compare(&file, 1);
    assert!(matches!(answer, Err(OpenError::Damaged(_))), "{answer:?}");
    Ok(())
}
