//! Reports to the web page whether Dispatch-R can copy the layout's database
//! into the layout's folder. If a copy fails, the page can show the reason and
//! the last time when the folder had a copy of every change. A person can then
//! ask for a new try at once.
//!
//! The log has the full text of each problem. The page gets only a
//! [`BackupProblem`]. It then shows a message for that problem in the reader's
//! language.

use std::error::Error;
use std::io::{self, ErrorKind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use axum::Router;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use dispatchrr_core::backup::{BackupFailure, BackupProblem, BackupState};
use dispatchrr_layout_data::CopyError;
use headers::{ContentType, HeaderMapExt};
use http::StatusCode;
use time::UtcDateTime;

use crate::database_copier::Problem;
use crate::database_copy::DatabaseCopyError;
use crate::in_use_mark::InUseMarkError;
use crate::layout_access::{AccessError, LayoutAccess};
use crate::prepared_answer::AnswerSource;
use crate::running_mark::RunningMarkError;

// Linux can give this error for a Windows share if its server is down. The
// standard library has no `ErrorKind` for it.
const HOST_IS_DOWN: i32 = 112;

/// Keeps the answer that the page gets when it asks about the backups. The
/// clones of a report share one answer.
#[derive(Debug, Clone)]
pub struct BackupReport(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    state: Mutex<BackupState>,
    answer: AnswerSource,
    // The value is false until Dispatch-R has opened the database and found no
    // damage. If a copy fails because of the database, the value is false until
    // a copy works.
    has_good_database: AtomicBool,
}

impl BackupReport {
    /// Starts with the answer that Dispatch-R has not tried a backup yet.
    pub fn new(answer: AnswerSource) -> Self {
        let state = Mutex::default();
        let report = Self(Arc::new(Shared {
            state,
            answer,
            has_good_database: AtomicBool::new(false),
        }));
        report.change(|_| {});
        report
    }

    pub(crate) fn set_has_good_database(&self, is_good: bool) {
        self.0.has_good_database.store(is_good, Ordering::Relaxed);
    }

    pub(crate) fn worked(&self) {
        self.set_has_good_database(true);
        self.change(|state| {
            *state = BackupState {
                was_tried: true,
                failure: None,
            };
        });
    }

    /// Reports a copy that failed.
    pub(crate) fn copy_failed(
        &self,
        problem: &Problem,
        access: &LayoutAccess,
        last_backup: Option<UtcDateTime>,
    ) {
        if let Some(DatabaseCopyError::Database(error)) = problem.downcast_ref()
            && !error.is_disk_full()
        {
            self.set_has_good_database(false);
        }

        self.failed(reason_for(problem, access), last_backup);
    }

    pub(crate) fn failed(&self, reason: BackupProblem, last_backup: Option<UtcDateTime>) {
        // On a full disk, Dispatch-R cannot save a new change.
        let are_changes_saved = self.0.has_good_database.load(Ordering::Relaxed)
            && reason != BackupProblem::OwnDiskFull;

        self.change(|state| {
            let earlier_tries = state.failure.as_ref().map_or(0, |last| last.failed_tries);
            state.was_tried = true;
            state.failure = Some(BackupFailure {
                reason,
                failed_tries: earlier_tries.saturating_add(1),
                last_backup: last_backup.map(|time| time.unix_timestamp() * 1000),
                are_changes_saved,
            });
        });
    }

    /// Reports a problem that Dispatch-R found when it was not making a copy.
    pub(crate) fn report_problem(
        &self,
        problem: &Problem,
        access: &LayoutAccess,
        last_backup: Option<UtcDateTime>,
    ) {
        // If another program has the layout, that program makes the copies. A
        // copy that failed earlier is still missing then, and the page has to
        // show that.
        let is_elsewhere = matches!(problem.downcast_ref(), Some(InUseMarkError::Taken(_)))
            || matches!(problem.downcast_ref(), Some(RunningMarkError::InUse));

        if !is_elsewhere || self.has_failure() {
            self.copy_failed(problem, access, last_backup);
        }
    }

    pub(crate) fn has_failure(&self) -> bool {
        let state = self.0.state.lock();
        state
            .unwrap_or_else(PoisonError::into_inner)
            .failure
            .is_some()
    }

    fn change(&self, change: impl FnOnce(&mut BackupState)) {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut state);

        if let Err(error) = self.0.answer.replace(&*state) {
            tracing::error!("cannot tell the page about the backups: {error}");
        }
    }
}

