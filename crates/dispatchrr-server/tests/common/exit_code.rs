//! Waits until the server stops, and checks its exit code. After a crash, the
//! code differs from the codes that the server returns itself.

use tokio::time::timeout;

use crate::server::{LONGEST_WAIT, Server, TestResult};

#[expect(
    clippy::disallowed_methods,
    reason = "this function checks the exit status"
)]
pub async fn assert_exit_code(mut server: Server, code: i32) -> TestResult {
    let status = timeout(LONGEST_WAIT, server.program.wait()).await??;
    assert_eq!(status.code(), Some(code), "{status}");
    Ok(())
}
