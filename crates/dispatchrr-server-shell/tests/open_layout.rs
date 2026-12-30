//! These tests open made-up layouts at the start of Dispatch-R. See sections 7
//! and 8 of `docs/architecture/0007-saving-changes-to-a-layout.md` for the
//! rules that they check.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use dispatchrr_core::RequestStamp;
use dispatchrr_layout_data::{LayoutDatabase, RequestSender, RequestState, SaveMark, SavedRequest};
use dispatchrr_server_shell::database_copier::Problem;
use dispatchrr_server_shell::known_layouts::KnownLayout;
use dispatchrr_server_shell::layout_access::LayoutAccess;
use dispatchrr_server_shell::open_layout::{DatabaseFolders, LayoutState, OpenLayout, open_layout};
use serde_json::json;
use tempfile::{TempDir, tempdir};
use time::Duration;
use time::macros::utc_datetime;

type TestResult = Result<(), Problem>;

const LAYOUT: &str = "3lzy4tq2wsk2b";
const OTHER_LAYOUT: &str = "3lzy4tq2wsk2z";
const FIRST: &str = "3mbq2x5kz7c2a";
const SECOND: &str = "3mbq2x5kz7c2b";
const THIRD: &str = "3mbq2x5kz7c2c";

/// `Club.jmri` is the layout's folder, and `data` is Dispatch-R's data folder.
/// The folder `other` belongs to a second install.
struct Computer {
    folder: TempDir,
}

impl Computer {
    fn new() -> Result<Self, Problem> {
        let folder = tempdir()?;

        for name in ["data", "other", "Club.jmri"] {
            fs::create_dir(folder.path().join(name))?;
        }

        Ok(Self { folder })
    }

    /// The database and the copy have the same saves. The note has no save
    /// mark.
    fn with_saves(ids: &[&str]) -> Result<Self, Problem> {
        let computer = Self::new()?;
        let file = computer.known()?.database_file();
        let mut database = LayoutDatabase::create(&file, LAYOUT.parse()?)?;

        for id in ids {
            save(&mut database, id, 1, 0)?;
        }

        fs::create_dir(computer.path("Club.jmri/dispatch-r"))?;
        database.copy_into(&computer.copy(1), 0)?;
        database.close()?;
        Ok(computer)
    }

