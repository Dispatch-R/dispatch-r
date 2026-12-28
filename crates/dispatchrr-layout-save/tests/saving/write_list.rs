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
use crate::save::{ENGINES, LOG, TRAINS, WRITES};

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

    for name in &written.incomplete {
        let contents = folder.contents(&name.display().to_string());
        assert!(contents.is_some(), "no file has this name: {written:?}");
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
fn half_a_file_that_was_renamed_is_reported_even_if_the_next_step_fails() {
    let mut folder = layout(NAME, true);
    folder.set(&new_name(NAME), Some("new c"));
    // The backup takes two steps. The third step renames the half-written file.
    folder.fails = Some((3..usize::MAX, Fault::BeforeTheStep));

    let written = run(&folder, 2);

    let spare = format!("{NAME}.{}.dispatch-r-new", id(2));
    assert!(written.result.is_err());
    assert_eq!(written.incomplete, [Path::new(&spare)]);
}

#[test]
fn half_a_file_is_reported_under_the_name_that_it_has() {
    // The backup takes two steps. The third step renames the half-written file.
    let spare = format!("{NAME}.{}.dispatch-r-new", id(2));

    for (fault, name) in [
        (Fault::BeforeTheStep, new_name(NAME)),
        (Fault::AfterTheStep, spare),
    ] {
        let mut folder = layout(NAME, true);
        folder.set(&new_name(NAME), Some("new c"));
        folder.fails = Some((2..usize::MAX, fault));

        let written = run(&folder, 2);

        assert!(written.result.is_err());
        assert_eq!(written.incomplete, [Path::new(&name)], "{fault:?}");
        assert_eq!(folder.contents(&name).unwrap(), "new c");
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
        assert_eq!(folder.contents(&new_name(NAME)), None);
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
    assert_eq!(written.incomplete, [Path::new(&new_name(NAME))]);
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

/// The save replaces the cars and the log. An earlier try stopped while it
/// replaced the log.
fn stopped_at_the_log(files: &[(&str, &str)]) -> (Folder, FileList) {
    let folder = Folder::with_target(NAME, files, false);
    let mut list = list();
    list.files = [(NAME, "cars"), (LOG, "log")]
        .map(|(path, kind)| ListedFile {
            path: path.into(),
            old: Some(FileFingerprint::of(format!("old {kind}").as_bytes())),
            new: Some(format!("new {kind}").into_bytes()),
        })
        .into();
    (folder, list)
}

#[test]
fn a_later_file_gets_its_name_back_if_the_save_ends_or_fails() {
    for fails in [true, false] {
        let old_log = old_name(LOG);
        let new_log = new_name(LOG);
        let cars = if fails { "old cars" } else { "theirs" };
        let files = [(NAME, cars), (&*old_log, "old log"), (&*new_log, "new log")];
        let (mut folder, list) = stopped_at_the_log(&files);

        if fails {
            folder.silent = Some((NAME.into(), 0..usize::MAX));
        }

        let written = write_list(&folder, &list, id(2));

        let reason = written.result.unwrap_err();
        assert_eq!(reason.is_change_by_another_program(), !fails);
        assert_eq!(folder.contents(LOG).unwrap(), "old log");
        assert_eq!(folder.contents(&old_log), None);
        // The next try uses the new file. If the save ends, the clean-up
        // removes the new file.
        assert_eq!(folder.contents(&new_log).is_some(), fails);
        // The home program needs the old file. The clean-up moves it first.
        let log = folder.log.borrow();
        let steps: Vec<_> = log
            .iter()
            .filter(|line| !line.starts_with("read"))
            .collect();
        assert!(steps[0].starts_with("move"), "{steps:?}");
        assert!(written.not_cleaned_up.is_empty());
        folder.assert_every_move_is_flushed("the log is back");
    }
}

/// Another program changed the cars. The save stops before it changes anything.
/// Its first step is the move that puts the log back.
#[test]
fn a_move_that_fails_while_a_file_is_put_back_is_repaired() {
    let old_log = old_name(LOG);
    let files = [(NAME, "theirs"), (&*old_log, "old log")];

    for fault in FAULTS {
        for failed_flushes in 0..4 {
            let case = format!("{fault:?}, {failed_flushes} failed flushes");
            let (mut folder, list) = stopped_at_the_log(&files);
            folder.fails = Some((0..1, fault));
            folder.failed_flushes.set(failed_flushes);

            let written = write_list(&folder, &list, id(2));

            assert!(written.not_cleaned_up.is_empty(), "{case}: {written:?}");
            assert_eq!(folder.contents(LOG).unwrap(), "old log", "{case}");
            assert_eq!(folder.contents(&old_log), None, "{case}");
            folder.assert_every_move_is_flushed(&case);
        }
    }
}

/// An earlier try stopped halfway through the move that puts the log back.
#[test]
fn a_file_with_two_names_keeps_only_the_real_one() {
    let old_log = old_name(LOG);
    let files = [(NAME, "theirs"), (LOG, "old log"), (&*old_log, "old log")];
    let (folder, list) = stopped_at_the_log(&files);

    let written = write_list(&folder, &list, id(2));

    assert!(written.not_cleaned_up.is_empty(), "{written:?}");
    assert_eq!(folder.contents(LOG).unwrap(), "old log");
    assert_eq!(folder.contents(&old_log), None);
}

#[test]
fn the_clean_up_leaves_the_files_of_an_older_save_alone() {
    let older = format!("{LOG}.{}.dispatch-r-old", id(9));
    let files = [(NAME, "theirs"), (&*older, "older log")];
    let (folder, list) = stopped_at_the_log(&files);

    let written = write_list(&folder, &list, id(2));

    assert!(written.not_cleaned_up.is_empty(), "{written:?}");
    assert_eq!(folder.contents(LOG), None);
    assert_eq!(folder.contents(&older).unwrap(), "older log");
}

#[test]
fn an_old_file_stays_beside_a_new_file_of_another_program() {
    let (old_log, new_log) = (old_name(LOG), new_name(LOG));
    let files = [
        (NAME, "theirs"),
        (LOG, "their log"),
        (&*old_log, "old log"),
        (&*new_log, "new log"),
    ];
    let (folder, list) = stopped_at_the_log(&files);

    let written = write_list(&folder, &list, id(2));

    assert!(matches!(
        &*written.not_cleaned_up,
        [FailureReason::NotInPlace(name, Outcome::ChangedByAnotherProgram)]
            if name == Path::new(LOG)
    ));
    assert_eq!(folder.contents(LOG).unwrap(), "their log");
    assert_eq!(folder.contents(&old_log).unwrap(), "old log");
}

#[test]
fn a_file_that_cannot_be_put_back_is_reported() {
    let old_log = old_name(LOG);
    let files = [(NAME, "theirs"), (&*old_log, "old log")];
    let (mut folder, list) = stopped_at_the_log(&files);
    folder.fails = Some((0..usize::MAX, Fault::BeforeTheStep));

    let written = write_list(&folder, &list, id(2));

    assert!(matches!(
        &*written.not_cleaned_up,
        [FailureReason::NotInPlace(name, Outcome::GaveUp(_))] if name == Path::new(LOG)
    ));
    assert_eq!(folder.contents(&old_log).unwrap(), "old log");
}

#[test]
fn a_folder_that_cannot_be_flushed_after_the_clean_up_is_reported() {
    let folder = layout(NAME, true);
    folder.set(NAME, Some("theirs"));
    folder.failed_flushes.set(usize::MAX);

    let written = run(&folder, 1);

    assert!(matches!(
        &*written.not_cleaned_up,
        [FailureReason::NotInPlace(folder, Outcome::StateUnknown(_))]
            if Some(&**folder) == Path::new(NAME).parent()
    ));
}

/// An earlier try swapped the log and stopped. Another program then changed the
/// new log.
#[test]
fn an_old_file_with_the_temporary_name_of_a_new_file_is_reported() {
    let new_log = new_name(LOG);
    let files = [(NAME, "theirs"), (LOG, "their log"), (&*new_log, "old log")];
    let (folder, list) = stopped_at_the_log(&files);

    let written = write_list(&folder, &list, id(2));

    assert_eq!(written.incomplete, [Path::new(&new_log)]);
    assert_eq!(folder.contents(LOG).unwrap(), "their log");
    assert_eq!(folder.contents(&new_log).unwrap(), "old log");
}

/// A person waits for the report of a failure. One wait takes half a second.
const MOST_WAITS: usize = 10;

#[test]
fn the_waits_after_a_failure_do_not_grow_with_the_list() {
    let mut list = list();
    list.files = (0..200)
        .map(|number| ListedFile {
            path: format!("roster/{number}.xml").into(),
            old: Some(FileFingerprint::of(b"old")),
            new: Some(b"new".to_vec()),
        })
        .collect();
    let names = list
        .files
        .iter()
        .map(|file| file.path.display().to_string());
    let names: Vec<_> = names.collect();
    let mut files: Vec<_> = names.iter().map(|name| (&**name, "old")).collect();
    files[0].1 = "theirs";

    for unreadable_from in [None, Some((0, usize::MAX))] {
        let mut folder = Folder::with_target(&names[0], &files, true);
        folder.unreadable_from = unreadable_from;

        let written = write_list(&folder, &list, id(1));

        assert!(written.result.is_err());
        assert_eq!(written.left_behind, []);
        assert_eq!(written.not_cleaned_up.len(), unreadable_from.iter().count());
        let waits = folder.waits.get();
        assert!(waits <= MOST_WAITS, "{waits} waits");
    }
}

/// An earlier try had already removed most of the files.
#[test]
fn the_waits_after_a_failure_do_not_grow_with_the_removed_files() {
    let mut list = list();
    list.files.truncate(1);
    let folder = Folder::with_target(NAME, &[(NAME, "theirs")], true);

    for number in 0..200 {
        let path = format!("roster/{number}.xml");
        folder.set(&old_name(&path), Some("old"));
        list.files.push(ListedFile {
            path: path.into(),
            old: Some(FileFingerprint::of(b"old")),
            new: None,
        });
    }

    let written = write_list(&folder, &list, id(1));

    assert!(written.not_cleaned_up.is_empty(), "{written:?}");
    let waits = folder.waits.get();
    assert!(waits <= MOST_WAITS, "{waits} waits");
}

/// An earlier try stopped right after it swapped the log. Another program still
/// had the old log open and then wrote to it.
#[test]
fn a_later_file_that_changed_after_a_swap_gets_its_real_name_back() {
    for can_exchange in [true, false] {
        let new_log = new_name(LOG);
        let files = [(NAME, "changed"), (LOG, "new log"), (&*new_log, "theirs")];
        let (_, list) = stopped_at_the_log(&files);
        let folder = Folder::with_target(NAME, &files, can_exchange);

        let written = write_list(&folder, &list, id(2));

        assert_eq!(folder.contents(LOG).unwrap(), "theirs");
        assert!(written.not_cleaned_up.is_empty(), "{written:?}");
        assert_eq!(folder.contents(&old_name(LOG)), None);
    }
}

/// Another program wrote to the old log, and a third one writes a new log while
/// the clean-up gives the old log its name back.
#[test]
fn a_clean_up_never_deletes_another_programs_file() {
    for can_exchange in [true, false] {
        for step in 0..6 {
            let new_log = new_name(LOG);
            let files = [
                (NAME, "changed"),
                (LOG, "new log"),
                (&*new_log, "their log"),
            ];
            let (_, list) = stopped_at_the_log(&files);
            let mut folder = Folder::with_target(LOG, &files, can_exchange);
            folder.write = Some((step, Write::AtTheName));

            let written = write_list(&folder, &list, id(2));

            let case = format!("{can_exchange} {step}: {written:?}");
            let names = folder.names().into_iter();
            let contents: Vec<_> = names.filter_map(|name| folder.contents(&name)).collect();
            let has = |text: &str| contents.iter().any(|contents| contents == text);
            assert!(has("theirs") || folder.steps_taken.get() <= step, "{case}");
            // From this step on, the third program replaces the old log itself.
            let is_back_at = if can_exchange { 2 } else { 4 };
            assert!(has("their log") || step >= is_back_at, "{case}");
        }
    }
}

#[test]
fn a_later_file_that_was_replaced_keeps_the_new_contents() {
    let new_log = new_name(LOG);
    let files = [(NAME, "theirs"), (LOG, "new log"), (&*new_log, "old log")];
    let (folder, list) = stopped_at_the_log(&files);

    let written = write_list(&folder, &list, id(2));

    assert!(written.result.unwrap_err().is_change_by_another_program());
    assert_eq!(written.incomplete, Vec::<PathBuf>::new());
    assert_eq!(folder.contents(LOG).unwrap(), "new log");
    assert_eq!(folder.contents(&old_name(LOG)).unwrap(), "old log");
}

#[test]
fn a_removed_file_does_not_come_back_if_the_save_ends() {
    let folder = layout(NAME, true);
    folder.set(NAME, Some("theirs"));
    folder.set(ENGINES, None);
    folder.set(&old_name(ENGINES), Some("old engines"));

    let written = run(&folder, 2);

    assert!(written.result.unwrap_err().is_change_by_another_program());
    assert_eq!(folder.contents(ENGINES), None);
}

#[test]
fn a_file_that_changed_before_its_removal_gets_its_name_back() {
    let folder = layout(NAME, true);
    folder.set(NAME, Some("theirs"));
    folder.set(ENGINES, None);
    folder.set(&old_name(ENGINES), Some("their engines"));

    let written = run(&folder, 2);

    assert!(written.not_cleaned_up.is_empty());
    assert_eq!(folder.contents(ENGINES).unwrap(), "their engines");
    assert_eq!(folder.contents(&old_name(ENGINES)), None);
}

#[test]
fn a_replaced_file_that_changed_again_is_no_problem() {
    let old_log = old_name(LOG);
    let files = [(NAME, "theirs"), (LOG, "their log"), (&*old_log, "old log")];
    let (folder, list) = stopped_at_the_log(&files);

    let written = write_list(&folder, &list, id(2));

    assert!(written.not_cleaned_up.is_empty());
    assert_eq!(folder.contents(LOG).unwrap(), "their log");
}

/// Tries every mix of contents under the three names of a file. A save that
/// removes a file never writes a new one.
#[test]
fn a_clean_up_reports_a_file_only_if_the_file_is_hidden() {
    let prepared = [None, Some("old log"), Some("new log"), Some("half")];
    check_every_mix("theirs", false, &prepared);
    check_every_mix("theirs", true, &[None]);
    check_every_mix("old cars", false, &prepared);
}

fn check_every_mix(cars: &str, removes: bool, prepared: &[Option<&str>]) {
    let real = [None, Some("old log"), Some("new log"), Some("their log")];
    let moved = [None, Some("old log"), Some("new log"), Some("moved")];

    for real in real {
        for moved in moved {
            for prepared in prepared {
                check_clean_up(cars, removes, real, moved, *prepared);
            }
        }
    }
}

fn check_clean_up(
    cars: &str,
    removes: bool,
    real: Option<&str>,
    moved: Option<&str>,
    prepared: Option<&str>,
) {
    let (old_log, new_log) = (old_name(LOG), new_name(LOG));
    let (mut folder, mut list) = stopped_at_the_log(&[(NAME, cars)]);
    folder.set(LOG, real);
    folder.set(&old_log, moved);
    folder.set(&new_log, prepared);

    if removes {
        list.files[1].new = None;
    }

    if cars == "old cars" {
        folder.silent = Some((NAME.into(), 0..usize::MAX));
    }

    let written = write_list(&folder, &list, id(2));

    let case = format!("{cars} {removes} {real:?} {moved:?} {prepared:?}");
    let name = folder.contents(LOG);
    let ends = cars == "theirs";
    let has_changed = real == Some("their log") && name.as_deref() != real;
    let is_moved_away = moved == Some("moved") || removes && moved == Some("new log");
    let is_hidden = is_moved_away && name.as_deref() != moved;
    // The old file has no name, because another program made a new file.
    let is_beside = moved == Some("old log") && real == Some("their log") && prepared.is_some();
    // If the save goes on, the next try finds an old file that was swapped.
    let has_old_file = moved.is_some() || ends && prepared == Some("old log");
    let is_missing = !removes && (name.is_none() && has_old_file || is_beside);
    let is_reported = !written.not_cleaned_up.is_empty();
    assert!(written.result.is_err(), "{case}");
    assert!(!has_changed, "{case}");
    assert_eq!(is_reported, is_hidden || is_missing, "{case}: {written:?}");
}

#[test]
fn a_folder_that_cannot_be_listed_does_not_stop_the_other_folders() {
    let old_log = old_name(LOG);
    let files = [(NAME, "theirs"), (&*old_log, "old log")];
    let (mut folder, list) = stopped_at_the_log(&files);
    let cars = Path::new(NAME).parent().unwrap();
    folder.silent = Some((cars.into(), 0..usize::MAX));

    let written = write_list(&folder, &list, id(2));

    assert!(matches!(
        &*written.not_cleaned_up,
        [FailureReason::Check(check)] if check.unreadable[0].0 == cars
    ));
    assert_eq!(folder.contents(LOG).unwrap(), "old log");
}

/// A share can report for a moment that a file is missing.
#[test]
fn a_replaced_file_that_is_missing_for_a_moment_is_no_problem() {
    let old_log = old_name(LOG);
    let files = [(NAME, "theirs"), (LOG, "new log"), (&*old_log, "old log")];
    let (folder, list) = stopped_at_the_log(&files);
    *folder.goes_missing.borrow_mut() = Some((LOG.into(), 0, 3));

    let written = write_list(&folder, &list, id(2));

    assert!(written.not_cleaned_up.is_empty(), "{written:?}");
    assert_eq!(folder.contents(LOG).unwrap(), "new log");
    assert_eq!(folder.contents(&old_log).unwrap(), "old log");
}

/// A share can list a file that was just moved.
#[test]
fn a_file_that_is_listed_but_gone_is_no_problem() {
    let old_log = old_name(LOG);
    let files = [(NAME, "theirs"), (LOG, "new log"), (&*old_log, "old log")];
    let (folder, list) = stopped_at_the_log(&files);
    *folder.goes_missing.borrow_mut() = Some((old_log.into(), 0, 100));

    let written = write_list(&folder, &list, id(2));

    assert!(written.not_cleaned_up.is_empty(), "{written:?}");
    assert_eq!(folder.contents(LOG).unwrap(), "new log");
}

/// Another program writes to the open old file just before the swap.
#[test]
fn a_file_that_got_its_name_back_is_no_problem() {
    for can_exchange in [true, false] {
        for step in 0..step_count(can_exchange) {
            let mut folder = layout(NAME, can_exchange);
            folder.write = Some((step, Write::IntoTheOpenFile("theirs")));

            let written = run(&folder, 1);

            let case = format!("{can_exchange} {step}: {written:?}");
            assert!(written.not_cleaned_up.is_empty(), "{case}");

            if written.result.is_err() {
                assert_eq!(folder.contents(NAME).unwrap(), "theirs", "{case}");
                assert!(temporary_names(&folder).is_empty(), "{case}");
            }
        }
    }
}

/// Another program had the old log open and wrote to it after an earlier try
/// replaced the log.
#[test]
fn a_replaced_file_that_another_program_still_wrote_to_gets_its_name_back() {
    for can_exchange in [true, false] {
        let old_log = old_name(LOG);
        let files = [(NAME, "theirs"), (LOG, "new log"), (&*old_log, "their log")];
        let (_, list) = stopped_at_the_log(&files);
        let folder = Folder::with_target(NAME, &files, can_exchange);

        let written = write_list(&folder, &list, id(2));

        assert!(written.not_cleaned_up.is_empty(), "{written:?}");
        assert_eq!(folder.contents(LOG).unwrap(), "their log");
        assert_eq!(folder.contents(&old_log), None);
    }
}

#[test]
fn half_a_new_file_is_reported_if_the_save_ends() {
    let (new_cars, new_log) = (new_name(NAME), new_name(LOG));
    let files = [
        (NAME, "theirs"),
        (LOG, "old log"),
        (&*new_cars, "new c"),
        (&*new_log, "new l"),
    ];
    let (folder, list) = stopped_at_the_log(&files);

    let written = write_list(&folder, &list, id(2));

    assert!(written.result.unwrap_err().is_change_by_another_program());
    assert_eq!(
        written.incomplete,
        [Path::new(&new_cars), Path::new(&new_log)]
    );
    assert_eq!(folder.contents(&new_cars).unwrap(), "new c");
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
