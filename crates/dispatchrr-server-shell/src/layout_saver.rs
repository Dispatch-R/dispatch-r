//! Opens the layout's database and copies the changes into the layout's folder,
//! until the program asks this module to stop. The rules are in sections 4, 7,
//! and 8 of `docs/architecture/0007-saving-changes-to-a-layout.md`.
//!
//! The work has its own thread, because a network drive can take a long time to
//! answer. The thread works in this order:
//!
//! 1. Look for another install that uses the layout.
//! 2. Open the database and compare it with the copy in the folder. If the
//!    layout is new to Dispatch-R, make a database for it.
//! 3. Take the in-use mark.
//! 4. Start the copier, and share the database with the rest of the server.
//!
//! If a step fails, the thread waits five minutes and starts again at step 1.
//! If a person presses "Back up now", the thread starts again at once. If
//! another install takes the layout or if the folder goes away, the thread
//! stops the copier and does the same.
//!
//! TODO: once Dispatch-R has a sign-in, set up a layout when a person's request
//! asks for it. Section 4 of `docs/architecture/0012-the-public-interface.md`
//! has the rule.
//!
//! TODO: keep the database open while the folder is out of reach and while
//! another install has the layout.
//!
//! TODO: show on the screen why the layout is not open for changes.

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use dispatchrr_core::PermanentIdMaker;
use dispatchrr_layout_data::CopyError;
use time::UtcDateTime;

use crate::backup_report::{BackUpNow, BackupReport};
use crate::backups::backup_name;
use crate::database_copier::{DatabaseCopier, Pauses, Problem, RunningCopier, new_id};
use crate::database_copy::newest_copy_number;
use crate::database_restore::{RestoredCopy, beside};
use crate::in_use_mark::{InUseMark, InUseMarkError, Install, TIME_BETWEEN_REFRESHES};
use crate::layout_access::{LayoutAccess, make_folders};
use crate::open_layout::{LayoutState, OpenLayout, find_known, open_layout, set_up_layout};
use crate::running_mark::{RunningMark, RunningMarkError};
use crate::shared_database::{OpenDatabase, SharedDatabase};

const BETWEEN_TRIES: Duration = Duration::from_secs(300);
const NEW_COPY: &str = "another install wrote a new copy while the layout was opened";

#[derive(Debug, Clone, Copy)]
struct Times {
    between_tries: Duration,
    between_refreshes: Duration,
    copier: Pauses,
}

/// Keeps the changes to one layout safe.
#[derive(Debug)]
pub struct LayoutSaver {
    data_folder: PathBuf,
    access: LayoutAccess,
    running_mark: Arc<RunningMark>,
    in_use_mark: InUseMark,
    database: SharedDatabase,
    ids: PermanentIdMaker,
    times: Times,
    report: BackupReport,
}

/// The thread that [`LayoutSaver::start`] started. Before Dispatch-R quits,
/// call [`finish`](Self::finish).
#[derive(Debug)]
pub struct RunningSaver {
    // Each message asks for a new try at once. The thread stops when this
    // sender is dropped.
    presses: Arc<SyncSender<()>>,
    thread: JoinHandle<Result<(), Problem>>,
}

impl RunningSaver {
    /// Returns the button that asks for a new try at once.
    pub fn back_up_now(&self) -> BackUpNow {
        BackUpNow(Arc::downgrade(&self.presses))
    }

    /// Copies the last changes into the layout's folder and removes the in-use
    /// mark. If the thread is opening the layout, or if a network drive does
    /// not answer, this function waits.
    ///
    /// # Errors
    ///
    /// Returns an error if the last changes could not be copied. They are still
    /// in the database on this computer. If the layout was closed earlier, the
    /// log has the reason, and this function returns no error.
    pub fn finish(self) -> Result<(), Problem> {
        drop(self.presses);
        let answer = self.thread.join();
        answer.unwrap_or_else(|_| Err("the thread that saves the layout stopped".into()))
    }
}

impl LayoutSaver {
    /// Prepares to save changes to the layout in `access`. `running_mark` shows
    /// that this program may use the data folder. `database` holds the open
    /// database. If a copy fails, the web page finds the reason in `report`.
    ///
    /// # Errors
    ///
    /// Returns an error if the computer gives no random numbers.
    pub fn new(
        data_folder: PathBuf,
        access: LayoutAccess,
        running_mark: Arc<RunningMark>,
        database: SharedDatabase,
        report: BackupReport,
    ) -> io::Result<Self> {
        let computer = gethostname::gethostname();
        let install = Install::new(computer.to_string_lossy().into_owned())?;
        Ok(Self {
            data_folder,
            in_use_mark: InUseMark::new(access.clone(), install),
            access,
            running_mark,
            database,
            ids: new_id_maker()?,
            times: Times {
                between_tries: BETWEEN_TRIES,
                between_refreshes: TIME_BETWEEN_REFRESHES,
                copier: Pauses::default(),
            },
            report,
        })
    }

    /// Starts the thread that opens the layout.
    ///
    /// # Errors
    ///
    /// Returns an error if the thread cannot be started.
    pub fn start(self) -> io::Result<RunningSaver> {
        let (presses, new_presses) = sync_channel(1);
        let thread = thread::Builder::new().name("layout saver".to_owned());
        let thread = thread.spawn(move || self.save_until_stopped(&new_presses))?;
        let presses = Arc::new(presses);
        Ok(RunningSaver { presses, thread })
    }

    fn save_until_stopped(mut self, presses: &Receiver<()>) -> Result<(), Problem> {
        let mut last_line = String::new();

        loop {
            let saved = self
                .open()
                .map(|database| self.keep_saving(database, presses));

            match saved {
                Ok(Some(answer)) => return answer,
                Ok(None) => last_line.clear(),
                Err(reason) => {
                    let line = format!("the layout is not open for changes: {reason}");
                    log_if_new(line, &mut last_line);
                    self.report_closed_layout(&reason);
                }
            }

            if ends_within(presses, self.times.between_tries) {
                return Ok(());
            }
        }
    }