    fn with_layout() -> Result<Self, Problem> {
        let computer = Self::with_saves(&[FIRST])?;
        let mut known = computer.known()?;
        known.set_mark_of_last_copy(SaveMark([1; 16]))?;
        known.set_last_contact(utc_datetime!(2026-12-24 18:00))?;
        Ok(computer)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn copy(&self, number: u32) -> PathBuf {
        self.path(&format!("Club.jmri/dispatch-r/layout-{number}.sqlite3"))
    }

    fn known(&self) -> Result<KnownLayout, Problem> {
        let location = self.path("Club.jmri");
        let known = KnownLayout::open_at(&self.path("data"), LAYOUT.parse()?, &location)?;
        Ok(known)
    }

    fn save_here(&self, id: &str, mark: u8, minutes: i64) -> TestResult {
        let file = self.known()?.database_file();
        let mut database = LayoutDatabase::open(&file, LAYOUT.parse()?)?;
        save(&mut database, id, mark, minutes)?;
        database.close()?;
        Ok(())
    }

    /// The second install starts with copy 1, saves a request, and writes copy
    /// 2 into the layout's folder.
    fn save_on_other_install(&self, id: &str, mark: u8) -> TestResult {
        let file = self.path("other/layout.sqlite3");
        fs::copy(self.copy(1), &file)?;
        let mut database = LayoutDatabase::open(&file, LAYOUT.parse()?)?;
        save(&mut database, id, mark, 1)?;
        database.copy_into(&self.copy(2), 1)?;
        database.close()?;
        Ok(())
    }

    fn write_copy_of_other_layout(&self) -> TestResult {
        let file = self.path("other/layout.sqlite3");
        let mut database = LayoutDatabase::create(&file, OTHER_LAYOUT.parse()?)?;
        save(&mut database, SECOND, 2, 0)?;
        fs::create_dir_all(self.path("Club.jmri/dispatch-r"))?;
        database.copy_into(&self.copy(2), 1)?;
        database.close()?;
        Ok(())
    }

    fn damage_database(&self) -> TestResult {
        fs::write(self.known()?.database_file(), "not a database")?;
        Ok(())
    }

    /// The program finds the damage only if it reads the whole database.
    fn damage_half_of_the_database(&self) -> TestResult {
        let file = self.known()?.database_file();
        let mut database = LayoutDatabase::open(&file, LAYOUT.parse()?)?;

        for mark in 2..=200 {
            let first = char::from(b'a' + mark / 16);
            let second = char::from(b'a' + mark % 16);
            save(
                &mut database,
                &format!("3mbq2x5kz7d{first}{second}"),
                mark,
                5,
            )?;
        }

        database.close()?;
        let mut contents = fs::read(&file)?;
        let half = contents.len() / 2;
        contents.iter_mut().skip(half).for_each(|byte| *byte = 0);
        fs::write(&file, contents)?;
        LayoutDatabase::open(&file, LAYOUT.parse()?)?.close()?;
        Ok(())
    }

    fn folders(&self) -> DatabaseFolders {
        DatabaseFolders {
            data_folder: self.path("data"),
            access: LayoutAccess::new(self.path("Club.jmri"), vec![]),
        }
    }

    fn open(&self) -> Result<LayoutState, Problem> {
        let access = LayoutAccess::new(self.path("Club.jmri"), vec![]);
        let state = open_layout(&self.path("data"), &access, &self.path("data/old"))?;
        let temporary_file = format!("data/layouts/{LAYOUT}/layout.sqlite3.compared");
        assert!(!self.path(&temporary_file).exists());
        Ok(state)
    }

    fn opened(&self) -> Result<Box<OpenLayout>, Problem> {
        match self.open()? {
            LayoutState::Open(layout) => Ok(layout),
            state => Err(format!("{state:?}").into()),
        }
    }
}

fn save(database: &mut LayoutDatabase, id: &str, mark: u8, minutes: i64) -> TestResult {
    database.save(&SavedRequest {
        stamp: RequestStamp::of(&json!({ "id": id }))?,
        sender: RequestSender::Person(id.parse()?),
        saved_at: utc_datetime!(2026-12-24 18:00) + Duration::minutes(minutes),
        save_mark: SaveMark([mark; 16]),
        changes: vec![],
        facts: BTreeMap::new(),
    })?;
    Ok(())
}

fn saved_requests(database: &LayoutDatabase) -> Result<Vec<&'static str>, Problem> {
    let mut saved = Vec::new();

    for id in [FIRST, SECOND, THIRD] {
        let stamp = RequestStamp::of(&json!({ "id": id }))?;
        let state = database.state_of(&stamp, RequestSender::Person(id.parse()?))?;

        if state == RequestState::Repeat {
            saved.push(id);
        }
    }

    Ok(saved)
}

// Dispatch-R keeps the version of its tables at byte 60. See
// https://sqlite.org/fileformat2.html#user_version_number.
fn write_newer_version(file: &Path) -> TestResult {
    let mut contents = fs::read(file)?;
    let version = contents.get_mut(60..64).ok_or("the file is too short")?;
    version.copy_from_slice(&1000_u32.to_be_bytes());
    fs::write(file, contents)?;
    Ok(())
}

#[test]
fn a_folder_that_nobody_set_up_stays_empty() -> TestResult {
    let computer = Computer::new()?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::NotSetUp), "{state:?}");
    assert_eq!(fs::read_dir(computer.path("Club.jmri"))?.count(), 0);
    assert_eq!(fs::read_dir(computer.path("data"))?.count(), 0);
    Ok(())
}

