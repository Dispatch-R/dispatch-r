//! Keeps two installs of Dispatch-R from changing the same layout. The install
//! that uses the layout keeps a small file in the layout's folder. This file is
//! the in-use mark. The install changes the mark every 10 seconds. If the mark
//! stops changing, another install may use the layout. See section 4 of
//! `docs/architecture/0007-saving-changes-to-a-layout.md` for the rules.
//!
//! [`running_mark`](crate::running_mark) keeps two programs out of the same
//! data folder. A starting program writes into the running mark to ask for the
//! data folder. A second install only reads the in-use mark. It may not write
//! in the layout's folder while the first install uses the layout. The top of
//! that module has the reason that a lock on a file is not enough.
//!
//! TODO: use the mark in the server. Without the mark, two installs can both
//! change one layout. The server has to refresh the mark in a background
//! thread.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{error, fmt, io};

use serde::{Deserialize, Serialize};

use crate::layout_access::{AccessError, LayoutAccess};
use crate::mark_file::wait;

const FILE_NAME: &str = "in-use.json";

/// The time between two calls of [`InUseMark::refresh`].
pub const TIME_BETWEEN_REFRESHES: Duration = Duration::from_secs(10);

// TODO: Try these times with a real file server. If a share needs more time,
// two installs can change the same layout.
const PAUSES: Pauses = Pauses {
    between_looks: Duration::from_secs(1),
    // Linux can show a change on a network share a second late.
    until_visible: Duration::from_secs(3),
    // An install that uses the layout changes its mark twice in this time.
    without_change: Duration::from_secs(25),
};

#[derive(Debug, Clone, Copy)]
struct Pauses {
    between_looks: Duration,
    until_visible: Duration,
    without_change: Duration,
}

/// Names one running install of Dispatch-R.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Install {
    /// Each start of Dispatch-R picks a new ID. A person can copy the data
    /// folder to a second computer, and an ID in that folder would then belong
    /// to two installs.
    pub id: String,
    /// The name that a person sees on another install.
    pub name: String,
}

impl Install {
    /// Returns an install that has a new random ID. Call this once at each
    /// start of Dispatch-R.
    ///
    /// # Errors
    ///
    /// Returns an error if the computer gives no random numbers.
    pub fn new(name: String) -> io::Result<Self> {
        let id = format!("{:016x}", getrandom::u64()?);
        Ok(Self { id, name })
    }
}

/// What an install writes in the file of the in-use mark.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    install: Install,
    // Each refresh picks a new random number of 16 digits. Every mark of one
    // install has the same length. See `write_in_place` for the reason.
    refresh: String,
}

/// Shows other installs that this install uses a layout.
#[derive(Debug, Clone)]
pub struct InUseMark {
    access: LayoutAccess,
    install: Install,
    pauses: Pauses,
}

/// The reason that this install may not change the layout.
#[derive(Debug)]
#[non_exhaustive]
pub enum InUseMarkError {
    /// This other install uses the layout now.
    Taken(Install),
    /// The mark is gone or damaged. Another install may have used the layout
    /// while this computer was asleep.
    Gone,
    /// The mark could not be read or written.
    File(AccessError),
}

impl InUseMark {
    /// Returns the mark of `install`. [`take`](Self::take) writes the file.
    pub fn new(access: LayoutAccess, install: Install) -> Self {
        Self {
            access,
            install,
            pauses: PAUSES,
        }
    }

    /// Finds out if another install uses the layout. If another install left a
    /// mark, this call watches the mark for up to 25 seconds. If there is no
    /// mark, this call waits three seconds.
    ///
    /// # Errors
    ///
    /// Returns [`InUseMarkError::File`] if the mark cannot be read.
    pub fn other_install(&self) -> Result<Option<Install>, InUseMarkError> {
        let start = Instant::now();
        let mut last = None;

        loop {
            let found = self.read()?;

            if found.as_ref().is_some_and(|mark| self.is_own(mark)) {
                return Ok(None);
            }

            if let (Some(last), Some(found)) = (&last, &found)
                && last != found
            {
                return Ok(Some(found.install.clone()));
            }

            last = found.or(last);

            let longest = match last {
                Some(_) => self.pauses.without_change,
                None => self.pauses.until_visible,
            };

            if start.elapsed() >= longest {
                return Ok(None);
            }

            wait(self.pauses.between_looks);
        }
    }