    // Dispatch-R can copy the changes only while the layout is open. For this
    // reason, a layout that cannot be opened counts as a failed backup. If the
    // layout has no database yet, there is nothing to copy.
    fn report_closed_layout(&self, problem: &Problem) {
        // If another install has just written a copy, the next try finds out
        // who has the layout.
        if problem.to_string() == NEW_COPY {
            return;
        }

        // If Dispatch-R cannot read a note, the log already has that problem.
        if let Ok(Some(known)) = find_known(&self.data_folder, self.access.layout_folder()) {
            let last_contact = known.last_contact();
            self.report
                .report_problem(problem, &self.access, last_contact);
        }
    }

    // Returns `None` if this program loses the layout before it quits.
    fn keep_saving(
        &self,
        database: OpenDatabase,
        presses: &Receiver<()>,
    ) -> Option<Result<(), Problem>> {
        self.database.open(database);
        tracing::info!("the layout is open for changes");

        // The first backup usually starts after a few seconds. If a backup
        // failed earlier, a person may be waiting for this one.
        if self.report.has_failure() {
            self.try_again_now();
        }

        let lost = self.refresh_until(presses, || self.try_again_now());
        // The database is now closed for new changes. The last copy of the
        // database then has every change.
        let copier = self.database.close();
        let copier = copier.ok_or_else(|| Problem::from("the database was already closed"));

        let Some(reason) = lost else {
            return Some(copier.and_then(|copier| self.quit(copier)));
        };

        tracing::warn!("the layout is no longer open for changes: {reason}");
        log_problem(copier.and_then(|copier| self.finish_copier(copier)));
        None
    }

    // Asks the copier for a new try at once. If the layout is closed, there is
    // no copier to ask.
    fn try_again_now(&self) {
        self.database.with(OpenDatabase::try_again_now);
    }

    fn open(&mut self) -> Result<OpenDatabase, Problem> {
        let last_mark = self.in_use_mark.read()?;

        if let Some(other) = self.in_use_mark.other_install()? {
            return Err(InUseMarkError::Taken(other).into());
        }

        // `open_layout` can change the database, so this program must still own
        // the data folder.
        self.running_mark.check()?;
        let newest_copy = newest_copy_number(&self.access)?;
        let layout = self.open_database()?;
        self.in_use_mark.take_if_unchanged(last_mark.as_ref())?;

        let started = self.start_copier(layout, newest_copy);

        if started.is_err() {
            log_problem(self.in_use_mark.remove().map_err(Problem::from));
        }

        started
    }

    fn open_database(&mut self) -> Result<OpenLayout, Problem> {
        let now = UtcDateTime::now();
        let id = new_id(&mut self.ids, now)?;
        let all_backups = self.data_folder.join("backups");
        let backup_folder = all_backups.join(backup_name(now, id)?);
        make_folders(&[all_backups])?;

        self.report.set_has_good_database(false);
        let mut state = open_layout(&self.data_folder, &self.access, &backup_folder)?;

        if matches!(state, LayoutState::NotSetUp) {
            let layout_id = new_id(&mut self.ids, now)?;
            set_up_layout(&self.data_folder, &self.access, layout_id)?;
            tracing::info!("made a database for the layout");
            state = open_layout(&self.data_folder, &self.access, &backup_folder)?;
        }

        let reason = match state {
            LayoutState::Open(layout) => {
                log_restored(layout.restored.as_ref());
                self.report.set_has_good_database(true);

                if layout.is_compared {
                    return Ok(*layout);
                }

                "its folder may hold another layout, or its drive may not be connected"
            }
            LayoutState::NotSetUp => "its new database is missing",
            LayoutState::Unanswered => {
                "its folder may hold another layout, or an older version of this layout"
            }
            LayoutState::NoGoodCopy => {
                let problem = "its database is damaged or missing, and its folder has no good copy";
                return Err(CopyError::Damaged(problem.to_owned()).into());
            }
            LayoutState::NewFolderMissing => {
                "Dispatch-R cannot read its folder. Connect its drive, start the file server, or correct `layout_folder` in install.toml"
            }
            LayoutState::FolderMissing => {
                "its database is damaged or missing, and its folder is missing too. Connect its drive, or start the file server"
            }
            LayoutState::NewerProgram => "a newer Dispatch-R saved it. Install the newer version",
        };

        Err(reason.into())
    }

    fn copier(&self, layout: OpenLayout) -> io::Result<DatabaseCopier> {
        Ok(DatabaseCopier {
            temporary_file: beside(&layout.known.database_file(), ".copy"),
            database: Arc::new(Mutex::new(layout.database)),
            access: self.access.clone(),
            known: layout.known,
            ids: new_id_maker()?,
            pauses: self.times.copier,
            report: self.report.clone(),
        })
    }

    fn start_copier(&self, layout: OpenLayout, newest_copy: u32) -> Result<OpenDatabase, Problem> {
        // Another install can write a copy after `open_layout` looked at the
        // folder. A copy from this install would then hide the changes of the
        // other install.
        if newest_copy_number(&self.access)? != newest_copy {
            return Err(NEW_COPY.into());
        }

        let running_mark = Arc::clone(&self.running_mark);
        let in_use_mark = self.in_use_mark.clone();
        // TODO: write nothing in the folder, not even the in-use mark, if the
        // layout is handed over or checked out, or before Dispatch-R has a full
        // copy of the folder. A person needs that copy to undo everything.
        let layout_id = layout.known.id();
        let copier = self.copier(layout)?;
        let database = Arc::clone(&copier.database);
        let copier = copier.start(move || {
            running_mark.check()?;
            Ok(in_use_mark.check()?)
        })?;
        let running_mark = Arc::clone(&self.running_mark);
        Ok(OpenDatabase::new(layout_id, database, copier, running_mark))
    }

