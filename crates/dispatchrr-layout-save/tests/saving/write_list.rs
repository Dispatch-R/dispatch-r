//! Each test writes the files on the list of one save. The expected results
//! come from section 2 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use dispatchrr_core::{PermanentId, PermanentIdMaker};
use dispatchrr_layout_save::{
    FailureReason, FileFingerprint, FileList, ListOutcome, ListedFile, Outcome, write_list,
};

use crate::folder::{FAULTS, Fault, Folder, NAME, Write};
use crate::save::{ENGINES, TRAINS, WRITES};

type Written = ListOutcome<&'static str>;

const BACKUPS: &str = "extras/backups/first";
/// Each entry has a file's name, its old contents, and its new contents.
const FILES: [(&str, Option<&str>, Option<&str>); 3] = [
    (NAME, Some("old cars"), Some("new cars")),
    (TRAINS, None, Some("new trains")),
    (ENGINES, Some("old engines"), None),
];
const LAST_FILE: &str = ENGINES;

fn id(number: u64) -> PermanentId {
    PermanentIdMaker::new(7).make(1_000_000 + number).unwrap()
}

fn list() -> FileList {
    let files = FILES.map(|(path, old, new)| ListedFile {
        path: path.into(),
        old: old.map(|old| FileFingerprint::of(old.as_bytes())),
        new: new.map(|new| new.as_bytes().to_vec()),
    });

    FileList {
        id: id(0),
        backup_folder: BACKUPS.into(),
        files: files.into(),
    }
}

fn layout(target: &str, can_exchange: bool) -> Folder {
    let files = [(NAME, "old cars"), (ENGINES, "old engines")];
    Folder::with_target(target, &files, can_exchange)
}

/// Each try of a save gets its own spare ID.
fn run(folder: &Folder, attempt: u64) -> Written {
    let written = write_list(folder, &list(), id(attempt));

    if written.result.is_ok() {
        folder.assert_every_move_is_flushed("every file is written");
    }

    written
}

fn new_name(name: &str) -> String {
    format!("{name}.{}.dispatch-r-new", id(0))
}

fn old_name(name: &str) -> String {
    format!("{name}.{}.dispatch-r-old", id(0))
}

fn backup(name: &str) -> String {
    format!("{BACKUPS}/{name}")
}

fn assert_all_new(folder: &Folder, case: &str) {
    for (name, old, new) in FILES {
        assert_eq!(folder.contents(name).as_deref(), new, "{name}: {case}");
        let copy = folder.contents(&backup(name));
        assert_eq!(copy.as_deref(), old, "the backup of {name}: {case}");
    }
}

/// Returns every name that is neither a file of the layout nor a backup.
fn temporary_names(folder: &Folder) -> BTreeSet<String> {
    let is_expected = |found: &String| {
        FILES
            .iter()
            .any(|(name, ..)| found == name || *found == backup(name))
    };
    let names = folder.names().into_iter();
    names.filter(|name| !is_expected(name)).collect()
}

fn step_count(can_exchange: bool) -> usize {
    let folder = layout(NAME, can_exchange);
    run(&folder, 1).result.unwrap();
    folder.steps_taken.get()
}

fn at_every_step(run_case: impl Fn(bool, usize)) {
    for can_exchange in [true, false] {
        for step in 0..step_count(can_exchange) {
            run_case(can_exchange, step);
        }
    }
}

#[test]
fn a_list_creates_replaces_and_removes_files_and_keeps_the_old_ones() {
    for can_exchange in [true, false] {
        let folder = layout(NAME, can_exchange);

        let written = run(&folder, 1);

        written.result.unwrap();
        assert_eq!(written.left_behind, []);
        assert_eq!(written.incomplete, Vec::<PathBuf>::new());
        assert_all_new(&folder, "");
        assert_eq!(
            temporary_names(&folder),
            [old_name(NAME), old_name(ENGINES)].into()
        );
        assert_eq!(folder.contents(&old_name(NAME)).unwrap(), "old cars");
    }
}