    /// Takes the layout for this install. This call waits three seconds. If
    /// [`other_install`](Self::other_install) finds an install, a person has to
    /// decide to move the layout first.
    ///
    /// # Errors
    ///
    /// Returns [`InUseMarkError::Taken`] if another install wrote its mark
    /// during these three seconds. If a person wanted to move the layout, call
    /// this function again. Returns [`InUseMarkError::Gone`] if the mark was
    /// removed during that time. Returns [`InUseMarkError::File`] if the mark
    /// cannot be written.
    pub fn take(&self) -> Result<(), InUseMarkError> {
        self.access.make_extras_folder()?;
        self.write()?;
        // The other install may have looked at its own mark a moment before
        // this write. That install then writes its mark once more.
        wait(self.pauses.until_visible);
        self.check()
    }

    /// Takes the layout as [`take`](Self::take) does. Call [`read`](Self::read)
    /// before a long task, and pass the answer as `last` afterward. This call
    /// then finds out if another install took the layout meanwhile.
    ///
    /// # Errors
    ///
    /// Returns [`InUseMarkError::Taken`] if the folder has a new mark of
    /// another install. Otherwise this function returns the errors of
    /// [`take`](Self::take).
    pub fn take_if_unchanged(&self, last: Option<&Mark>) -> Result<(), InUseMarkError> {
        let start = Instant::now();

        // The other install can be writing its mark at this moment.
        let found = loop {
            let found = self.read()?;

            if found.is_some() || start.elapsed() >= self.pauses.until_visible {
                break found;
            }

            wait(self.pauses.between_looks);
        };

        match found {
            Some(mark) if Some(&mark) != last && !self.is_own(&mark) => {
                Err(InUseMarkError::Taken(mark.install))
            }
            _ => self.take(),
        }
    }

    /// Checks that this install still has the layout. Call this before each
    /// save.
    ///
    /// # Errors
    ///
    /// Returns [`InUseMarkError::Taken`] if another install took the layout.
    /// Returns [`InUseMarkError::Gone`] if the mark is missing or damaged. The
    /// caller then opens the layout again from the start. Returns
    /// [`InUseMarkError::File`] if the mark cannot be read.
    pub fn check(&self) -> Result<(), InUseMarkError> {
        let mark = self.read()?.ok_or(InUseMarkError::Gone)?;

        if !self.is_own(&mark) {
            return Err(InUseMarkError::Taken(mark.install));
        }

        Ok(())
    }

    /// Shows other installs that this install still uses the layout. Call this
    /// every [`TIME_BETWEEN_REFRESHES`].
    ///
    /// # Errors
    ///
    /// Returns the errors of [`check`](Self::check). Returns
    /// [`InUseMarkError::File`] if the mark cannot be written.
    pub fn refresh(&self) -> Result<(), InUseMarkError> {
        self.check()?;
        self.write()
    }

    /// Removes the mark when Dispatch-R quits. If another install took the
    /// layout, that install keeps its mark.
    ///
    /// # Errors
    ///
    /// Returns [`InUseMarkError::File`] if the mark cannot be read or removed.
    pub fn remove(&self) -> Result<(), InUseMarkError> {
        match self.check() {
            Err(InUseMarkError::Taken(_) | InUseMarkError::Gone) => return Ok(()),
            answer => answer?,
        }

        // If another install takes the layout right now, this line can remove
        // its mark. That install then gets `Gone` and opens the layout again.
        Ok(self.access.remove(&self.file())?)
    }

    fn is_own(&self, mark: &Mark) -> bool {
        mark.install.id == self.install.id
    }

    fn file(&self) -> PathBuf {
        self.access.extras_folder().join(FILE_NAME)
    }

    /// Returns the mark that is in the folder now. A damaged mark counts as
    /// missing, because another install may be writing it.
    ///
    /// # Errors
    ///
    /// Returns [`InUseMarkError::File`] if the mark cannot be read.
    pub fn read(&self) -> Result<Option<Mark>, InUseMarkError> {
        let contents = self.access.read_latest(&self.file())?;
        Ok(contents.and_then(|contents| serde_json::from_slice(&contents).ok()))
    }

    fn write(&self) -> Result<(), InUseMarkError> {
        let unwritable = |error| AccessError::Unwritable(self.file(), error);
        let number = getrandom::u64().map_err(|error| unwritable(error.into()))?;
        let mark = Mark {
            install: self.install.clone(),
            refresh: format!("{number:016x}"),
        };
        let text = serde_json::to_vec(&mark).map_err(|error| unwritable(error.into()))?;
        Ok(self.access.write_in_place(&self.file(), &text)?)
    }
}

impl From<AccessError> for InUseMarkError {
    fn from(error: AccessError) -> Self {
        Self::File(error)
    }
}

