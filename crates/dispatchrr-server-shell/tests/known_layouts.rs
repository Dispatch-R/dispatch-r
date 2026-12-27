//! See sections 7 and 8 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules that
//! these tests check.

use std::error::Error;
use std::fs;
use std::path::Path;

use dispatchrr_layout_data::SaveMark;
use dispatchrr_server_shell::known_layouts::KnownLayout;
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn Error>>;

const LAYOUT_ID: &str = "3lzy4tq2wsk2b";
const OTHER_LAYOUT_ID: &str = "3m2vhd6pcfs2e";

#[test]
fn an_install_without_layouts_has_no_notes() -> TestResult {
    let data_folder = tempdir()?;
    assert_eq!(KnownLayout::all(data_folder.path())?, []);
    Ok(())
}

#[test]
fn the_next_start_finds_the_layout_and_its_database() -> TestResult {
    let data_folder = tempdir()?;
    let added = KnownLayout::open_at(
        data_folder.path(),
        LAYOUT_ID.parse()?,
        Path::new("/trains/club"),
    )?;
    let found = KnownLayout::all(data_folder.path())?;
    let opened_again = KnownLayout::open_at(
        data_folder.path(),
        LAYOUT_ID.parse()?,
        Path::new("/trains/club"),
    )?;
    assert_eq!(opened_again, added);
    assert_eq!(found, [added]);

    let layout = &found[0];
    let database = format!("layouts/{LAYOUT_ID}/layout.sqlite3");
    assert_eq!(layout.id(), LAYOUT_ID.parse()?);
    assert_eq!(layout.database_file(), data_folder.path().join(database));
    assert!(layout.was_at(Path::new("/trains/club")));
    assert_eq!(layout.mark_of_last_copy(), None);
    Ok(())
}

#[test]
fn a_folder_at_a_new_path_is_not_taken_for_the_old_one() -> TestResult {
    let data_folder = tempdir()?;
    let layout = KnownLayout::open_at(
        data_folder.path(),
        LAYOUT_ID.parse()?,
        Path::new("/trains/club"),
    )?;
    assert!(!layout.was_at(Path::new("/trains/copy of club")));
    assert!(!layout.was_at(Path::new("/trains")));
    Ok(())
}

#[test]
fn the_note_keeps_each_path_and_the_newest_save_mark() -> TestResult {
    let data_folder = tempdir()?;
    let (old, new) = (Path::new("/trains/club"), Path::new("/usb/club"));
    let mut layout = KnownLayout::open_at(data_folder.path(), LAYOUT_ID.parse()?, old)?;
    layout.set_mark_of_last_copy(SaveMark([1; 16]))?;
    let mut layout = KnownLayout::open_at(data_folder.path(), LAYOUT_ID.parse()?, new)?;
    layout.set_mark_of_last_copy(SaveMark([2; 16]))?;

    let found = KnownLayout::all(data_folder.path())?;
    assert_eq!(found, [layout]);
    assert!(found[0].was_at(old));
    assert!(found[0].was_at(new));
    assert_eq!(found[0].mark_of_last_copy(), Some(SaveMark([2; 16])));
    Ok(())
}

#[test]
fn a_second_try_to_add_a_layout_keeps_the_note() -> TestResult {
    let data_folder = tempdir()?;
    let (old, new) = (Path::new("/trains/club"), Path::new("/usb/club"));
    let mut first = KnownLayout::open_at(data_folder.path(), LAYOUT_ID.parse()?, old)?;
    first.set_mark_of_last_copy(SaveMark([1; 16]))?;

    let second = KnownLayout::open_at(data_folder.path(), LAYOUT_ID.parse()?, new)?;
    assert!(second.was_at(old));
    assert!(second.was_at(new));
    assert_eq!(second.mark_of_last_copy(), Some(SaveMark([1; 16])));
    assert_eq!(KnownLayout::all(data_folder.path())?, [second]);
    Ok(())
}

