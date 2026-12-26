//! Finds out if another running Dispatch-R uses the same data folder.
//!
//! If the folder is on a disk of this computer, the program locks a file in it.
//! A second program on this computer is then refused at once. Some network
//! shares do not pass a lock on to other computers. A lock is also lost if the
//! file server starts again. Crates such as `fd-lock`
//! (<https://crates.io/crates/fd-lock>) use the same type of lock.
//!
//! Programs on other computers look at the mark. The mark is a small file with
//! the number of the program that uses the folder. A starting program adds its
//! own number to ask for the folder. The running program looks at the mark
//! every second. To answer, the running program removes the added number. See
//! section 7 of `docs/architecture/0007-saving-changes-to-a-layout.md` for the
//! rules.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{error, fmt, thread};

#[cfg(target_os = "linux")]
use rustix::fs::{Advice, fadvise};
use serde::{Deserialize, Serialize};

use crate::data_folder::DataFolderPlace;

const FILE_NAME: &str = "running.json";
const LOCK_NAME: &str = "running.lock";
const TIME_BETWEEN_LOOKS: Duration = Duration::from_secs(1);
// Linux can show a change on a network share a second late. The running program
// then needs up to a second to look, and the answer can be a second late too.
//
// TODO: Try this time with a real file server, with NFS, and with Windows and a
// Mac. If a share needs more time, two programs can use the same data folder.
const TIME_TO_ANSWER: Duration = Duration::from_secs(5);

// No program gets this number.
const NOBODY: &str = "0000000000000000";

#[derive(Debug, Serialize, Deserialize)]
struct Mark {
    // The program that uses the data folder.
    owner: String,
    owner_is_on: Computer,
    // The starting program that waits for an answer.
    asking: String,
}

// `host` and `away` have the same length. See `write` for the reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Computer {
    // This computer has the data folder on its own disk.
    Host,
    // This computer may use the data folder through a network share.
    Away,
}

/// Shows that this program uses a data folder.
#[derive(Debug)]
pub struct RunningMark {
    file: PathBuf,
    // Each start of Dispatch-R picks a new random number.
    program: String,
    computer: Computer,
    // The lock ends when this file is closed.
    _lock: Option<File>,
}

/// The reason that this program may not use a data folder.
#[derive(Debug)]
#[non_exhaustive]
pub enum RunningMarkError {
    /// Another running Dispatch-R uses the data folder.
    InUse,
    /// The files of the mark could not be used.
    File(io::Error),
}

impl RunningMark {
    /// Takes the data folder for this program. If another computer may use the
    /// folder, this call asks and waits five seconds for an answer.
    ///
    /// # Errors
    ///
    /// Returns [`RunningMarkError::InUse`] if another program uses the folder.
    /// Returns [`RunningMarkError::File`] if the files of the mark cannot be
    /// used.
    pub fn claim(data_folder: &Path) -> Result<Self, RunningMarkError> {
        let computer = match DataFolderPlace::of(data_folder) {
            Ok(DataFolderPlace::ThisComputer) => Computer::Host,
            Ok(DataFolderPlace::NetworkShare | DataFolderPlace::Unknown) | Err(_) => Computer::Away,
        };

        Self::claim_from(data_folder, computer)
    }

    fn claim_from(data_folder: &Path, computer: Computer) -> Result<Self, RunningMarkError> {
        let is_host = computer == Computer::Host;
        let mark = Self {
            file: data_folder.join(FILE_NAME),
            program: format!("{:016x}", getrandom::u64().map_err(io::Error::from)?),
            computer,
            _lock: is_host.then(|| lock(data_folder)).transpose()?,
        };
        let last = mark.read_last()?;

        // This program got the lock. If the last program ran on this computer,
        // that program has stopped.
        if !is_host || last.owner_is_on == Computer::Away {
            mark.ask(last)?;
        }

        mark.take()?;
        Ok(mark)
    }

    fn ask(&self, last: Mark) -> Result<(), RunningMarkError> {
        let asking = self.program.clone();
        self.write(&Mark { asking, ..last })?;
        tracing::info!(
            "waiting five seconds to find out if another Dispatch-R uses the data folder"
        );
        wait(TIME_TO_ANSWER);

        if self.read()?.asking != self.program {
            return Err(RunningMarkError::InUse);
        }

        Ok(())
    }

    fn take(&self) -> Result<(), RunningMarkError> {
        self.write(&Mark {
            owner: self.program.clone(),
            owner_is_on: self.computer,
            asking: NOBODY.to_owned(),
        })
    }