#[test]
fn a_new_folder_that_is_missing_is_reported_as_missing() -> TestResult {
    let computer = Computer::new()?;
    fs::remove_dir(computer.path("Club.jmri"))?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::NewFolderMissing), "{state:?}");
    Ok(())
}

// Dispatch-R stopped after it wrote the note.
#[test]
fn a_note_without_a_database_does_not_count() -> TestResult {
    let computer = Computer::new()?;
    computer.known()?;
    fs::write(computer.path("Club.jmri/cars.xml"), "")?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::NotSetUp), "{state:?}");
    assert!(!computer.folders().may_have_database());

    LayoutDatabase::create(&computer.known()?.database_file(), LAYOUT.parse()?)?.close()?;
    assert!(computer.folders().may_have_database());
    Ok(())
}

#[test]
fn a_copy_that_this_install_does_not_know_needs_an_answer() -> TestResult {
    let computer = Computer::with_layout()?;
    fs::remove_dir_all(computer.path("data/layouts"))?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::Unanswered), "{state:?}");
    assert!(!computer.path("data/layouts").exists());
    assert!(computer.folders().may_have_database());

    // The drive is not connected. The layout's folder is missing or empty.
    fs::rename(computer.path("Club.jmri"), computer.path("away"))?;
    assert!(computer.folders().may_have_database());
    fs::create_dir(computer.path("Club.jmri"))?;
    assert!(computer.folders().may_have_database());
    Ok(())
}

#[test]
fn a_database_with_more_changes_than_the_copy_is_opened() -> TestResult {
    let computer = Computer::with_layout()?;
    computer.save_here(SECOND, 2, 5)?;
    let layout = computer.opened()?;
    assert!(layout.is_compared && layout.restored.is_none());
    assert_eq!(saved_requests(&layout.database)?, [FIRST, SECOND]);
    assert!(!computer.path("data/old").exists());
    Ok(())
}

#[test]
fn changes_from_another_install_are_joined_after_a_backup() -> TestResult {
    let computer = Computer::with_layout()?;
    computer.save_here(SECOND, 2, 5)?;
    computer.save_on_other_install(THIRD, 3)?;
    let layout = computer.opened()?;
    assert_eq!(saved_requests(&layout.database)?, [FIRST, SECOND, THIRD]);
    drop(layout);

    for (name, saved) in [
        ("before-join.sqlite3", [FIRST, SECOND]),
        ("copy-before-join.sqlite3", [FIRST, THIRD]),
    ] {
        let file = computer.path("data/old").join(name);
        let backup = LayoutDatabase::open(&file, LAYOUT.parse()?)?;
        assert_eq!(saved_requests(&backup)?, saved);
    }

    assert!(computer.copy(2).exists());

    // The next start finds nothing new.
    fs::remove_dir_all(computer.path("data/old"))?;
    computer.opened()?;
    assert!(!computer.path("data/old").exists());
    Ok(())
}

// Dispatch-R joined copy 2 and then wrote copy 3. Three hours later, a person
// put back the folder that held copy 2.
#[test]
fn a_folder_from_before_a_join_needs_an_answer() -> TestResult {
    let computer = Computer::with_layout()?;
    computer.save_here(SECOND, 2, 5)?;
    computer.save_on_other_install(THIRD, 3)?;
    let mut layout = computer.opened()?;
    let mark = layout.database.save_mark()?.ok_or("no save mark")?;
    layout.known.set_mark_of_last_copy(mark)?;
    layout
        .known
        .set_last_contact(utc_datetime!(2026-12-24 21:00))?;
    drop(layout);
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::Unanswered), "{state:?}");
    Ok(())
}

// If each join saved a request, two installs would join each other's request at
// every start.
#[test]
fn changes_from_only_one_install_need_no_save_after_the_join() -> TestResult {
    let computer = Computer::with_layout()?;
    computer.save_on_other_install(SECOND, 2)?;
    let layout = computer.opened()?;
    assert_eq!(layout.database.save_mark()?, Some(SaveMark([2; 16])));
    Ok(())
}

