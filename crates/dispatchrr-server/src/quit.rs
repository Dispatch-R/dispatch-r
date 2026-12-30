//! Waits until a person or the computer asks Dispatch-R to quit, and then
//! copies the last changes into the layout's folder.

use std::future::poll_fn;
use std::io;
use std::pin::pin;
use std::task::Poll;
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
    let mut asked_again = pin!(asked_to_quit());

    // The first poll starts to listen for the second signal. It has to come
    // before the line in the log, because a signal is lost if nobody listens.
    let first_poll = poll_fn(|context| Poll::Ready(asked_again.as_mut().poll(context)));

    if let Poll::Ready(answer) = first_poll.await {
        return answer;
    }

    tracing::info!("Dispatch-R quits after the last copy. To quit now, press Ctrl+C again");
    let (finished, answer) = oneshot::channel();
    // Tokio waits for its own threads before the program ends. It does not wait
    // for this thread.
    let thread = thread::Builder::new().name("quit".to_owned());
    thread.spawn(move || finished.send(saver.finish()))?;

    tokio::select! {
        answer = answer => {
            if let Err(problem) = answer.map_err(io::Error::other)? {
                let reason = format!("the last changes have no copy in the layout's folder: {problem}");
                return Err(io::Error::other(reason));
            }
        }
        answer = asked_again => {
            answer?;
            tracing::warn!("Dispatch-R did not wait for the last copy. The next start makes the copy");
        }
    }

    Ok(())
}