impl fmt::Display for InUseMarkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Taken(install) => write!(f, "{} uses this layout now", install.name),
            Self::Gone => write!(f, "the in-use mark in the layout's folder is gone"),
            Self::File(error) => write!(f, "the in-use mark cannot be used: {error}"),
        }
    }
}

impl error::Error for InUseMarkError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Taken(_) | Self::Gone => None,
            Self::File(error) => Some(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;
    use std::path::Path;
    use std::thread;
    use std::time::{Duration, Instant};

    use tempfile::tempdir;

    use super::{InUseMark, InUseMarkError, Install, Pauses};
    use crate::layout_access::LayoutAccess;
    use crate::mark_file::wait;

    type TestResult = Result<(), Box<dyn Error>>;

    const PAUSES: Pauses = Pauses {
        between_looks: Duration::from_millis(20),
        until_visible: Duration::from_millis(500),
        without_change: Duration::from_secs(10),
    };

    fn install(layout: &Path, name: &str) -> InUseMark {
        let install = Install {
            id: format!("ID of {name}"),
            name: name.to_owned(),
        };
        let mut mark = InUseMark::new(LayoutAccess::new(layout.to_owned(), Vec::new()), install);
        mark.pauses = PAUSES;
        mark
    }

    fn name_of_other(mark: &InUseMark) -> Result<Option<String>, InUseMarkError> {
        Ok(mark.other_install()?.map(|install| install.name))
    }

    #[test]
    fn each_start_has_a_new_id() -> TestResult {
        let first = Install::new("Laptop".to_owned())?;
        let second = Install::new("Laptop".to_owned())?;
        assert_ne!(first.id, second.id);
        Ok(())
    }

    #[test]
    fn a_second_install_finds_the_first_one_at_work() -> TestResult {
        let layout = tempdir()?;
        let first = install(layout.path(), "Shop computer");
        let second = install(layout.path(), "Laptop");
        first.take()?;
        let watching = thread::spawn(move || name_of_other(&second));

        while !watching.is_finished() {
            first.refresh()?;
            wait(Duration::from_millis(100));
        }

        let answer = watching.join().unwrap()?;
        assert_eq!(answer.as_deref(), Some("Shop computer"));
        Ok(())
    }

    #[test]
    fn a_layout_without_a_mark_is_free_after_a_short_time() -> TestResult {
        let layout = tempdir()?;
        let start = Instant::now();
        assert_eq!(name_of_other(&install(layout.path(), "Laptop"))?, None);
        let waited = start.elapsed();
        assert!(waited >= PAUSES.until_visible && waited < PAUSES.without_change);
        assert_eq!(fs::read_dir(layout.path())?.count(), 0);
        Ok(())
    }

    // The first install lost its power and could not remove its mark.
    #[test]
    fn a_mark_that_stays_the_same_is_old() -> TestResult {
        let layout = tempdir()?;
        install(layout.path(), "Shop computer").take()?;
        let mut second = install(layout.path(), "Laptop");
        second.pauses.without_change = Duration::from_secs(2);
        let start = Instant::now();
        assert_eq!(name_of_other(&second)?, None);
        assert!(start.elapsed() >= second.pauses.without_change);
        Ok(())
    }

    #[test]
    fn an_install_does_not_wait_for_its_own_mark() -> TestResult {
        let layout = tempdir()?;
        let mark = install(layout.path(), "Laptop");
        mark.take()?;
        let start = Instant::now();
        assert_eq!(name_of_other(&mark)?, None);
        assert!(start.elapsed() < PAUSES.until_visible);
        Ok(())
    }

    // The first install finds a file that is empty for a moment.
    #[test]
    fn a_mark_that_appears_late_is_watched() -> TestResult {
        let layout = tempdir()?;
        let first = install(layout.path(), "Shop computer");
        first.take()?;
        fs::write(first.file(), "")?;
        let second = install(layout.path(), "Laptop");
        let watching = thread::spawn(move || name_of_other(&second));
        wait(PAUSES.between_looks);

        while !watching.is_finished() {
            first.write()?;
            wait(PAUSES.between_looks);
        }

        let answer = watching.join().unwrap()?;
        assert_eq!(answer.as_deref(), Some("Shop computer"));
        Ok(())
    }

    #[test]
    fn the_first_install_loses_a_layout_that_a_person_moved() -> TestResult {
        let layout = tempdir()?;
        let first = install(layout.path(), "Shop computer");
        let second = install(layout.path(), "Laptop");
        first.take()?;
        first.refresh()?;
        second.take()?;

        for answer in [first.check(), first.refresh()] {
            let error = answer.unwrap_err();
            assert!(matches!(error, InUseMarkError::Taken(_)), "{error:?}");
            assert!(error.to_string().contains("Laptop"), "{error}");
        }

        first.remove()?;
        second.check()?;
        Ok(())
    }

    // The first install checked its mark right before the second install wrote.
    #[test]
    fn a_take_fails_if_the_first_install_writes_once_more() -> TestResult {
        let layout = tempdir()?;
        let first = install(layout.path(), "Shop computer");
        let second = install(layout.path(), "Laptop");
        first.take()?;
        let taking = thread::spawn(move || second.take());

        let start = Instant::now();

        while !matches!(first.check(), Err(InUseMarkError::Taken(_))) {
            assert!(start.elapsed() < Duration::from_secs(10));
            wait(PAUSES.between_looks);
        }

        first.write()?;
        let answer = taking.join().unwrap();
        assert!(
            matches!(answer, Err(InUseMarkError::Taken(_))),
            "{answer:?}"
        );
        first.check()?;
        Ok(())
    }

    #[test]
    fn a_layout_that_another_install_took_meanwhile_is_not_taken() -> TestResult {
        let layout = tempdir()?;
        let first = install(layout.path(), "Shop computer");
        let second = install(layout.path(), "Laptop");
        assert_eq!(second.read()?, None);
        first.take()?;
        let answer = second.take_if_unchanged(None);
        assert!(
            matches!(answer, Err(InUseMarkError::Taken(_))),
            "{answer:?}"
        );
        first.check()?;

        let old = second.read()?;
        first.refresh()?;
        let answer = second.take_if_unchanged(old.as_ref());
        assert!(
            matches!(answer, Err(InUseMarkError::Taken(_))),
            "{answer:?}"
        );

        let old = second.read()?;
        second.take_if_unchanged(old.as_ref())?;
        second.take_if_unchanged(None)?;
        Ok(())
    }

    #[test]
    fn a_layout_without_a_mark_is_taken_after_a_short_time() -> TestResult {
        let layout = tempdir()?;
        let mark = install(layout.path(), "Laptop");
        let other = mark.clone();
        let start = Instant::now();
        let taking = thread::spawn(move || other.take_if_unchanged(None));

        while !taking.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(10));
            wait(PAUSES.between_looks);
        }

        taking.join().unwrap()?;
        mark.check()?;
        Ok(())
    }

    // The second install finds an empty file, because the first install is
    // writing its mark.
    #[test]
    fn a_mark_that_appears_late_stops_the_second_install() -> TestResult {
        let layout = tempdir()?;
        let first = install(layout.path(), "Shop computer");
        let second = install(layout.path(), "Laptop");
        first.take()?;
        fs::write(first.file(), "")?;
        let taking = thread::spawn(move || second.take_if_unchanged(None));
        wait(PAUSES.between_looks);
        assert_eq!(first.read()?, None);
        first.write()?;
        let answer = taking.join().unwrap();
        assert!(
            matches!(answer, Err(InUseMarkError::Taken(_))),
            "{answer:?}"
        );
        first.check()?;
        Ok(())
    }

    // A layout can come from a stranger. The mark can then be a link to a
    // device that never ends.
    #[cfg(unix)]
    #[test]
    fn a_mark_that_is_a_device_is_not_read() -> TestResult {
        let layout = tempdir()?;
        let mark = install(layout.path(), "Laptop");
        fs::create_dir(layout.path().join("dispatch-r"))?;
        std::os::unix::fs::symlink("/dev/null", mark.file())?;
        let answer = mark.other_install();
        assert!(matches!(answer, Err(InUseMarkError::File(_))), "{answer:?}");
        Ok(())
    }

    #[test]
    fn a_missing_mark_is_not_made_again() -> TestResult {
        let layout = tempdir()?;
        let mark = install(layout.path(), "Laptop");
        mark.take()?;
        mark.remove()?;
        assert!(!mark.file().exists());
        let answer = mark.refresh();
        assert!(matches!(answer, Err(InUseMarkError::Gone)), "{answer:?}");
        assert!(!mark.file().exists());
        mark.remove()?;
        Ok(())
    }

    // If a network share is not connected, the layout's folder can be missing.
    #[test]
    fn a_missing_layout_folder_is_an_error() -> TestResult {
        let layout = tempdir()?;
        let missing = layout.path().join("club");
        let error = install(&missing, "Laptop").take().unwrap_err();
        assert!(matches!(error, InUseMarkError::File(_)), "{error:?}");
        assert!(error.source().is_some());
        assert!(!missing.exists());
        Ok(())
    }
}