// Dispatch-R wrote its last copy an hour after copy 1. Then a person put the
// folder with copy 1 back.
#[test]
fn an_older_version_of_the_folder_needs_an_answer() -> TestResult {
    let computer = Computer::with_layout()?;
    computer.save_here(SECOND, 2, 60)?;
    let mut known = computer.known()?;
    known.set_mark_of_last_copy(SaveMark([2; 16]))?;
    known.set_last_contact(utc_datetime!(2026-12-24 21:00))?;
    let copy = fs::read(computer.copy(1))?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::Unanswered), "{state:?}");
    assert_eq!(fs::read(computer.copy(1))?, copy);

    // The file server lost its power five minutes after the second save.
    known.set_last_contact(utc_datetime!(2026-12-24 19:05))?;
    computer.opened()?;
    Ok(())
}

#[test]
fn without_a_time_in_the_note_an_older_version_needs_an_answer() -> TestResult {
    let computer = Computer::with_saves(&[FIRST])?;
    computer.save_here(SECOND, 2, 1)?;
    computer.known()?.set_mark_of_last_copy(SaveMark([2; 16]))?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::Unanswered), "{state:?}");
    Ok(())
}

// Dispatch-R stopped after its first copy and before it changed the note.
#[test]
fn the_first_copy_needs_no_mark_in_the_note() -> TestResult {
    let computer = Computer::with_saves(&[FIRST])?;
    assert!(computer.opened()?.is_compared);
    Ok(())
}

#[test]
fn a_layout_without_changes_needs_no_answer() -> TestResult {
    let computer = Computer::with_saves(&[])?;
    assert!(computer.opened()?.is_compared);

    computer.damage_database()?;
    assert!(computer.opened()?.restored.is_some());
    Ok(())
}

#[test]
fn an_empty_database_beside_a_copy_with_changes_needs_an_answer() -> TestResult {
    let computer = Computer::with_saves(&[])?;
    computer.save_on_other_install(SECOND, 2)?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::Unanswered), "{state:?}");
    Ok(())
}

#[test]
fn a_database_that_another_program_uses_is_not_restored() -> TestResult {
    let computer = Computer::with_layout()?;
    let file = computer.known()?.database_file();
    let _other_program = LayoutDatabase::open(&file, LAYOUT.parse()?)?;
    let error = computer.open().unwrap_err();
    assert_eq!(error.to_string(), "another program uses the database");
    assert!(!computer.path("data/old").exists());
    Ok(())
}

#[test]
fn a_folder_without_a_copy_gets_a_new_one_only_if_it_is_the_layout() -> TestResult {
    let computer = Computer::with_layout()?;
    fs::remove_file(computer.copy(1))?;
    assert!(computer.opened()?.is_compared);

    // A share that is not connected can look like an empty folder.
    fs::remove_dir(computer.path("Club.jmri/dispatch-r"))?;
    assert!(!computer.opened()?.is_compared);

    fs::remove_dir(computer.path("Club.jmri"))?;
    assert!(!computer.opened()?.is_compared);
    Ok(())
}

#[test]
fn a_copy_that_cannot_be_read_is_not_replaced() -> TestResult {
    let computer = Computer::with_layout()?;
    fs::create_dir(computer.copy(2))?;
    assert!(!computer.opened()?.is_compared);

    computer.damage_database()?;
    let layout = computer.opened()?;
    assert!(layout.restored.is_some() && !layout.is_compared);
    drop(layout);

    computer.damage_database()?;
    fs::remove_file(computer.copy(1))?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::FolderMissing), "{state:?}");
    Ok(())
}

