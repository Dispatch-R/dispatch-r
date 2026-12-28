//! Sets how often a page asks the server for news. If an answer takes too long,
//! the page stops waiting for it.

use std::pin::pin;
use std::time::Duration;

use dioxus::core::anyhow;
use dioxus::prelude::*;
use futures_timer::Delay;
use futures_util::future::{Either, select};

/// Sets how often a page asks the server for something that can change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RequestTimes {
    /// The page waits this long before it asks the server again.
    pub pause: Duration,
    /// If an answer takes longer than this, it counts as no answer.
    pub longest_answer: Duration,
}

impl Default for RequestTimes {
    fn default() -> Self {
        Self {
            pause: Duration::from_secs(10),
            longest_answer: Duration::from_secs(30),
        }
    }
}

/// Waits for an answer from the server.
///
/// # Errors
///
/// If `answer` ends with an error, or if it takes longer than `limit`, this
/// function returns an error.
pub async fn within<T>(limit: Duration, answer: impl Future<Output = Result<T>>) -> Result<T> {
    match select(pin!(answer), Delay::new(limit)).await {
        Either::Left((answer, _)) => answer,
        Either::Right(_) => Err(anyhow!("the server took too long to answer").into()),
    }
}