    // Returns the reason if this program loses the layout. Returns `None` once
    // the channel `presses` is closed. A message in the channel means that a
    // person pressed "Back up now".
    fn refresh_until(&self, presses: &Receiver<()>, on_press: impl Fn()) -> Option<Problem> {
        let mut last_line = String::new();

        loop {
            match presses.recv_timeout(self.times.between_refreshes) {
                Ok(()) => on_press(),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }

            let mut line = String::new();

            match self.running_mark.check() {
                Ok(()) => {}
                Err(RunningMarkError::File(error)) => line = error.to_string(),
                Err(lost) => return Some(lost.into()),
            }

            match self.in_use_mark.refresh() {
                Ok(()) => {}
                Err(InUseMarkError::File(error)) => line = error.to_string(),
                Err(lost) => return Some(lost.into()),
            }

            log_if_new(line, &mut last_line);
        }
    }

    // The last copy can take longer than 25 seconds on a slow drive. If the
    // mark did not change during that time, another install would take the
    // layout.
    fn finish_copier(&self, copier: RunningCopier) -> Result<(), Problem> {
        let (finished, is_finished) = sync_channel(0);

        thread::scope(|scope| {
            let thread = thread::Builder::new().name("last refresh".to_owned());
            let thread =
                thread.spawn_scoped(scope, move || self.refresh_until(&is_finished, || {}))?;
            let answer = copier.finish();
            drop::<SyncSender<()>>(finished);
            let lost = thread
                .join()
                .unwrap_or_else(|_| Some("the last refresh stopped".into()));
            log_problem(lost.map_or(Ok(()), Err));
            answer
        })
    }

    fn quit(&self, copier: RunningCopier) -> Result<(), Problem> {
        let answer = self.finish_copier(copier);
        log_problem(self.in_use_mark.remove().map_err(Problem::from));
        answer
    }
}

// If the drive is out of reach for an hour, the log gets only one line. An
// empty line means that nothing is wrong, and is not logged.
fn log_if_new(line: String, last: &mut String) {
    if line == *last {
        return;
    }

    if !line.is_empty() {
        tracing::warn!("{line}");
    }

    *last = line;
}

fn log_problem(answer: Result<(), Problem>) {
    if let Err(problem) = answer {
        tracing::warn!("{problem}");
    }
}

fn log_restored(restored: Option<&RestoredCopy>) {
    let Some(copy) = restored else {
        return;
    };

    if let Some(lost) = &copy.lost {
        tracing::warn!("Dispatch-R repaired the damaged database of the layout");

        for value in lost {
            tracing::warn!("The value {:?} of {:?} is lost", value.name, value.record);
        }
    } else if let Some(saved_at) = copy.saved_at {
        tracing::warn!(
            "Dispatch-R restored the layout from a copy. The changes after {saved_at} are lost"
        );
    }
}

/// Returns a maker of permanent IDs. A random number keeps its IDs apart from
/// the IDs of other programs.
///
/// # Errors
///
/// Returns an error if the computer gives no random numbers.
pub fn new_id_maker() -> io::Result<PermanentIdMaker> {
    let mut random = [0; 2];
    getrandom::fill(&mut random)?;
    Ok(PermanentIdMaker::new(u16::from_le_bytes(random)))
}

// Returns true if the channel closes before the pause ends. A press ends the
// pause early. If the channel closed after the press, the result is true too.
fn ends_within(presses: &Receiver<()>, pause: Duration) -> bool {
    presses.recv_timeout(pause) == Err(RecvTimeoutError::Disconnected)
        || presses.try_recv() == Err(TryRecvError::Disconnected)
}

#[cfg(test)]
#[path = "../tests/common/folder_contents.rs"]
mod folder_contents;