    /// Checks that the data folder still belongs to this program. If a starting
    /// program is asking, this call answers it. Call this before each save.
    ///
    /// # Errors
    ///
    /// Returns [`RunningMarkError::InUse`] if another program has taken the
    /// folder. A program can lose the folder while its computer is asleep.
    /// Returns [`RunningMarkError::File`] if the mark cannot be read or
    /// written.
    pub fn check(&self) -> Result<(), RunningMarkError> {
        let found = self.read()?;

        if found.owner != self.program {
            return Err(RunningMarkError::InUse);
        }

        if found.asking == NOBODY {
            return Ok(());
        }

        self.take()
    }

    /// Starts a thread that checks the mark every second. If another program
    /// takes the folder, the thread logs an error and ends.
    ///
    /// # Errors
    ///
    /// Returns an error if the thread cannot be started.
    pub fn keep_checking(self) -> io::Result<()> {
        let thread = thread::Builder::new().name("running mark".to_owned());
        thread.spawn(move || self.check_until_taken())?;
        Ok(())
    }

    fn check_until_taken(&self) {
        let mut logged = false;

        loop {
            wait(TIME_BETWEEN_LOOKS);

            let Some(problem) = self.new_problem(&mut logged) else {
                continue;
            };

            tracing::error!("{problem}");

            if matches!(problem, RunningMarkError::InUse) {
                return;
            }
        }
    }

    // If the share is out of reach for an hour, the log gets only one line.
    fn new_problem(&self, logged: &mut bool) -> Option<RunningMarkError> {
        let problem = self.check().err();
        let is_new = problem.is_some() && !*logged;
        *logged = problem.is_some();
        problem.filter(|problem| is_new || matches!(problem, RunningMarkError::InUse))
    }

    // If the mark is missing or damaged, nobody owns the folder.
    fn read_last(&self) -> Result<Mark, RunningMarkError> {
        match self.read() {
            Err(RunningMarkError::File(error)) if is_no_mark(&error) => Ok(Mark {
                owner: NOBODY.to_owned(),
                owner_is_on: Computer::Host,
                asking: NOBODY.to_owned(),
            }),
            answer => answer,
        }
    }

    fn read(&self) -> Result<Mark, RunningMarkError> {
        let file = File::open(&self.file)?;
        #[cfg(target_os = "linux")]
        drop_cached_copy(&file)?;
        let text = io::read_to_string(file)?;
        Ok(serde_json::from_str(&text).map_err(io::Error::from)?)
    }

    // Dispatch-R saves most files under a temporary name and then renames them.
    // A new mark is written into the same file. If the mark were renamed, a
    // Linux computer could keep reading its cached copy of the earlier file.
    // Another program can read the file at any moment. Every mark has the same
    // length, so the file does not have to be emptied first.
    fn write(&self, mark: &Mark) -> Result<(), RunningMarkError> {
        let text = serde_json::to_vec(mark).map_err(io::Error::from)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&self.file)?;
        file.write_all(&text)?;
        file.set_len(text.len().try_into().map_err(io::Error::other)?)?;
        Ok(file.sync_all()?)
    }
}

// A program on the file server itself can also change the mark. A Linux
// computer that uses the share does not find out about that change. Without
// this call, Linux keeps returning the cached copy.
//
// TODO: Find out if Windows and Macs need a call like this one too. Without
// that call, two programs could use the same data folder.
#[cfg(target_os = "linux")]
fn drop_cached_copy(file: &File) -> io::Result<()> {
    Ok(fadvise(file, 0, None, Advice::DontNeed)?)
}

// On Windows, other programs cannot read a locked file. For that reason, the
// mark itself is not locked.
fn lock(data_folder: &Path) -> Result<File, RunningMarkError> {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(data_folder.join(LOCK_NAME))?;

    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(RunningMarkError::InUse),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn is_no_mark(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::NotFound | ErrorKind::InvalidData | ErrorKind::UnexpectedEof
    )
}

#[expect(
    clippy::disallowed_methods,
    reason = "a network share does not always report a change to a file"
)]
fn wait(time: Duration) {
    thread::sleep(time);
}

impl From<io::Error> for RunningMarkError {
    fn from(error: io::Error) -> Self {
        Self::File(error)
    }
}

impl fmt::Display for RunningMarkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InUse => write!(
                f,
                "another running Dispatch-R uses this data folder; close that one first"
            ),
            Self::File(error) => write!(
                f,
                "Dispatch-R cannot use its files in the data folder ({error}). Dispatch-R saves nothing"
            ),
        }
    }
}