#[test]
fn damage_in_the_middle_of_the_database_is_found() -> TestResult {
    let computer = Computer::with_layout()?;
    computer.damage_half_of_the_database()?;
    let layout = computer.opened()?;
    assert!(layout.restored.is_some());
    assert_eq!(saved_requests(&layout.database)?, [FIRST]);
    assert!(computer.path("data/old/layout.sqlite3").exists());
    Ok(())
}

#[test]
fn a_damaged_copy_does_not_stop_a_good_database() -> TestResult {
    let computer = Computer::with_layout()?;
    fs::write(computer.copy(2), "not a database")?;
    assert!(computer.opened()?.is_compared);
    Ok(())
}

#[test]
fn a_copy_of_another_layout_needs_an_answer() -> TestResult {
    let computer = Computer::with_layout()?;
    computer.write_copy_of_other_layout()?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::Unanswered), "{state:?}");

    computer.damage_database()?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::Unanswered), "{state:?}");
    let database = fs::read(computer.known()?.database_file())?;
    assert_eq!(database, b"not a database");

    fs::remove_file(computer.copy(1))?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::Unanswered), "{state:?}");
    Ok(())
}

#[test]
fn a_damaged_or_missing_database_is_restored() -> TestResult {
    let computer = Computer::with_layout()?;
    computer.save_on_other_install(SECOND, 2)?;
    computer.damage_database()?;
    let layout = computer.opened()?;
    assert!(layout.is_compared);
    assert!(matches!(&layout.restored, Some(copy) if !copy.is_from_backups));
    assert_eq!(layout.known.mark_of_last_copy(), Some(SaveMark([2; 16])));
    assert_eq!(saved_requests(&layout.database)?, [FIRST, SECOND]);
    // Windows does not delete the database while the test has it open.
    drop(layout);

    fs::remove_file(computer.known()?.database_file())?;
    assert!(computer.opened()?.restored.is_some());
    Ok(())
}

// The third request is newer than the copy in the layout's folder.
#[test]
fn a_damaged_value_does_not_cost_the_changes_after_the_last_copy() -> TestResult {
    let computer = Computer::with_layout()?;
    computer.save_here(SECOND, 2, 5)?;
    computer.save_here(THIRD, 3, 6)?;
    let file = computer.known()?.database_file();
    let mut contents = fs::read(&file)?;
    let mark = contents.windows(16).position(|bytes| bytes == [1; 16]);
    contents[mark.ok_or("the save mark is missing")?] = 9;
    fs::write(&file, contents)?;

    let layout = computer.opened()?;

    assert_eq!(saved_requests(&layout.database)?, [FIRST, SECOND, THIRD]);
    assert_eq!(layout.restored.and_then(|copy| copy.lost), Some(vec![]));
    assert_eq!(layout.known.mark_of_last_copy(), Some(SaveMark([1; 16])));
    Ok(())
}

#[test]
fn without_a_good_copy_the_damaged_database_stays() -> TestResult {
    let computer = Computer::with_layout()?;
    computer.damage_database()?;
    fs::write(computer.copy(1), "not a database")?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::NoGoodCopy), "{state:?}");
    let database = fs::read(computer.known()?.database_file())?;
    assert_eq!(database, b"not a database");

    // A copy may be on the drive that is not connected.
    fs::remove_dir_all(computer.path("Club.jmri/dispatch-r"))?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::FolderMissing), "{state:?}");
    Ok(())
}

// A newer Dispatch-R gives its tables a higher version number.
#[test]
fn a_newer_database_or_copy_stops_every_change() -> TestResult {
    let computer = Computer::with_layout()?;
    write_newer_version(&computer.copy(1))?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::NewerProgram), "{state:?}");

    computer.damage_database()?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::NewerProgram), "{state:?}");

    let computer = Computer::with_layout()?;
    let file = computer.known()?.database_file();
    write_newer_version(&file)?;
    let state = computer.open()?;
    assert!(matches!(state, LayoutState::NewerProgram), "{state:?}");
    Ok(())
}
