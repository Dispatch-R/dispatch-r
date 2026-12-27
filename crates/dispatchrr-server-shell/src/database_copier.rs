//! Copies a layout's database into the layout's folder five seconds after each
//! change. When Dispatch-R quits, the copier copies the changes that have no
//! copy yet. The copier runs on its own thread. If a network drive takes a
//! minute to answer, the server can still save changes during that minute. See
//! section 7 of `docs/architecture/0007-saving-changes-to-a-layout.md` for the
//! rules.
//!
//! The copier calls the `check` of its caller before each copy. The check has
//! to return an error in these cases:
//!
//! - Another program has taken the data folder or the layout.
//! - The layout is handed over.
//! - The layout's folder does not hold the layout. If a network share is not
//!   connected, the folder can look empty on this computer.
//!
//! [Litestream](https://litestream.io/) is a separate program that copies an
//! SQLite database. It cannot read a database that Dispatch-R has locked, so
//! this project needs its own code. A person would also need Litestream to
//! restore a copy that Litestream made.
//!
//! TODO: start the copier in the server. The server does not open the database
//! yet. The folder of the layout can hold a copy from another install. The
//! server first has to join that copy with its own database. If the copier
//! started earlier, a database without those changes would replace the copy.
//! The check also needs the running mark, and `RunningMark::keep_checking`
//! takes the mark away from its caller.
//!
//! TODO: show on the screen that a copy failed. The copier only writes the
//! reason in the log, and few people read the log.

use std::error::Error;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{io, mem};

use dispatchrr_core::PermanentIdMaker;
use dispatchrr_layout_data::LayoutDatabase;
use time::UtcDateTime;

use crate::backups::backup_folder;
use crate::database_copy::{
    DatabaseCopyError, copy_database, delete_old_backups, newest_copy_number, write_database_copy,
};
use crate::layout_access::LayoutAccess;

const THREAD_STOPPED: &str = "the thread that copies the database stopped";

/// The reason that a layout could not be opened, or that the copier could not
/// write a new copy or remove an old one.
pub type Problem = Box<dyn Error + Send + Sync>;

/// How long the copier waits before it makes a copy.
#[derive(Debug, Clone, Copy)]
pub struct Pauses {
    /// The time after a change. Changes that follow in this time go into the
    /// same copy.
    pub after_change: Duration,
    /// The time after a copy failed.
    pub after_failure: Duration,
}

impl Default for Pauses {
    fn default() -> Self {
        Self {
            after_change: Duration::from_secs(5),
            after_failure: Duration::from_secs(60),
        }
    }
}

/// What the copier needs to copy one layout's database.
#[derive(Debug)]
pub struct DatabaseCopier {
    /// The database that the server saves changes in.
    pub database: Arc<Mutex<LayoutDatabase>>,
    /// The layout's folder.
    pub access: LayoutAccess,
    /// This file is in the data folder. The copier copies the database into
    /// this file first. After each copy, the copier deletes the file.
    pub temporary_file: PathBuf,
    /// Makes the ID of each backup folder. Start this maker with a random
    /// number of its own.
    pub ids: PermanentIdMaker,
    /// How long the copier waits before it makes a copy.
    pub pauses: Pauses,
}

/// A copier that is at work. Before Dispatch-R quits, call
/// [`finish`](Self::finish).
#[derive(Debug)]
pub struct RunningCopier {
    changes: Sender<()>,
    thread: JoinHandle<Result<(), Problem>>,
}

impl RunningCopier {
    /// Asks for a copy. Call this function after each save. It returns at once.
    pub fn database_changed(&self) {
        if self.changes.send(()).is_err() {
            tracing::error!("{THREAD_STOPPED}");
        }
    }

    /// Copies every change that has no copy yet, and stops the copier. If a
    /// network drive does not answer, this function waits for the drive.
    ///
    /// # Errors
    ///
    /// Returns an error if the last copy failed. The changes are still in the
    /// database on this computer.
    pub fn finish(self) -> Result<(), Problem> {
        drop(self.changes);
        let answer = self.thread.join();
        answer.unwrap_or_else(|_| Err(THREAD_STOPPED.into()))
    }
}