impl error::Error for RunningMarkError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::InUse => None,
            Self::File(error) => Some(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;
    use std::time::Instant;

    use tempfile::{TempDir, tempdir};

    use super::Computer::{Away, Host};
    use super::{Computer, Mark, NOBODY, RunningMark, RunningMarkError, TIME_TO_ANSWER};

    type TestResult = Result<(), Box<dyn Error>>;

    fn mark(folder: &TempDir, program: &str) -> RunningMark {
        RunningMark {
            file: folder.path().join("running.json"),
            program: program.to_owned(),
            computer: Away,
            _lock: None,
        }
    }

    fn is_refused(answer: &Result<RunningMark, RunningMarkError>) -> bool {
        matches!(answer, Err(RunningMarkError::InUse))
    }

    #[test]
    fn a_starting_program_is_refused_if_a_running_program_answers() -> TestResult {
        for (running, starting) in [(Away, Away), (Host, Away), (Away, Host)] {
            let folder = tempdir()?;
            RunningMark::claim_from(folder.path(), running)?.keep_checking()?;
            let answer = RunningMark::claim_from(folder.path(), starting);
            assert!(is_refused(&answer), "{running:?}, {starting:?}");
        }

        Ok(())
    }

    // The last program has stopped. Nobody answers.
    #[test]
    fn a_program_waits_only_if_the_last_program_can_be_on_another_computer() -> TestResult {
        let cases: [(Option<Computer>, Computer, bool); 5] = [
            (None, Host, false),
            (Some(Host), Host, false),
            (Some(Away), Host, true),
            (Some(Host), Away, true),
            (None, Away, true),
        ];

        for (last, starting, waits) in cases {
            let folder = tempdir()?;

            if let Some(last) = last {
                drop(RunningMark::claim_from(folder.path(), last)?);
            }

            let start = Instant::now();
            RunningMark::claim_from(folder.path(), starting)?.check()?;
            let waited = start.elapsed() >= TIME_TO_ANSWER;
            assert_eq!(waited, waits, "{last:?}, {starting:?}");
        }

        Ok(())
    }

    // The second program took the folder while the first program was asleep.
    // The first program wakes up when a third program asks for the folder.
    #[test]
    fn a_program_that_lost_the_folder_never_answers() -> TestResult {
        let folder = tempdir()?;
        let first = mark(&folder, "1111111111111111");
        let second = mark(&folder, "2222222222222222");
        second.write(&Mark {
            owner: second.program.clone(),
            owner_is_on: Away,
            asking: "3333333333333333".to_owned(),
        })?;
        let answer = first.check();
        assert!(matches!(answer, Err(RunningMarkError::InUse)), "{answer:?}");
        second.check()?;
        assert_eq!(second.read()?.asking, NOBODY);
        Ok(())
    }

    // If the folder has no mark, a program takes it at once. If the mark cannot
    // be read, another program may still use the folder.
    #[test]
    fn a_mark_that_cannot_be_read_does_not_count_as_missing() -> TestResult {
        let folder = tempdir()?;
        let mark = mark(&folder, "1111111111111111");
        mark.read_last()?;
        fs::create_dir(&mark.file)?;
        assert!(mark.read_last().is_err());
        Ok(())
    }

    #[test]
    fn a_mark_replaces_a_longer_file() -> TestResult {
        let folder = tempdir()?;
        let mark = mark(&folder, "1111111111111111");
        fs::write(&mark.file, "x".repeat(1000))?;
        mark.take()?;
        mark.check()?;
        Ok(())
    }

    // A program can read the mark while another program writes it.
    #[test]
    fn every_mark_has_the_same_length() -> TestResult {
        let folder = tempdir()?;
        let mut lengths = Vec::new();

        for computer in [Host, Away] {
            let mut mark = mark(&folder, "1111111111111111");
            mark.computer = computer;
            mark.take()?;
            lengths.push(fs::read(&mark.file)?.len());
        }

        assert_eq!(lengths.first(), lengths.last());
        Ok(())
    }

    #[test]
    fn a_problem_that_lasts_is_logged_once() -> TestResult {
        let folder = tempdir()?;
        let mark = mark(&folder, "1111111111111111");
        mark.take()?;
        let good = fs::read(&mark.file)?;
        let mut logged = false;
        assert!(mark.new_problem(&mut logged).is_none());

        for _ in 0..2 {
            fs::write(&mark.file, "")?;
            assert!(mark.new_problem(&mut logged).is_some());
            assert!(mark.new_problem(&mut logged).is_none());
            fs::write(&mark.file, &good)?;
            assert!(mark.new_problem(&mut logged).is_none());
        }

        Ok(())
    }

    // The thread stops when another program takes the folder.
    #[test]
    fn the_loss_of_the_folder_is_always_logged() -> TestResult {
        let folder = tempdir()?;
        mark(&folder, "2222222222222222").take()?;
        let problem = mark(&folder, "1111111111111111").new_problem(&mut true);
        assert!(
            matches!(problem, Some(RunningMarkError::InUse)),
            "{problem:?}"
        );
        Ok(())
    }
}
