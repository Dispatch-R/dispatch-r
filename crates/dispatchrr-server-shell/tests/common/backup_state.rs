//! Asks a server for the state of the backups the way the web page does.

use std::error::Error;

use axum::Router;
use axum::body::{Body, to_bytes};
use dispatchrr_core::backup::BackupState;
use http::Request;
use tower::ServiceExt;

/// Returns the answer that `pages` gives at the address `/backup`.
pub fn backup_state(pages: &Router) -> Result<BackupState, Box<dyn Error + Send + Sync>> {
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    let request = Request::get("/backup").body(Body::empty())?;
    let answer = runtime.block_on(pages.clone().oneshot(request))?;
    let json = runtime.block_on(to_bytes(answer.into_body(), usize::MAX))?;
    Ok(serde_json::from_slice(&json)?)
}