#[test]
fn the_backup_is_finished_before_the_new_file_is_written() {
    let folder = layout(NAME, true);
    run(&folder, 1).result.unwrap();

    let log = folder.log.borrow();
    let find = |text: &str| log.iter().position(|line| line.contains(text)).unwrap();
    let copied = find(&format!("to {}", backup(NAME)));
    let written = find(&format!("write {}", new_name(NAME)));
    let replaced = find(&format!("exchange {NAME}"));
    assert!(copied < written && written < replaced);

    // The save reads the file again between the last write and the replacement.
    let reads_again = |line: &String| line == "read cars.xml: old cars";
    assert!(log[written..replaced].iter().any(reads_again));
}

#[test]
fn a_save_that_stopped_at_any_step_is_finished_by_the_next_try() {
    at_every_step(|can_exchange, step| {
        for fault in FAULTS {
            let case = format!("{fault:?} at {step}, {can_exchange}");
            let mut folder = layout(NAME, can_exchange);
            folder.stop_at(step, fault);
            drop(run(&folder, 1));
            folder.restart();

            let written = run(&folder, 2);

            assert!(written.result.is_ok(), "{case}: {written:?}");
            assert_eq!(written.left_behind, [], "{case}");
            assert_all_new(&folder, &case);
            let mut expected: BTreeSet<_> = [old_name(NAME), old_name(ENGINES)].into();
            let incomplete = written.incomplete.iter();
            expected.extend(incomplete.map(|name| name.display().to_string()));
            assert_eq!(temporary_names(&folder), expected, "{case}");
        }
    });
}

#[test]
fn a_try_after_a_finished_save_changes_nothing() {
    for can_exchange in [true, false] {
        let mut folder = layout(NAME, can_exchange);
        run(&folder, 1).result.unwrap();
        let before = folder.all_contents();
        folder.restart();

        run(&folder, 2).result.unwrap();

        assert_eq!(folder.all_contents(), before);
        assert_eq!(folder.steps_taken.get(), 0);
        assert_eq!(folder.waits.get(), 0);
    }
}

#[test]
fn a_file_stays_as_it_is_if_someone_deleted_the_old_version() {
    let mut folder = layout(NAME, true);
    run(&folder, 1).result.unwrap();
    folder.set(&old_name(NAME), None);
    folder.restart();

    run(&folder, 2).result.unwrap();

    assert_all_new(&folder, "");
    assert_eq!(folder.steps_taken.get(), 0);
}

#[test]
fn a_file_that_was_moved_aside_is_replaced_even_if_the_new_file_is_gone() {
    let folder = layout(NAME, false);
    folder.set(NAME, None);
    folder.set(&old_name(NAME), Some("old cars"));
    folder.set(&backup(NAME), Some("old cars"));

    let written = run(&folder, 2);

    written.result.unwrap();
    assert_all_new(&folder, "");
}

#[test]
fn an_old_file_that_a_share_reports_late_gets_its_temporary_name() {
    let folder = layout(NAME, true);
    folder.set(NAME, Some("new cars"));
    folder.set(&new_name(NAME), Some("old cars"));
    folder.set(&backup(NAME), Some("old cars"));
    let late = (new_name(NAME).into(), 3);
    folder.missing_until.borrow_mut().extend([late]);

    let written = run(&folder, 2);

    written.result.unwrap();
    assert_eq!(folder.contents(&old_name(NAME)).unwrap(), "old cars");
    assert_eq!(folder.contents(&new_name(NAME)), None);
}

#[test]
fn a_whole_new_file_from_an_earlier_try_is_used() {
    let folder = layout(NAME, true);
    folder.set(&new_name(NAME), Some("new cars"));

    let written = run(&folder, 2);

    written.result.unwrap();
    assert_eq!(written.incomplete, Vec::<PathBuf>::new());
    let write = format!("write {}", new_name(NAME));
    assert!(!folder.log.borrow().contains(&write));
}

#[test]
fn a_new_file_with_other_contents_is_kept_and_reported() {
    let folder = layout(NAME, true);
    folder.set(&new_name(NAME), Some("new c"));

    let written = run(&folder, 2);

    written.result.unwrap();
    let spare = format!("{NAME}.{}.dispatch-r-new", id(2));
    assert_eq!(written.incomplete, [Path::new(&spare)]);
    assert_eq!(folder.contents(&spare).unwrap(), "new c");
    assert_all_new(&folder, "");
}

