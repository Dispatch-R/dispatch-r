//! See section 7 of `docs/architecture/0007-saving-changes-to-a-layout.md` for
//! the rules that these tests check. Each mark stands for one running program.

use std::error::Error;
use std::fs;

use dispatchrr_server_shell::running_mark::{RunningMark, RunningMarkError};
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn Error>>;

#[test]
fn a_second_program_on_the_same_computer_is_refused() -> TestResult {
    let folder = tempdir()?;
    let first = RunningMark::claim(folder.path())?;
    let second = RunningMark::claim(folder.path());
    assert!(matches!(second, Err(RunningMarkError::InUse)), "{second:?}");
    first.check()?;
    drop(first);
    RunningMark::claim(folder.path())?.check()?;
    Ok(())
}

#[test]
fn a_folder_that_was_copied_from_a_running_program_can_be_used() -> TestResult {
    let (folder, copy) = (tempdir()?, tempdir()?);
    let first = RunningMark::claim(folder.path())?;
    fs::copy(
        folder.path().join("running.json"),
        copy.path().join("running.json"),
    )?;
    RunningMark::claim(copy.path())?.check()?;
    first.check()?;
    Ok(())
}

#[test]
fn a_mark_that_cannot_be_read_is_an_error() -> TestResult {
    let folder = tempdir()?;
    let mark = RunningMark::claim(folder.path())?;
    fs::write(folder.path().join("running.json"), "{")?;
    let error = mark.check().err().ok_or("the mark was read")?;
    assert!(error.to_string().contains("saves nothing"), "{error}");
    assert!(error.source().is_some());
    Ok(())
}

#[test]
fn a_folder_without_a_place_for_the_mark_is_an_error() -> TestResult {
    let missing = tempdir()?.path().join("missing");
    let answer = RunningMark::claim(&missing);
    assert!(
        matches!(answer, Err(RunningMarkError::File(_))),
        "{answer:?}"
    );
    Ok(())
}
