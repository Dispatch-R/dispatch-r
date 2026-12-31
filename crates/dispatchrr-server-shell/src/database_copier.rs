//! Copies a layout's database into the layout's folder five seconds after each
//! change. When Dispatch-R quits, the copier copies the changes that have no
//! copy yet. The copier runs on its own thread. If a network drive takes a
//! minute to answer, the server can still save changes during that minute. See
//! section 7 of `docs/architecture/0007-saving-changes-to-a-layout.md` for the
//! rules.
//!
//! After each copy, the copier writes the save mark of the copy into the note
//! about the layout's folder. See [`known_layouts`](crate::known_layouts) for
//! the note. The note also has the time of the last contact with the folder. If
//! nobody changes the layout, the copier updates this time every five minutes.
//! If the last copy is no longer in the folder, the time stays as it is.
//!
//! The copier calls the `check` of its caller before each copy and before each
//! update of the time. The check has to return an error in these cases:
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

use std::error::Error;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{io, mem};

use dispatchrr_core::{PermanentId, PermanentIdMaker};
use dispatchrr_layout_data::{CopyError, LayoutDatabase, SaveMark};
use time::UtcDateTime;

use crate::backup_report::BackupReport;
use crate::backups::backup_folder;
use crate::database_copy::{
    DatabaseCopyError, copy_database, delete_old_backups, newest_copy_number, write_database_copy,
};
use crate::known_layouts::KnownLayout;
use crate::layout_access::LayoutAccess;

const THREAD_STOPPED: &str = "the thread that copies the database stopped";

/// The reason that a layout could not be opened, or that the copier could not
/// write a new copy or remove an old one.
pub type Problem = Box<dyn Error + Send + Sync>;

/// How long the copier waits before each copy and each update of the time.
#[derive(Debug, Clone, Copy)]
pub struct Pauses {
    /// The time after a change. Changes that follow in this time go into the
    /// same copy.
    pub after_change: Duration,
    /// The time after a failed copy, or after the folder could not be reached.
    pub after_failure: Duration,
    /// If nobody changes the layout, the copier waits this long before it
    /// updates the time of the last contact.
    pub between_contacts: Duration,
}