/// Finds the reason that a person sees on the page.
pub(crate) fn reason_for(problem: &Problem, access: &LayoutAccess) -> BackupProblem {
    if let Some(error) = problem.downcast_ref::<InUseMarkError>() {
        return match error {
            InUseMarkError::File(error) => folder_reason(error),
            InUseMarkError::Gone => unknown_reason(access),
            InUseMarkError::Taken(_) => BackupProblem::Other,
        };
    }

    if let Some(error) = problem.downcast_ref::<AccessError>() {
        return folder_reason(error);
    }

    // A plain file error is about a file in the data folder.
    if let Some(error) = problem.downcast_ref::<io::Error>()
        && error.kind() == ErrorKind::StorageFull
    {
        return BackupProblem::OwnDiskFull;
    }

    if let Some(CopyError::Damaged(_)) = problem.downcast_ref() {
        return BackupProblem::DamagedData;
    }

    match problem.downcast_ref::<DatabaseCopyError>() {
        Some(DatabaseCopyError::Folder(error)) => folder_reason(error),
        Some(DatabaseCopyError::Database(error)) if error.is_damage() => BackupProblem::DamagedData,
        Some(DatabaseCopyError::Database(error)) if error.is_disk_full() => {
            BackupProblem::OwnDiskFull
        }
        _ => unknown_reason(access),
    }
}

// Many problems start when a drive is no longer connected. For example,
// Dispatch-R then cannot find its in-use mark. On a Mac or on Linux, the folder
// of the drive can stay, but it is empty.
fn unknown_reason(access: &LayoutAccess) -> BackupProblem {
    match access.list(access.layout_folder()) {
        Ok(Some(files)) if !files.is_empty() => BackupProblem::Other,
        Ok(_) => BackupProblem::FolderNotFound,
        Err(error) => folder_reason(&error),
    }
}

fn folder_reason(error: &AccessError) -> BackupProblem {
    let source: Option<&io::Error> = error.source().and_then(|source| source.downcast_ref());

    let system_error = source.and_then(io::Error::raw_os_error);

    if cfg!(target_os = "linux") && system_error == Some(HOST_IS_DOWN) {
        return BackupProblem::FolderNotFound;
    }

    match source.map(io::Error::kind) {
        // A file server can limit how much each person may save.
        Some(ErrorKind::StorageFull | ErrorKind::QuotaExceeded) => BackupProblem::FolderDiskFull,
        Some(ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem) => {
            BackupProblem::NoPermission
        }
        Some(
            ErrorKind::NotFound
            | ErrorKind::NotADirectory
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
            | ErrorKind::NetworkDown
            | ErrorKind::StaleNetworkFileHandle
            | ErrorKind::NotConnected
            | ErrorKind::TimedOut,
        ) => BackupProblem::FolderNotFound,
        _ => BackupProblem::Other,
    }
}

/// Asks the layout's saver for a new try when a person presses "Back up now".
/// If the saver has stopped, a press does nothing.
#[derive(Debug, Clone)]
pub struct BackUpNow(pub(crate) Weak<SyncSender<()>>);

impl BackUpNow {
    // Returns false if the saver has stopped.
    pub(crate) fn press(&self) -> bool {
        let Some(saver) = self.0.upgrade() else {
            return false;
        };

        // If the channel is full, the saver has not read the last press yet. A
        // second press then changes nothing.
        !matches!(saver.try_send(()), Err(TrySendError::Disconnected(())))
    }
}