#[test]
fn one_failed_step_does_not_stop_a_save() {
    at_every_step(|can_exchange, step| {
        for fault in FAULTS {
            let mut folder = layout(NAME, can_exchange);
            folder.fails = Some((step..step + 1, fault));

            let written = run(&folder, 1);

            let case = format!("{fault:?} at {step}, {can_exchange}");
            assert!(written.result.is_ok(), "{case}: {written:?}");
            assert_all_new(&folder, &case);
        }
    });
}

#[test]
fn a_save_whose_steps_keep_failing_loses_nothing_and_is_finished_later() {
    for length in [6, 7, 12, 13, 20] {
        at_every_step(|can_exchange, step| {
            for fault in FAULTS {
                let case = format!("{fault:?} at {step} for {length}, {can_exchange}");
                let mut folder = layout(NAME, can_exchange);
                folder.fails = Some((step..step + length, fault));

                let written = run(&folder, 1);

                assert!(folder.holds("old cars"), "{case}: {written:?}");
                assert!(folder.holds("old engines"), "{case}: {written:?}");
                let is_changed = |reason: &FailureReason<_>| reason.is_change_by_another_program();
                assert!(!written.result.is_err_and(|e| is_changed(&e)), "{case}");
                folder.restart();
                let written = run(&folder, 2);
                assert!(written.result.is_ok(), "{case}: {written:?}");
                assert_all_new(&folder, &case);
            }
        });
    }
}

fn assert_their_work_is_safe(folder: &Folder, written: &Written, write: Write, case: &str) {
    if !matches!(write, Write::RemoveTheName) {
        assert!(folder.holds("theirs"), "{case}: {written:?}");
        assert!(folder.still_has_the_first_file(), "{case}: {written:?}");
    }

    if let Err(reason) = &written.result {
        assert!(reason.is_change_by_another_program(), "{case}: {written:?}");
    }
}

#[test]
fn another_programs_work_at_any_step_is_never_lost() {
    for (target, write) in WRITES {
        at_every_step(|can_exchange, step| {
            let case = format!("{write:?} to {target} at {step}, {can_exchange}");
            let mut folder = layout(target, can_exchange);
            folder.write = Some((step, write));

            let written = run(&folder, 1);

            assert_their_work_is_safe(&folder, &written, write, &case);
        });
    }
}

#[test]
fn another_programs_work_after_a_save_stopped_is_never_lost() {
    for (target, write) in WRITES {
        at_every_step(|can_exchange, step| {
            for fault in FAULTS {
                let case = format!("{write:?} to {target} after {fault:?} at {step}");
                let mut folder = layout(target, can_exchange);
                folder.stop_at(step, fault);
                drop(run(&folder, 1));
                folder.restart();
                folder.write = Some((0, write));
                folder.let_the_other_program_write(0);

                let written = run(&folder, 2);

                assert_their_work_is_safe(&folder, &written, write, &case);
            }
        });
    }
}

#[test]
fn a_changed_file_stops_the_save_and_leaves_the_later_files_alone() {
    for can_exchange in [true, false] {
        let folder = layout(NAME, can_exchange);
        folder.set(NAME, Some("theirs"));

        let written = run(&folder, 1);

        assert!(matches!(
            written.result,
            Err(FailureReason::NotInPlace(name, Outcome::ChangedByAnotherProgram))
                if name == Path::new(NAME)
        ));
        let expected = [(NAME, "theirs"), (LAST_FILE, "old engines")];
        let expected = expected.map(|(name, contents)| (name.into(), contents.to_owned()));
        assert_eq!(folder.all_contents(), expected.into());
    }
}

#[test]
fn a_file_that_another_program_emptied_stays_empty() {
    let folder = layout(NAME, true);
    folder.set(NAME, Some(""));
    let reason = run(&folder, 1).result.unwrap_err();
    assert!(reason.is_change_by_another_program(), "{reason:?}");
    assert_eq!(folder.contents(NAME).unwrap(), "");
}