#[test]
fn two_layouts_have_a_note_each() -> TestResult {
    let data_folder = tempdir()?;
    let (club, home) = (Path::new("/trains/club"), Path::new("/trains/home"));
    KnownLayout::open_at(data_folder.path(), LAYOUT_ID.parse()?, club)?;
    KnownLayout::open_at(data_folder.path(), OTHER_LAYOUT_ID.parse()?, home)?;

    let found = KnownLayout::all(data_folder.path())?;
    let at_home: Vec<_> = found
        .iter()
        .filter(|layout| layout.was_at(home))
        .map(KnownLayout::id)
        .collect();
    assert_eq!(found.len(), 2);
    assert_eq!(at_home, [OTHER_LAYOUT_ID.parse()?]);
    Ok(())
}

#[test]
fn a_path_belongs_to_the_layout_that_was_opened_there_last() -> TestResult {
    let data_folder = tempdir()?;
    let (mounted, usb) = (Path::new("/layout"), Path::new("/usb/club"));
    KnownLayout::open_at(data_folder.path(), LAYOUT_ID.parse()?, mounted)?;
    KnownLayout::open_at(data_folder.path(), LAYOUT_ID.parse()?, usb)?;
    KnownLayout::open_at(data_folder.path(), OTHER_LAYOUT_ID.parse()?, mounted)?;

    for layout in KnownLayout::all(data_folder.path())? {
        let is_other = layout.id() == OTHER_LAYOUT_ID.parse()?;
        assert_eq!(layout.was_at(mounted), is_other);
        assert_eq!(layout.was_at(usb), !is_other);
    }

    Ok(())
}

#[test]
fn a_database_without_a_note_is_an_error() -> TestResult {
    let data_folder = tempdir()?;
    let folder = data_folder.path().join("layouts").join(LAYOUT_ID);
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("layout.sqlite3"), "")?;
    assert!(KnownLayout::all(data_folder.path()).is_err());
    Ok(())
}

#[test]
fn a_folder_without_a_note_is_skipped() -> TestResult {
    let data_folder = tempdir()?;
    let layouts = data_folder.path().join("layouts");
    fs::create_dir_all(layouts.join(LAYOUT_ID))?;
    fs::create_dir(layouts.join("not an ID"))?;
    fs::write(layouts.join("not an ID/folder.json"), "{")?;
    assert_eq!(KnownLayout::all(data_folder.path())?, []);
    Ok(())
}

#[test]
fn a_damaged_note_is_an_error_with_the_path_of_the_note() -> TestResult {
    let data_folder = tempdir()?;
    KnownLayout::open_at(
        data_folder.path(),
        LAYOUT_ID.parse()?,
        Path::new("/trains/club"),
    )?;
    let note = data_folder
        .path()
        .join("layouts")
        .join(LAYOUT_ID)
        .join("folder.json");
    fs::write(&note, "{")?;
    let error = KnownLayout::all(data_folder.path())
        .err()
        .ok_or("the note was read")?;
    let path = note.display().to_string();
    assert!(error.to_string().contains(&path), "{error}");
    Ok(())
}

#[test]
fn a_note_or_a_folder_that_cannot_be_read_is_an_error() -> TestResult {
    let data_folder = tempdir()?;
    let layouts = data_folder.path().join("layouts");
    fs::write(&layouts, "a file in the place of the folder")?;
    assert!(KnownLayout::all(data_folder.path()).is_err());

    fs::remove_file(&layouts)?;
    // A folder in the place of the note cannot be read as a file.
    fs::create_dir_all(layouts.join(LAYOUT_ID).join("folder.json"))?;
    assert!(KnownLayout::all(data_folder.path()).is_err());
    Ok(())
}

#[test]
fn a_note_that_cannot_be_written_is_an_error_and_changes_nothing() -> TestResult {
    let data_folder = tempdir()?;
    let club = Path::new("/trains/club");
    let mut layout = KnownLayout::open_at(data_folder.path(), LAYOUT_ID.parse()?, club)?;
    fs::remove_dir_all(data_folder.path().join("layouts"))?;

    assert!(layout.set_mark_of_last_copy(SaveMark([1; 16])).is_err());
    assert_eq!(layout.mark_of_last_copy(), None);
    assert!(!layout.was_at(Path::new("/usb/club")));
    Ok(())
}
