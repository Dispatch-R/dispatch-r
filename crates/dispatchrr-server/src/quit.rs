//! Waits until Dispatch-R gets a quit signal, and then copies all changes into
//! the layout's folder.

use std::io;
use std::thread;

use dispatchrr_server_shell::layout_saver::RunningSaver;
use tokio::signal::ctrl_c;
use tokio::sync::oneshot;

/// Returns when somebody presses Ctrl+C. On Linux and on a Mac, this function
/// also returns if another program asks Dispatch-R to stop.
///
/// TODO: also return if a person closes the window of the terminal, or if
/// Windows shuts down. Until then, the last changes are copied at the next
/// start.
///
/// # Errors
///
/// Returns an error if the operating system does not pass the signal on.
pub async fn asked_to_quit() -> io::Result<()> {
    tokio::select! {
        answer = ctrl_c() => answer,
        answer = asked_by_a_program() => answer,
    }
}

async fn asked_by_a_program() -> io::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        // The command `docker stop` sends this signal.
        signal(SignalKind::terminate())?.recv().await;
        Ok(())
    }
    #[cfg(not(unix))]
    std::future::pending().await
}

/// Waits for `saver` to copy the last changes. If a drive does not answer, a
/// person can press Ctrl+C again and quit without the last copy.
///
/// # Errors
///
/// Returns an error if the last changes could not be copied. They are still in
/// the database on this computer. This function also returns an error if a
/// thread cannot be started, or if the operating system does not pass the
/// signal on.
pub async fn finish_saving(saver: RunningSaver) -> io::Result<()> {
    tokio::select! {
        // The signal comes first, so that Dispatch-R already listens for a
        // second Ctrl+C when the log mentions it.
        biased;
        answer = asked_to_quit() => {
            answer?;
            tracing::warn!(
                "Dispatch-R quit before it finished copying its data into the layout's folder. \
                 Any changes that were not copied are saved on this computer, \
                 and Dispatch-R will copy them the next time it starts"
            );
            Ok(())
        }
        answer = copy_last_changes(saver) => answer,
    }
}

async fn copy_last_changes(saver: RunningSaver) -> io::Result<()> {
    tracing::info!(
        "Dispatch-R will quit after it copies the last changes into the layout's folder. \
         To quit without waiting, press Ctrl+C again"
    );
    let (finished, answer) = oneshot::channel();
    // Tokio waits for its own threads before the program ends, but it will not
    // wait for this thread.
    let thread = thread::Builder::new().name("quit".to_owned());
    thread.spawn(move || finished.send(saver.finish()))?;

    answer.await.map_err(io::Error::other)?.map_err(|problem| {
        io::Error::other(format!(
            "could not copy the last changes into the layout's folder: {problem}"
        ))
    })
}