impl DatabaseCopier {
    /// Starts the copier. The copier makes its first copy even if nobody
    /// changes the database, because Dispatch-R may have stopped before it
    /// copied the last change. See the top of this module for `check`.
    ///
    /// # Errors
    ///
    /// Returns an error if the thread cannot be started.
    pub fn start(
        self,
        check: impl Fn() -> Result<(), Problem> + Send + 'static,
    ) -> io::Result<RunningCopier> {
        let (changes, new_changes) = channel();
        let thread = thread::Builder::new().name("database copy".to_owned());
        let thread = thread.spawn(move || self.copy_until_finished(&new_changes, check))?;
        Ok(RunningCopier { changes, thread })
    }

    fn copy_until_finished(
        mut self,
        changes: &Receiver<()>,
        check: impl Fn() -> Result<(), Problem>,
    ) -> Result<(), Problem> {
        let mut pause = self.pauses.after_change;
        let mut logged = Logged::Nothing;

        loop {
            let is_last = finishes_within(changes, pause);
            let answer = check().and_then(|()| self.make_copy());

            if let Some(line) = new_log_line(&answer, &mut logged) {
                tracing::warn!("{line}");
            }

            if is_last {
                return answer.map(drop);
            }

            if answer.is_err() {
                pause = self.pauses.after_failure;
                continue;
            }

            if changes.recv().is_err() {
                return Ok(());
            }

            pause = self.pauses.after_change;
        }
    }

    // Returns an error if the new copy is not in the layout's folder. If only
    // an old copy could not be moved or deleted, the result is `Ok` with that
    // problem. The copier then waits for the next change. The new copy is
    // already in the folder, so the copier has nothing to try again.
    fn make_copy(&mut self) -> Result<Option<Problem>, Problem> {
        let newest = newest_copy_number(&self.access)?;
        let now = UtcDateTime::now();
        let micros = (now - UtcDateTime::UNIX_EPOCH).whole_microseconds();
        let save = self.ids.make(micros.try_into()?)?;
        let backups = backup_folder(&self.access, now, save)?;

        // If the server panics during a save, SQLite takes back the whole save.
        // The copier can still copy the database after that.
        let mut database = self.database.lock().unwrap_or_else(PoisonError::into_inner);
        let copy = copy_database(&mut database, &self.temporary_file, newest)?;
        drop(database);

        match write_database_copy(&self.access, &copy, &backups) {
            Err(problem @ DatabaseCopyError::OlderCopy(_)) => return Ok(Some(problem.into())),
            answer => answer?,
        };

        let deleted = delete_old_backups(&self.access, now);
        Ok(deleted.err().map(Problem::from))
    }
}

// Returns true if someone calls `finish` before the pause ends.
fn finishes_within(changes: &Receiver<()>, pause: Duration) -> bool {
    let start = Instant::now();

    loop {
        match changes.recv_timeout(pause.saturating_sub(start.elapsed())) {
            Ok(()) => {}
            Err(RecvTimeoutError::Timeout) => return false,
            Err(RecvTimeoutError::Disconnected) => return true,
        }
    }
}

// The type of the problem that the copier logged last.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Logged {
    Nothing,
    OldCopy,
    NewCopy,
}

// The copier tries a failed copy again every minute. If a share is out of reach
// for an hour, a line for each try would put the same line in the log 60 times.
fn new_log_line(answer: &Result<Option<Problem>, Problem>, logged: &mut Logged) -> Option<String> {
    let (current, line) = match answer {
        Ok(None) => (
            Logged::Nothing,
            "solved: the copies of the database work again".to_owned(),
        ),
        Ok(Some(problem)) => (Logged::OldCopy, problem.to_string()),
        Err(problem) => (Logged::NewCopy, problem.to_string()),
    };

    let last = mem::replace(logged, current);
    (last != current).then_some(line)
}

#[cfg(test)]
mod tests {
    use super::{Logged, new_log_line};

    #[test]
    fn a_problem_is_logged_only_when_it_starts_changes_or_ends() {
        let answers = [
            (Ok(None), None),
            (Ok(Some("old copy".into())), Some("old copy")),
            (Ok(Some("old copy".into())), None),
            (Err("new copy".into()), Some("new copy")),
            (Err("new copy".into()), None),
            (Ok(Some("old copy".into())), Some("old copy")),
            (
                Ok(None),
                Some("solved: the copies of the database work again"),
            ),
            (Ok(None), None),
        ];
        let mut logged = Logged::Nothing;

        for (answer, line) in answers {
            assert_eq!(new_log_line(&answer, &mut logged).as_deref(), line);
        }
    }
}