#[test]
fn a_file_that_changes_right_before_the_replacement_stays() {
    for can_exchange in [true, false] {
        let mut folder = layout(NAME, can_exchange);
        // The copy of the old file takes two steps, and the new file takes one.
        folder.write = Some((2, Write::AtTheName));

        let written = run(&folder, 1);

        assert!(written.result.unwrap_err().is_change_by_another_program());
        assert_eq!(folder.contents(NAME).unwrap(), "theirs");
        assert_eq!(folder.contents(&backup(NAME)).unwrap(), "old cars");
        assert_eq!(folder.contents(ENGINES).unwrap(), "old engines");
    }
}

#[test]
fn a_file_that_changes_after_its_replacement_ends_the_save() {
    for can_exchange in [true, false] {
        let mut folder = layout(NAME, can_exchange);
        folder.write = Some((step_count(can_exchange) - 1, Write::AtTheName));

        let written = run(&folder, 1);

        assert!(matches!(
            written.result,
            Err(FailureReason::Check(check)) if check.changed == [Path::new(NAME)]
        ));
        assert_eq!(folder.contents(NAME).unwrap(), "theirs");
    }
}

#[test]
fn a_file_that_is_missing_or_incomplete_for_a_moment_does_not_stop_the_save() {
    let folder = layout(NAME, true);
    folder.missing_until.borrow_mut().insert(NAME.into(), 3);
    run(&folder, 1).result.unwrap();
    assert_all_new(&folder, "missing");

    let mut folder = layout(NAME, true);
    folder.incomplete_until = 3;
    run(&folder, 1).result.unwrap();
    assert_all_new(&folder, "incomplete");

    let mut folder = layout(NAME, true);
    folder.unreadable_from = Some((0, 3));
    run(&folder, 1).result.unwrap();
    assert_all_new(&folder, "unreadable");
}

#[test]
fn a_failed_step_is_not_reported_as_a_change_by_another_program() {
    let mut folder = layout(NAME, true);
    folder.fails = Some((0..usize::MAX, Fault::BeforeTheStep));

    let reason = run(&folder, 1).result.unwrap_err();

    assert!(matches!(reason, FailureReason::NotWritten(..)));
    assert!(!reason.is_change_by_another_program());

    let mut folder = layout(NAME, true);
    folder.unreadable_from = Some((0, usize::MAX));

    let reason = run(&folder, 1).result.unwrap_err();

    assert!(matches!(&reason, FailureReason::Check(_)));
    assert!(!reason.is_change_by_another_program());
}

#[test]
fn half_a_new_file_never_gets_the_name_of_a_missing_file() {
    let folder = layout(NAME, true);
    folder.set(NAME, None);
    folder.set(&new_name(NAME), Some("new c"));

    let written = run(&folder, 2);

    assert!(written.result.unwrap_err().is_change_by_another_program());
    assert_eq!(folder.contents(NAME), None);
    assert_eq!(folder.contents(&new_name(NAME)).unwrap(), "new c");
}

#[test]
fn a_program_that_changed_an_old_file_gets_the_name_back() {
    for can_exchange in [true, false] {
        let mut folder = layout(NAME, can_exchange);
        run(&folder, 1).result.unwrap();
        folder.restart();
        folder.set(&old_name(NAME), Some("theirs"));

        let written = run(&folder, 2);

        assert!(written.result.unwrap_err().is_change_by_another_program());
        assert_eq!(folder.contents(NAME).unwrap(), "theirs");
    }
}

#[test]
fn a_file_outside_the_layouts_folder_gets_its_backup_in_the_backup_folder() {
    for path in ["/shared/roster.xml", "../shared/roster.xml"] {
        let folder = Folder::with_target(path, &[(path, "old roster")], true);
        let mut list = list();
        list.files = vec![ListedFile {
            path: path.into(),
            old: Some(FileFingerprint::of(b"old roster")),
            new: Some(b"new roster".to_vec()),
        }];

        write_list(&folder, &list, id(1)).result.unwrap();

        assert_eq!(folder.contents(path).unwrap(), "new roster");
        let copy = format!("{BACKUPS}/other-folder-0/shared/roster.xml");
        assert_eq!(folder.contents(&copy).unwrap(), "old roster");
    }
}