/// Sets up the address that the page uses when a person presses "Back up now".
/// The server answers the press at once, before the try ends. The page finds
/// the result in the next [`BackupState`] that it asks for.
///
/// # Panics
///
/// Panics if `address` does not start with `/`.
// TODO: Refuse a press from anyone who may not change the layout. Dispatch-R
// first needs a sign-in.
pub fn back_up_now(address: &str, button: BackUpNow) -> Router {
    Router::new()
        .route(address, post(answer_press))
        .with_state(button)
}

// Section 3 of `docs/architecture/0012-the-public-interface.md` lists these
// names.
async fn answer_press(State(button): State<BackUpNow>) -> Response {
    let (status, answer) = if button.press() {
        (StatusCode::ACCEPTED, r#"{"answer":"trying"}"#)
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, r#"{"answer":"stopped"}"#)
    };

    let mut response = (status, answer).into_response();
    response.headers_mut().typed_insert(ContentType::json());
    response
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::mpsc::sync_channel;

    use axum::body::{Body, to_bytes};
    use dispatchrr_core::backup::BackupProblem;
    use dispatchrr_layout_data::CopyError;
    use http::{Request, StatusCode};
    use tower::ServiceExt;

    use super::{BackUpNow, back_up_now, reason_for};
    use crate::database_copier::Problem;
    use crate::database_copy::DatabaseCopyError;
    use crate::in_use_mark::{InUseMarkError, Install};
    use crate::layout_access::{AccessError, LayoutAccess};

    fn unwritable(kind: io::ErrorKind) -> AccessError {
        AccessError::Unwritable(PathBuf::from("Club.jmri"), kind.into())
    }

    #[test]
    fn a_person_gets_the_reason_that_fits_the_problem() {
        let layout = tempfile::tempdir().unwrap();
        std::fs::create_dir(layout.path().join("dispatch-r")).unwrap();
        let access = LayoutAccess::new(layout.path().to_owned(), vec![]);
        let laptop = Install {
            id: "1".to_owned(),
            name: "Laptop".to_owned(),
        };
        let full_disk = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL);
        let full_disk = rusqlite::Error::SqliteFailure(full_disk, None);
        let cases: Vec<(Problem, BackupProblem)> = vec![
            (
                DatabaseCopyError::Folder(unwritable(io::ErrorKind::StorageFull)).into(),
                BackupProblem::FolderDiskFull,
            ),
            (
                unwritable(io::ErrorKind::QuotaExceeded).into(),
                BackupProblem::FolderDiskFull,
            ),
            (
                InUseMarkError::File(unwritable(io::ErrorKind::HostUnreachable)).into(),
                BackupProblem::FolderNotFound,
            ),
            (
                unwritable(io::ErrorKind::PermissionDenied).into(),
                BackupProblem::NoPermission,
            ),
            (
                unwritable(io::ErrorKind::ReadOnlyFilesystem).into(),
                BackupProblem::NoPermission,
            ),
            (
                DatabaseCopyError::Database(CopyError::Database(full_disk)).into(),
                BackupProblem::OwnDiskFull,
            ),
            (
                DatabaseCopyError::Database(CopyError::Damaged("a bad row".to_owned())).into(),
                BackupProblem::DamagedData,
            ),
            (
                DatabaseCopyError::TemporaryFile(io::ErrorKind::PermissionDenied.into()).into(),
                BackupProblem::Other,
            ),
            (
                DatabaseCopyError::Damaged(PathBuf::from("layout-2.sqlite3.new")).into(),
                BackupProblem::Other,
            ),
            (
                unwritable(io::ErrorKind::InvalidData).into(),
                BackupProblem::Other,
            ),
            (
                AccessError::NotOurs(PathBuf::from("Club.jmri")).into(),
                BackupProblem::Other,
            ),
            (InUseMarkError::Gone.into(), BackupProblem::Other),
            (InUseMarkError::Taken(laptop).into(), BackupProblem::Other),
        ];

        for (problem, reason) in cases {
            assert_eq!(reason_for(&problem, &access), reason, "{problem}");
        }
    }

    #[test]
    fn a_person_learns_about_problems_with_the_data_of_dispatch_r() {
        let layout = tempfile::tempdir().unwrap();
        std::fs::write(layout.path().join("roster.xml"), "<roster/>").unwrap();
        let access = LayoutAccess::new(layout.path().to_owned(), vec![]);
        let file_error = |kind: io::ErrorKind| -> Problem { io::Error::from(kind).into() };
        let damage = CopyError::Damaged("a bad row".to_owned());
        let read_error = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_IOERR);
        let read_error = rusqlite::Error::SqliteFailure(read_error, None);

        for (problem, reason) in [
            (
                file_error(io::ErrorKind::StorageFull),
                BackupProblem::OwnDiskFull,
            ),
            (
                file_error(io::ErrorKind::PermissionDenied),
                BackupProblem::Other,
            ),
            (damage.into(), BackupProblem::DamagedData),
            (
                DatabaseCopyError::Database(CopyError::Database(read_error)).into(),
                BackupProblem::Other,
            ),
        ] {
            assert_eq!(reason_for(&problem, &access), reason, "{problem}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_person_learns_that_the_file_server_is_down() {
        let access = LayoutAccess::new(PathBuf::from("Club.jmri"), vec![]);
        let host_is_down = io::Error::from_raw_os_error(112);
        let problem = AccessError::Unwritable(PathBuf::from("Club.jmri"), host_is_down);
        let reason = reason_for(&problem.into(), &access);
        assert_eq!(reason, BackupProblem::FolderNotFound);
    }

    // If a network share is not connected, its path can lead to an empty
    // folder.
    #[test]
    fn a_person_learns_that_the_drive_is_missing() {
        let layout = tempfile::tempdir().unwrap();
        let access = LayoutAccess::new(layout.path().to_owned(), vec![]);

        for problem in [InUseMarkError::Gone.into(), "not open".into()] {
            let reason = reason_for(&problem, &access);
            assert_eq!(reason, BackupProblem::FolderNotFound);
        }
    }

    // A program can only ask for a try with POST, because a GET never changes
    // anything.
    #[tokio::test]
    async fn a_get_starts_no_try() {
        let (sender, presses) = sync_channel(1);
        let sender = Arc::new(sender);
        let pages = back_up_now("/now", BackUpNow(Arc::downgrade(&sender)));
        let request = Request::get("/now").body(Body::empty()).unwrap();
        let status = pages.oneshot(request).await.unwrap().status();
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(presses.try_iter().count(), 0);
    }

    #[tokio::test]
    async fn a_press_reaches_the_saver_until_the_saver_stops() {
        let (sender, presses) = sync_channel(1);
        let sender = Arc::new(sender);
        let pages = back_up_now("/now", BackUpNow(Arc::downgrade(&sender)));
        let press = async || {
            let request = Request::post("/now").body(Body::empty()).unwrap();
            let answer = pages.clone().oneshot(request).await.unwrap();
            let status = answer.status();
            let text = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
            (status, String::from_utf8(text.to_vec()).unwrap())
        };
        let trying = (StatusCode::ACCEPTED, r#"{"answer":"trying"}"#.to_owned());
        let stopped = (
            StatusCode::SERVICE_UNAVAILABLE,
            r#"{"answer":"stopped"}"#.to_owned(),
        );

        assert_eq!(press().await, trying);
        assert_eq!(press().await, trying);
        assert_eq!(presses.try_iter().count(), 1);

        drop(sender);
        assert_eq!(press().await, stopped);
    }
}