#[cfg(test)]
#[path = "../tests/common/backup_state.rs"]
mod backup_state;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::mpsc::{channel, sync_channel};
    use std::time::{Duration, Instant};

    use axum::Router;
    use dispatchrr_core::RequestStamp;
    use dispatchrr_core::backup::{BackupFailure, BackupProblem};
    use dispatchrr_layout_data::{
        LayoutDatabase, LostValue, RequestSender, SaveMark, SavedRequest,
    };
    use serde_json::json;
    use tempfile::{TempDir, tempdir};
    use time::macros::utc_datetime;

    use super::backup_state::backup_state;
    use super::folder_contents::contents;
    use super::{
        LayoutSaver, NEW_COPY, RunningSaver, Times, ends_within, log_if_new, log_problem,
        log_restored,
    };
    use crate::backup_report::BackupReport;
    use crate::database_copier::{Pauses, Problem};
    use crate::database_copy::newest_copy_number;
    use crate::database_restore::RestoredCopy;
    use crate::in_use_mark::{InUseMark, InUseMarkError, Install};
    use crate::known_layouts::KnownLayout;
    use crate::layout_access::LayoutAccess;
    use crate::mark_file::wait;
    use crate::prepared_answer::prepared_answer;
    use crate::running_mark::{RunningMark, RunningMarkError};
    use crate::shared_database::SharedDatabase;

    type TestResult = Result<(), Problem>;

    const LAYOUT: &str = "3lzy4tq2wsk2b";
    const OTHER_LAYOUT: &str = "3lzy4tq2wsk2z";
    const REQUEST: &str = "3mbq2x5kz7c2a";
    const LONGEST_WAIT: Duration = Duration::from_secs(30);
    const TIMES: Times = Times {
        between_tries: Duration::from_millis(100),
        between_refreshes: Duration::from_millis(100),
        copier: Pauses {
            after_change: Duration::from_millis(100),
            after_failure: Duration::from_millis(100),
            between_contacts: LONGEST_WAIT,
        },
    };
    const SEVERAL_TRIES: Duration = Duration::from_secs(3);
    const COPY: &str = "Club.jmri/dispatch-r/layout-1.sqlite3";
    const NEXT_COPY: &str = "Club.jmri/dispatch-r/layout-2.sqlite3";
    const MARK: &str = "Club.jmri/dispatch-r/in-use.json";

    // `Club.jmri` is the layout's folder, and `data` is Dispatch-R's data
    // folder. The file `roster.xml` belongs to the home program.
    struct Computer {
        folder: TempDir,
        report: BackupReport,
        pages: Router,
        mark: Arc<RunningMark>,
    }

    impl Computer {
        fn new() -> Result<Self, Problem> {
            let folder = tempdir()?;
            fs::create_dir(folder.path().join("data"))?;
            fs::create_dir(folder.path().join("Club.jmri"))?;
            fs::write(folder.path().join("Club.jmri/roster.xml"), "<roster/>")?;
            let mark = Arc::new(RunningMark::claim(&folder.path().join("data"))?);
            let (answer, pages) = prepared_answer("/backup");
            let report = BackupReport::new(answer);
            Ok(Self {
                folder,
                report,
                pages,
                mark,
            })
        }

        // The database has one change, and the folder has no copy yet.
        fn with_layout() -> Result<Self, Problem> {
            let computer = Self::new()?;
            let file = computer.known()?.database_file();
            make_database(&file, LAYOUT)?.close()?;
            Ok(computer)
        }

        // The folder has copy 1, and the note has the mark of that copy.
        fn with_copy() -> Result<Self, Problem> {
            let computer = Self::with_layout()?;
            computer.write_copy(LAYOUT)?;
            let mut known = computer.known()?;
            known.set_mark_of_last_copy(SaveMark([1; 16]))?;
            known.set_last_contact(utc_datetime!(2026-12-24 18:00))?;
            Ok(computer)
        }

        fn write_copy(&self, layout_id: &str) -> TestResult {
            let file = self.path("other.sqlite3");
            let mut database = make_database(&file, layout_id)?;
            fs::create_dir_all(self.path("Club.jmri/dispatch-r"))?;
            database.copy_into(&self.path(COPY), 0)?;
            Ok(())
        }

        fn path(&self, name: &str) -> PathBuf {
            self.folder.path().join(name)
        }

        fn known(&self) -> Result<KnownLayout, Problem> {
            let location = self.path("Club.jmri");
            Ok(KnownLayout::open_at(
                &self.path("data"),
                LAYOUT.parse()?,
                &location,
            )?)
        }

        fn access(&self) -> LayoutAccess {
            LayoutAccess::new(self.path("Club.jmri"), vec![])
        }

        fn saver(&self) -> Result<LayoutSaver, Problem> {
            let mark = Arc::clone(&self.mark);
            let shared = SharedDatabase::default();
            let report = self.report.clone();
            let mut saver =
                LayoutSaver::new(self.path("data"), self.access(), mark, shared, report)?;
            saver.times = TIMES;
            saver.in_use_mark = saver.in_use_mark.with_short_pauses();
            Ok(saver)
        }

        fn start(&self) -> Result<RunningSaver, Problem> {
            Ok(self.saver()?.start()?)
        }

        fn failure(&self) -> Result<Option<BackupFailure>, Problem> {
            Ok(backup_state(&self.pages)?.failure)
        }

        fn wait_for_failed_try(&self, number: u32) -> Result<BackupFailure, Problem> {
            let is_right = |failure: &BackupFailure| failure.failed_tries >= number;
            wait_until(
                &format!("try {number} fails"),
                || matches!(self.failure(), Ok(Some(failure)) if is_right(&failure)),
            )?;
            Ok(self.failure()?.ok_or("no failure")?)
        }

        // Another program took the data folder while this computer was asleep.
        fn lose_data_folder(&self) -> TestResult {
            let file = self.path("data/running.json");
            let mark = fs::read_to_string(&file)?;
            let owner = mark.get(10..26).ok_or("the mark is too short")?;
            fs::write(&file, mark.replace(owner, "1111111111111111"))?;
            Ok(())
        }

        // SQLite locks the database until the saver closes it.
        fn wait_until_closed(&self) -> TestResult {
            let file = self.known()?.database_file();
            let id = LAYOUT.parse()?;
            wait_until("the database is closed", || {
                LayoutDatabase::open(&file, id).is_ok()
            })
        }

        fn wait_for(&self, name: &str) -> TestResult {
            wait_until(name, || self.path(name).exists())
        }

        fn other_install(&self) -> InUseMark {
            let install = Install::new("Laptop".to_owned()).unwrap();
            InUseMark::new(self.access(), install).with_short_pauses()
        }

        // Tries to open the layout once, and returns the reason that it stays
        // closed. Fails if a file in the layout's folder changes.
        fn refusal(&self) -> Result<String, Problem> {
            let before = contents(&self.path("Club.jmri"))?;

            let reason = match self.saver()?.open() {
                Err(reason) => reason.to_string(),
                Ok(_) => return Err("the layout is open".into()),
            };

            assert_eq!(contents(&self.path("Club.jmri"))?, before);
            Ok(reason)
        }
    }

    fn wait_until(name: &str, is_done: impl Fn() -> bool) -> TestResult {
        let start = Instant::now();

        while !is_done() {
            if start.elapsed() > LONGEST_WAIT {
                return Err(format!("waited too long: {name}").into());
            }

            wait(Duration::from_millis(20));
        }

        Ok(())
    }

    fn make_database(file: &Path, layout_id: &str) -> Result<LayoutDatabase, Problem> {
        let mut database = LayoutDatabase::create(file, layout_id.parse()?)?;
        database.save(&SavedRequest {
            stamp: RequestStamp::of(&json!({ "id": REQUEST }))?,
            sender: RequestSender::Person(REQUEST.parse()?),
            saved_at: utc_datetime!(2026-12-24 18:00),
            save_mark: SaveMark([1; 16]),
            changes: vec![],
            facts: BTreeMap::new(),
        })?;
        Ok(database)
    }

    #[test]
    fn a_layout_that_is_set_up_gets_a_copy_and_a_mark() -> TestResult {
        let computer = Computer::with_layout()?;
        let saver = computer.start()?;
        computer.wait_for(MARK)?;
        finish(saver)?;
        assert!(computer.path(COPY).exists() && !computer.path(MARK).exists());
        assert_eq!(
            computer.known()?.mark_of_last_copy(),
            Some(SaveMark([1; 16]))
        );
        assert_eq!(
            fs::read(computer.path("Club.jmri/roster.xml"))?,
            b"<roster/>"
        );
        Ok(())
    }

    // The copier copies the database only if its newest save has no copy yet.
    // The last copy is made after the database is closed for new changes.
    #[test]
    fn a_fact_that_is_saved_while_the_layout_is_open_reaches_the_copy() -> TestResult {
        let computer = Computer::with_layout()?;
        let saver = computer.saver()?;
        let shared = saver.database.clone();
        assert!(shared.with(|_| ()).is_none());

        let saver = saver.start()?;
        computer.wait_for(COPY)?;
        let car = REQUEST.parse()?;
        let facts = BTreeMap::from([("key".to_owned(), json!("PHW1"))]);
        let answer = shared.with(|database| {
            assert_eq!(database.layout_id().to_string(), LAYOUT);
            database.save_facts(RequestSender::NewItems, BTreeMap::from([(car, facts)]))
        });
        answer.ok_or("the layout is closed")??;
        // The save asks for this copy before the thread stops.
        computer.wait_for(NEXT_COPY)?;
        finish(saver)?;
        assert!(shared.with(|_| ()).is_none());

        let copy = LayoutDatabase::open_copy(&computer.path(NEXT_COPY), LAYOUT.parse()?)?;
        let keys = copy.facts_named("key")?;
        assert_eq!(keys, BTreeMap::from([(car, json!("PHW1"))]));
        Ok(())
    }

    #[test]
    fn a_program_that_lost_the_data_folder_saves_no_facts() -> TestResult {
        let computer = Computer::with_layout()?;
        let database = computer.saver()?.open()?;
        computer.lose_data_folder()?;
        let facts = BTreeMap::from([(REQUEST.parse()?, BTreeMap::new())]);
        assert!(database.save_facts(RequestSender::NewItems, facts).is_err());
        assert_eq!(
            database.read(LayoutDatabase::save_mark)?,
            Some(SaveMark([1; 16]))
        );
        Ok(())
    }

    // The second start has to find the database that the first start made. If
    // it does not, the layout gets a new ID, and the saved fact is lost.
    #[test]
    fn a_new_layout_keeps_its_database_after_a_restart() -> TestResult {
        let computer = Computer::new()?;
        let car = REQUEST.parse()?;
        let facts = BTreeMap::from([("key".to_owned(), json!("PHW1"))]);

        let mut saver = computer.saver()?;
        let database = saver.open()?;
        let first_id = database.layout_id();
        database.save_facts(RequestSender::Join, BTreeMap::from([(car, facts)]))?;
        saver.database.open(database);
        let copier = saver.database.close().ok_or("the layout is closed")?;
        saver.quit(copier)?;
        // On a slow computer, the copier can make copy 1 before the test saves
        // its change. The newest copy is then copy 2.
        assert_ne!(newest_copy_number(&computer.access())?, 0);

        let database = computer.saver()?.open()?;
        assert_eq!(database.layout_id(), first_id);
        let keys = database.read(|database| database.facts_named("key"))?;
        assert_eq!(keys, BTreeMap::from([(car, json!("PHW1"))]));
        Ok(())
    }

    // The first try writes only the note about the layout's folder.
    #[test]
    fn a_second_try_keeps_the_id_of_the_first_try() -> TestResult {
        let computer = Computer::new()?;
        let first_id = LAYOUT.parse()?;
        KnownLayout::open_at(
            &computer.path("data"),
            first_id,
            &computer.path("Club.jmri"),
        )?;
        let database = computer.saver()?.open()?;
        assert_eq!(database.layout_id(), first_id);
        Ok(())
    }

    // A drive that is not connected can look like an empty folder.
    #[test]
    fn an_empty_folder_gets_no_database() -> TestResult {
        let computer = Computer::new()?;
        fs::remove_file(computer.path("Club.jmri/roster.xml"))?;
        assert!(computer.refusal()?.contains("its folder is empty"));
        assert!(!computer.path("data").join("layouts").exists());
        assert!(!computer.path("Club.jmri/dispatch-r").exists());
        Ok(())
    }

    #[test]
    fn a_missing_folder_is_not_reported_as_damaged_data() -> TestResult {
        let computer = Computer::new()?;
        fs::remove_dir_all(computer.path("Club.jmri"))?;
        let reason = computer.saver()?.open().map(drop).unwrap_err().to_string();
        assert!(reason.contains("cannot read its folder"), "{reason}");
        assert!(!computer.path("Club.jmri").exists());
        Ok(())
    }

    #[test]
    fn a_program_that_lost_the_data_folder_opens_nothing() -> TestResult {
        let computer = Computer::with_copy()?;
        computer.lose_data_folder()?;
        let database = fs::read(computer.known()?.database_file())?;
        assert!(computer.refusal()?.contains("another running Dispatch-R"));
        assert_eq!(fs::read(computer.known()?.database_file())?, database);
        Ok(())
    }

    #[test]
    fn a_layout_that_another_install_uses_stays_closed() -> TestResult {
        let computer = Computer::with_copy()?;
        let other = computer.other_install();
        other.take()?;
        let mut saver = computer.saver()?;
        let opening = std::thread::spawn(move || saver.open().map(drop));

        while !opening.is_finished() {
            other.refresh()?;
            wait(Duration::from_millis(100));
        }

        let reason = opening.join().unwrap().unwrap_err();
        assert_eq!(reason.to_string(), "Laptop uses this layout now");
        other.check()?;
        assert!(!computer.path(NEXT_COPY).exists());
        Ok(())
    }

    // The other install writes copy 2 after this install compared copy 1. The
    // test waits for the in-use mark, because the comparison is done by then.
    #[test]
    fn a_copy_that_appears_while_the_layout_opens_is_not_hidden() -> TestResult {
        let computer = Computer::with_copy()?;
        let mut saver = computer.saver()?;
        let opening = std::thread::spawn(move || saver.open().map(drop));
        computer.wait_for(MARK)?;
        fs::copy(computer.path(COPY), computer.path(NEXT_COPY))?;
        let reason = opening.join().unwrap().unwrap_err();
        assert!(reason.to_string().contains("wrote a new copy"), "{reason}");
        assert!(!computer.path(MARK).exists());
        Ok(())
    }

    #[test]
    fn a_running_program_gives_the_layout_to_another_install() -> TestResult {
        let computer = Computer::with_copy()?;
        let mut saver = computer.saver()?;
        saver.times.between_tries = LONGEST_WAIT;
        let saver = saver.start()?;
        computer.wait_for(NEXT_COPY)?;
        let other = computer.other_install();
        // The saver can write its own mark once more at the same moment. The
        // other install then has to try again.
        wait_until("the other install takes the layout", || {
            other.take().is_ok()
        })?;
        let before = contents(&computer.path("Club.jmri"))?;
        computer.wait_until_closed()?;
        finish(saver)?;
        assert_eq!(contents(&computer.path("Club.jmri"))?, before);
        other.check()?;
        Ok(())
    }

    #[test]
    fn a_running_program_that_lost_the_data_folder_closes_the_layout() -> TestResult {
        let computer = Computer::with_copy()?;
        let saver = computer.start()?;
        computer.wait_for(NEXT_COPY)?;
        computer.lose_data_folder()?;
        computer.wait_until_closed()?;
        finish(saver)
    }

    // The database has a change that is not in the last copy. The next copy
    // fails, because a folder already has its name.
    #[test]
    fn a_last_copy_that_fails_is_reported() -> TestResult {
        let computer = Computer::with_layout()?;
        let mut saver = computer.saver()?;
        saver.times.copier.after_change = LONGEST_WAIT;
        let saver = saver.start()?;
        computer.wait_for(MARK)?;
        fs::create_dir_all(computer.path("Club.jmri/dispatch-r/layout-1.sqlite3.new"))?;
        assert!(within_limit(move || saver.finish())?.is_err());
        assert!(!computer.path(MARK).exists());
        Ok(())
    }

    // The check before the last copy takes one second. A slow drive can cause
    // the same delay.
    #[test]
    fn the_mark_changes_during_the_last_copy() -> TestResult {
        let computer = Computer::with_copy()?;
        let mut saver = computer.saver()?;
        saver.in_use_mark.take()?;
        let before = fs::read(computer.path(MARK))?;
        let layout = saver.open_database()?;
        let copier = saver.copier(layout)?;
        let copier = copier.start(|| {
            wait(Duration::from_secs(1));
            Ok(())
        })?;
        within_limit(move || saver.finish_copier(copier))??;
        assert_ne!(fs::read(computer.path(MARK))?, before);
        Ok(())
    }

    // Another install takes the layout while the last copy waits for the drive.
    #[test]
    fn a_layout_that_is_lost_during_the_last_copy_is_logged() -> TestResult {
        let computer = Computer::with_copy()?;
        let mut saver = computer.saver()?;
        saver.in_use_mark.take()?;
        let layout = saver.open_database()?;
        let copier = saver.copier(layout)?;
        let copier = copier.start(|| {
            wait(Duration::from_secs(1));
            Ok(())
        })?;
        let mark = r#"{"install":{"id":"1","name":"Laptop"},"refresh":"1"}"#;
        fs::write(computer.path(MARK), mark)?;

        let lines = within_limit(move || logged(|| log_problem(saver.finish_copier(copier))))??;
        assert!(lines.concat().contains("Laptop"), "{lines:?}");
        Ok(())
    }

    // Runs `work` in a thread of its own. If a fault keeps `work` from ending,
    // the test fails after `LONGEST_WAIT`.
    fn within_limit<T: Send + 'static>(
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Problem> {
        let (sender, answer) = channel();
        std::thread::spawn(move || sender.send(work()));
        Ok(answer.recv_timeout(LONGEST_WAIT)?)
    }

    fn finish(saver: RunningSaver) -> TestResult {
        within_limit(move || saver.finish())?
    }

    // Returns the lines that `work` writes to the log.
    fn logged(work: impl FnOnce()) -> Result<Vec<String>, Problem> {
        let folder = tempdir()?;
        let file = folder.path().join("log.txt");
        let log = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Arc::new(fs::File::create(&file)?))
            .finish();
        tracing::subscriber::with_default(log, work);
        Ok(fs::read_to_string(&file)?
            .lines()
            .map(str::to_owned)
            .collect())
    }

    #[test]
    fn the_saver_quits_even_if_a_person_pressed_the_button_before() {
        let (presses, new_presses) = sync_channel(2);
        presses.send(()).unwrap();
        assert!(!ends_within(&new_presses, LONGEST_WAIT));
        presses.send(()).unwrap();
        drop(presses);
        assert!(ends_within(&new_presses, LONGEST_WAIT));
    }

    #[test]
    fn a_line_is_logged_only_if_it_is_new() -> TestResult {
        let lines = logged(|| {
            let mut last = String::new();

            for line in ["no drive", "no drive", "no space", "no space", "no drive"] {
                log_if_new(line.to_owned(), &mut last);
            }

            log_if_new(String::new(), &mut last);
            log_if_new("no drive".to_owned(), &mut last);
        })?;
        let levels: Vec<_> = lines
            .iter()
            .filter_map(|line| line.split_whitespace().nth(1))
            .collect();
        assert_eq!(levels, ["WARN", "WARN", "WARN", "WARN"]);
        Ok(())
    }

    #[test]
    fn the_log_shows_a_failed_copy_and_a_restored_database() -> TestResult {
        let lines = logged(|| {
            log_problem(Ok(()));
            log_problem(Err("the disk is full".into()));
            log_restored(None);
            let mut copy = RestoredCopy {
                saved_at: Some(utc_datetime!(2026-12-24 18:00)),
                save_mark: None,
                is_from_backups: false,
                lost: None,
            };
            log_restored(Some(&copy));
            copy.lost = Some(vec![LostValue {
                saved_at: None,
                record: "3m2vhd6pcfs2e".to_owned(),
                name: "place".to_owned(),
            }]);
            log_restored(Some(&copy));
        })?;
        let [failed, restored, repaired, lost] = lines.as_slice() else {
            return Err(format!("{lines:?}").into());
        };
        assert!(failed.contains("the disk is full"));
        assert!(restored.contains("The changes after 2026-12-24 18:00"));
        assert!(repaired.contains("repaired"));
        assert!(lost.contains(r#"The value "place" of "3m2vhd6pcfs2e" is lost"#));
        Ok(())
    }

    #[test]
    fn a_folder_that_needs_an_answer_stays_the_same() -> TestResult {
        let computer = Computer::with_layout()?;
        computer.write_copy(OTHER_LAYOUT)?;
        let reason = computer.refusal()?;
        assert!(reason.contains("an older version"), "{reason}");

        let computer = Computer::with_copy()?;
        fs::remove_dir_all(computer.path("data").join("layouts"))?;
        let reason = computer.refusal()?;
        assert!(reason.contains("an older version"), "{reason}");
        Ok(())
    }

    #[test]
    fn a_damaged_database_is_replaced_only_by_a_good_copy() -> TestResult {
        let computer = Computer::with_copy()?;
        let file = computer.known()?.database_file();
        fs::write(&file, "not a database")?;
        let saver = computer.start()?;
        computer.wait_for(NEXT_COPY)?;
        finish(saver)?;
        let backups = contents(&computer.path("data").join("backups"))?;
        assert!(backups.values().any(|bytes| bytes == b"not a database"));

        fs::write(&file, "not a database")?;
        fs::remove_dir_all(computer.path("Club.jmri/dispatch-r"))?;
        let reason = computer.refusal()?;
        assert!(reason.contains("its folder is missing too"), "{reason}");

        fs::create_dir(computer.path("Club.jmri/dispatch-r"))?;
        fs::write(computer.path(COPY), "not a database")?;
        let reason = computer.refusal()?;
        assert!(reason.contains("no good copy"), "{reason}");
        Ok(())
    }

    // Dispatch-R keeps the version of its tables at byte 60. See
    // https://sqlite.org/fileformat2.html#user_version_number.
    #[test]
    fn a_copy_from_a_newer_program_stays_the_same() -> TestResult {
        let computer = Computer::with_copy()?;
        let mut copy = fs::read(computer.path(COPY))?;
        copy[60..64].copy_from_slice(&1000_u32.to_be_bytes());
        fs::write(computer.path(COPY), copy)?;
        assert!(computer.refusal()?.contains("newer Dispatch-R"));
        Ok(())
    }

    // On Windows, nobody can move or remove a folder while a program has a file
    // in it open. The saver opens the in-use mark for a moment at each refresh.
    fn move_folder(from: &Path, to: &Path) -> TestResult {
        wait_until("the folder is moved", || fs::rename(from, to).is_ok())
    }

    fn remove_folder(folder: &Path) -> TestResult {
        wait_until("the folder is removed", || {
            fs::remove_dir_all(folder).is_ok() || !folder.exists()
        })
    }

    // The file server is down when Dispatch-R starts. The path of the share
    // then leads to an empty folder. Later the server comes back.
    #[test]
    fn a_share_that_connects_later_gets_its_copy() -> TestResult {
        let computer = Computer::with_copy()?;
        let club = computer.path("Club.jmri");
        fs::rename(&club, computer.path("server"))?;
        fs::create_dir(&club)?;
        let reason = computer.refusal()?;
        assert!(reason.contains("may not be connected"), "{reason}");

        let saver = computer.start()?;
        wait(SEVERAL_TRIES);
        assert_eq!(fs::read_dir(&club)?.count(), 0);
        remove_folder(&club)?;
        move_folder(&computer.path("server"), &club)?;
        computer.wait_for(NEXT_COPY)?;
        finish(saver)
    }

    // While Dispatch-R runs, the folder goes away and another folder takes its
    // place. Later the layout's folder comes back.
    #[test]
    fn another_folder_at_the_same_path_receives_no_writes() -> TestResult {
        let computer = Computer::with_copy()?;
        let club = computer.path("Club.jmri");
        let saver = computer.start()?;
        computer.wait_for(NEXT_COPY)?;
        move_folder(&club, &computer.path("moved"))?;
        fs::create_dir(&club)?;
        fs::write(club.join("roster.xml"), "<other-roster/>")?;
        let before = contents(&club)?;
        wait(SEVERAL_TRIES);
        assert_eq!(contents(&club)?, before);

        remove_folder(&club)?;
        move_folder(&computer.path("moved"), &club)?;
        computer.wait_for("Club.jmri/dispatch-r/layout-3.sqlite3")?;
        finish(saver)?;
        assert!(!computer.path(MARK).exists());
        Ok(())
    }

    // The file server lost its power and came back without copy 2 and without
    // the in-use mark. To imitate this, the test moves the layout's folder
    // away, waits until the saver has closed the layout, and then deletes both
    // files. If the test deleted the mark while the layout was still open, the
    // saver could write the mark again and keep the layout open.
    #[test]
    fn a_share_that_lost_the_last_copy_gets_a_new_one() -> TestResult {
        let computer = Computer::with_copy()?;
        let club = computer.path("Club.jmri");
        let server = computer.path("server");
        let saver = computer.start()?;
        computer.wait_for(NEXT_COPY)?;
        move_folder(&club, &server)?;
        computer.wait_until_closed()?;
        fs::remove_file(server.join("dispatch-r/layout-2.sqlite3"))?;
        fs::remove_file(server.join("dispatch-r/in-use.json"))?;
        move_folder(&server, &club)?;
        computer.wait_for("Club.jmri/dispatch-r/layout-3.sqlite3")?;
        finish(saver)
    }

    #[test]
    fn the_page_learns_that_the_drive_is_missing_at_the_start() -> TestResult {
        let computer = Computer::with_copy()?;
        remove_folder(&computer.path("Club.jmri"))?;
        let saver = computer.start()?;
        let failure = computer.wait_for_failed_try(2)?;
        assert_eq!(failure.reason, BackupProblem::FolderNotFound);
        let last_backup = utc_datetime!(2026-12-24 18:00).unix_timestamp() * 1000;
        assert_eq!(failure.last_backup, Some(last_backup));
        finish(saver)
    }

    // Somebody deletes the folder with Dispatch-R's files. The other files of
    // the layout are still there.
    #[test]
    fn the_page_learns_that_the_folder_with_the_copies_is_missing() -> TestResult {
        let computer = Computer::with_copy()?;
        fs::write(computer.path("Club.jmri/roster.xml"), "<roster/>")?;
        remove_folder(&computer.path("Club.jmri/dispatch-r"))?;
        let saver = computer.start()?;
        let failure = computer.wait_for_failed_try(1)?;
        assert_eq!(failure.reason, BackupProblem::Other);
        finish(saver)
    }

    // Every change has a copy when the folder goes away.
    #[test]
    fn the_page_learns_that_the_drive_goes_away_while_nobody_works() -> TestResult {
        let computer = Computer::with_copy()?;
        let saver = computer.start()?;
        computer.wait_for(NEXT_COPY)?;
        remove_folder(&computer.path("Club.jmri"))?;
        let failure = computer.wait_for_failed_try(1)?;
        assert_eq!(failure.reason, BackupProblem::FolderNotFound);
        // The copier can report the missing folder while the layout is still
        // open. If the test stopped the saver at that moment, the last copy
        // would fail.
        computer.wait_until_closed()?;
        finish(saver)
    }

    #[test]
    fn a_layout_that_another_install_uses_is_no_failed_backup() -> TestResult {
        let computer = Computer::with_copy()?;
        let saver = computer.saver()?;
        let taken = InUseMarkError::Taken(Install::new("Laptop".to_owned())?).into();

        for problem in [&taken, &RunningMarkError::InUse.into(), &NEW_COPY.into()] {
            saver.report_closed_layout(problem);
            assert_eq!(computer.failure()?, None, "{problem}");
        }

        // The last copy failed.
        computer.report.failed(BackupProblem::FolderDiskFull, None);
        saver.report_closed_layout(&taken);
        let failure = computer.failure()?.ok_or("no failure")?;
        assert_eq!(
            (failure.reason, failure.failed_tries),
            (BackupProblem::Other, 2)
        );
        Ok(())
    }

    // If the disk with the database is full, Dispatch-R cannot save a new
    // change.
    #[test]
    fn a_change_that_can_be_lost_is_not_called_saved() -> TestResult {
        let computer = Computer::new()?;

        for (is_good, reason, is_saved) in [
            (true, BackupProblem::FolderDiskFull, true),
            (true, BackupProblem::OwnDiskFull, false),
            (false, BackupProblem::FolderDiskFull, false),
        ] {
            computer.report.set_has_good_database(is_good);
            computer.report.failed(reason, None);
            let failure = computer.failure()?.ok_or("no failure")?;
            assert_eq!(failure.are_changes_saved, is_saved, "{is_good} {reason:?}");
        }

        Ok(())
    }

    #[test]
    fn a_database_without_a_good_copy_is_not_called_saved() -> TestResult {
        let computer = Computer::with_layout()?;
        fs::write(computer.known()?.database_file(), "damaged")?;
        let saver = computer.start()?;
        let failure = computer.wait_for_failed_try(1)?;
        assert_eq!(failure.reason, BackupProblem::DamagedData);
        assert!(!failure.are_changes_saved);
        finish(saver)
    }

    // The file server is down, and its path leads to an empty folder.
    #[test]
    fn a_damaged_database_is_not_called_saved_if_the_drive_is_missing() -> TestResult {
        for is_damaged in [false, true] {
            let computer = Computer::with_copy()?;
            let club = computer.path("Club.jmri");
            remove_folder(&club)?;
            fs::create_dir(&club)?;

            if is_damaged {
                fs::write(computer.known()?.database_file(), "damaged")?;
            }

            let saver = computer.start()?;
            let failure = computer.wait_for_failed_try(1)?;
            assert_eq!(failure.reason, BackupProblem::FolderNotFound);
            assert_eq!(failure.are_changes_saved, !is_damaged);
            finish(saver)?;
        }

        Ok(())
    }

    #[test]
    fn a_layout_without_a_database_has_no_failed_backup() -> TestResult {
        let computer = Computer::new()?;
        let saver = computer.saver()?;
        saver.report_closed_layout(&"its folder is empty".into());
        assert_eq!(computer.failure()?, None);
        Ok(())
    }

    // The folder goes away before the change has a copy. The saver closes the
    // layout, and each later try to open it counts as a failed try. If nobody
    // presses "Back up now", this saver waits an hour before each copy and
    // before each try.
    #[test]
    fn a_press_opens_a_layout_again_whose_drive_is_back() -> TestResult {
        let computer = Computer::with_copy()?;
        let club = computer.path("Club.jmri");
        // The next copy fails, because a folder already has its name.
        fs::create_dir(computer.path("Club.jmri/dispatch-r/layout-2.sqlite3.new"))?;
        let mut saver = computer.saver()?;
        saver.times.copier.after_change = Duration::from_secs(3600);
        saver.times.copier.after_failure = Duration::from_secs(3600);
        saver.times.between_tries = Duration::from_secs(3600);
        let saver = saver.start()?;
        let button = saver.back_up_now();
        assert!(button.press());
        let first = computer.wait_for_failed_try(1)?;

        // Dispatch-R first removes unfinished files of earlier copies. The
        // folder has the name of such a file. Linux reports that it is a
        // folder. Windows and Macs report a missing permission.
        let first_reason = if cfg!(target_os = "linux") {
            BackupProblem::Other
        } else {
            BackupProblem::NoPermission
        };

        assert_eq!(first.reason, first_reason);

        // On a Mac or on Linux, the folder of a drive can stay when the drive
        // is gone. The folder is then empty.
        move_folder(&club, &computer.path("unplugged"))?;
        fs::create_dir(&club)?;
        let failure = computer.wait_for_failed_try(2)?;
        assert_eq!(failure.reason, BackupProblem::FolderNotFound);
        assert!(failure.are_changes_saved);

        assert!(button.press());
        computer.wait_for_failed_try(3)?;

        fs::remove_dir(computer.path("unplugged/dispatch-r/layout-2.sqlite3.new"))?;
        remove_folder(&club)?;
        move_folder(&computer.path("unplugged"), &club)?;
        assert!(button.press());
        wait_until("every change has a copy", || {
            matches!(computer.failure(), Ok(None))
        })?;
        finish(saver)?;
        assert!(!button.press());
        Ok(())
    }
}