impl Default for Pauses {
    fn default() -> Self {
        Self {
            after_change: Duration::from_secs(5),
            after_failure: Duration::from_secs(60),
            // After a file server loses its power, `open_layout` looks at the
            // 10 minutes before the last contact. If this pause were longer,
            // `open_layout` would look at the wrong 10 minutes.
            between_contacts: Duration::from_secs(300),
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
    /// The note about the layout's folder.
    pub known: KnownLayout,
    /// This file is in the data folder. The copier copies the database into
    /// this file first. After each copy, the copier deletes the file.
    pub temporary_file: PathBuf,
    /// Makes the ID of each backup folder. Start this maker with a random
    /// number of its own.
    pub ids: PermanentIdMaker,
    /// How long the copier waits before each copy and each update of the time.
    pub pauses: Pauses,
    /// The web page reads this report. It shows whether the copies fail.
    pub report: BackupReport,
}

// What the server asks of a running copier.
#[derive(Debug, Clone, Copy)]
enum Request {
    CopyChange,
    TryAgainNow,
}

/// A copier that is at work. Before Dispatch-R quits, call
/// [`finish`](Self::finish).
#[derive(Debug)]
pub struct RunningCopier {
    requests: Sender<Request>,
    thread: JoinHandle<Result<(), Problem>>,
}

impl RunningCopier {
    /// Asks for a copy. Call this function after each save. It returns at once.
    pub fn database_changed(&self) {
        self.send(Request::CopyChange);
    }

    /// Asks for a new try at once if the last copy failed. If every change has
    /// a copy, the copier makes no new copy. This function returns at once.
    pub fn try_again_now(&self) {
        self.send(Request::TryAgainNow);
    }

    fn send(&self, request: Request) {
        if self.requests.send(request).is_err() {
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
        drop(self.requests);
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
        let (requests, new_requests) = channel();
        let thread = thread::Builder::new().name("database copy".to_owned());
        let thread = thread.spawn(move || self.copy_until_finished(&new_requests, check))?;
        Ok(RunningCopier { requests, thread })
    }

    fn copy_until_finished(
        mut self,
        requests: &Receiver<Request>,
        check: impl Fn() -> Result<(), Problem>,
    ) -> Result<(), Problem> {
        let mut pause = self.pauses.after_change;
        let mut logged = Logged::Nothing;

        loop {
            let is_last = finishes_within(requests, pause);
            // This try answers every request that has already arrived.
            requests.try_iter().for_each(drop);
            let answer = check().and_then(|()| self.make_copy());

            log_answer(&answer, &mut logged);

            match &answer {
                Ok(_) => self.report.worked(),
                Err(problem) => {
                    self.report
                        .copy_failed(problem, &self.access, self.known.last_contact());
                }
            }

            if is_last {
                return answer.map(drop);
            }

            if answer.is_err() {
                pause = self.pauses.after_failure;
                continue;
            }

            pause = match self.wait_for_change(requests, &check, &mut logged) {
                Some(Request::CopyChange) => self.pauses.after_change,
                Some(Request::TryAgainNow) => Duration::ZERO,
                None => return Ok(()),
            };
        }
    }

    // Returns the request that needs a new copy. Returns `None` if someone
    // calls `finish`.
    fn wait_for_change(
        &mut self,
        requests: &Receiver<Request>,
        check: impl Fn() -> Result<(), Problem>,
        logged: &mut Logged,
    ) -> Option<Request> {
        let last_copy = newest_copy_number(&self.access).ok();

        loop {
            // After a failure, the next check is also the next try.
            let pause = if self.report.has_failure() {
                self.pauses.between_contacts.min(self.pauses.after_failure)
            } else {
                self.pauses.between_contacts
            };

            match requests.recv_timeout(pause) {
                Ok(Request::CopyChange) => return Some(Request::CopyChange),
                // The last copy may be lost. A new copy replaces it.
                Ok(Request::TryAgainNow) if self.report.has_failure() => {
                    return Some(Request::TryAgainNow);
                }
                Err(RecvTimeoutError::Disconnected) => return None,
                Ok(Request::TryAgainNow) | Err(RecvTimeoutError::Timeout) => {}
            }

            let answer = check().and_then(|()| self.update_last_contact(last_copy));

            match &answer {
                Ok(_) => self.report.worked(),
                Err(problem) => {
                    let last_contact = self.known.last_contact();
                    self.report
                        .report_problem(problem, &self.access, last_contact);
                }
            }

            // A good answer must not hide a problem with an old copy.
            if answer.is_err() || *logged == Logged::NewCopy {
                log_answer(&answer, logged);
            }
        }
    }

    // A file server that loses its power can come back without the last copy.
    // The time in the note then has to stay as it was. With a newer time, the
    // next start would ask a person about the folder.
    fn update_last_contact(&mut self, last_copy: Option<u32>) -> Result<Option<Problem>, Problem> {
        if Some(newest_copy_number(&self.access)?) != last_copy {
            return Err("the last copy of the database is not in the layout's folder".into());
        }

        self.known.set_last_contact(UtcDateTime::now())?;
        Ok(None)
    }

    // Returns an error if the new copy is not in the layout's folder. If the
    // new copy is there and a later step fails, the result is `Ok` with the
    // problem. A later step writes the note, or moves or deletes an old copy.
    // The copier does not make the copy again.
    fn make_copy(&mut self) -> Result<Option<Problem>, Problem> {
        let newest = newest_copy_number(&self.access)?;
        let now = UtcDateTime::now();
        let save = new_id(&mut self.ids, now)?;
        let backups = backup_folder(&self.access, now, save)?;

        // If the server panics during a save, SQLite takes back the whole save.
        // The copier can still copy the database after that.
        let mut database = self.database.lock().unwrap_or_else(PoisonError::into_inner);
        let mark = database.save_mark().map_err(CopyError::from);
        let mark = mark.map_err(DatabaseCopyError::from)?;
        let copy = copy_database(&mut database, &self.temporary_file, newest)?;
        drop(database);

        let older_copy = match write_database_copy(&self.access, &copy, &backups) {
            Err(problem @ DatabaseCopyError::OlderCopy(_)) => Some(problem.into()),
            answer => answer.map(|_| None)?,
        };

        if let Err(error) = self.change_note(mark, now) {
            return Ok(Some(error.into()));
        }

        if older_copy.is_some() {
            return Ok(older_copy);
        }

        let deleted = delete_old_backups(&self.access, now);
        Ok(deleted.err().map(Problem::from))
    }

    fn change_note(&mut self, mark: Option<SaveMark>, now: UtcDateTime) -> io::Result<()> {
        self.known.set_last_contact(now)?;
        mark.map_or(Ok(()), |mark| self.known.set_mark_of_last_copy(mark))
    }
}

/// Makes the next permanent ID.
///
/// # Errors
///
/// Returns an error if the clock of the computer shows an impossible time.
pub fn new_id(ids: &mut PermanentIdMaker, now: UtcDateTime) -> Result<PermanentId, Problem> {
    let micros = (now - UtcDateTime::UNIX_EPOCH).whole_microseconds();
    Ok(ids.make(micros.try_into()?)?)
}

// Returns true if someone calls `finish` before the pause ends. A request for a
// new try ends the pause early.
fn finishes_within(requests: &Receiver<Request>, pause: Duration) -> bool {
    let start = Instant::now();

    loop {
        match requests.recv_timeout(pause.saturating_sub(start.elapsed())) {
            Ok(Request::CopyChange) => {}
            Ok(Request::TryAgainNow) | Err(RecvTimeoutError::Timeout) => return false,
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
    DamagedDatabase,
}

fn log_answer(answer: &Result<Option<Problem>, Problem>, logged: &mut Logged) {
    if let Some(line) = new_log_line(answer, logged) {
        tracing::warn!("{line}");
    }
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
        Err(problem) if is_damage(problem) => (
            Logged::DamagedDatabase,
            format!(
                "{problem}. If the layout's folder has a good copy, Dispatch-R repairs the database at its next start"
            ),
        ),
        Err(problem) => (Logged::NewCopy, problem.to_string()),
    };

    let last = mem::replace(logged, current);
    (last != current).then_some(line)
}

fn is_damage(problem: &Problem) -> bool {
    matches!(problem.downcast_ref(), Some(DatabaseCopyError::Database(error)) if error.is_damage())
}

#[cfg(test)]
mod tests {
    use dispatchrr_layout_data::CopyError;

    use super::{Logged, new_log_line};
    use crate::database_copy::DatabaseCopyError;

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

    // The page sends a person to the log if the database is damaged.
    #[test]
    fn the_log_names_damage_after_another_problem() {
        let mut logged = Logged::NewCopy;
        let damage = CopyError::Damaged("a bad row".to_owned());
        let answer = Err(DatabaseCopyError::Database(damage).into());
        let line = new_log_line(&answer, &mut logged).unwrap();
        assert!(line.contains("is damaged: a bad row. If"), "{line}");
        assert!(line.ends_with("repairs the database at its next start"));
        assert_eq!(new_log_line(&answer, &mut logged), None);
    }
}
