//! Downloads from the running server for a page that a test draws.

use std::cell::Cell;

use dioxus::prelude::*;
use dispatchrr_web_shell::browser::{Answer, BrowserTask};

use crate::browser::{send, split_answer};

thread_local! {
    static PORT: Cell<u16> = const { Cell::new(0) };
}

/// Sets the port that `download` connects to.
pub fn connect_to(port: u16) {
    PORT.set(port);
}

/// Downloads what the server has at this address. On a real page, the browser
/// does this.
pub fn download(address: &'static str) -> BrowserTask<Result<Answer>> {
    Box::pin(async move {
        let line = format!("GET {address}");
        let answer = send(PORT.get(), &line, "trains.example", "").await;
        let answer = answer.map_err(|problem| dioxus::core::anyhow!("{problem}"))?;
        let parts = split_answer(&answer);
        let (status, head, body) = parts.map_err(|problem| dioxus::core::anyhow!("{problem}"))?;
        let etag = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            let is_etag = name.eq_ignore_ascii_case("etag");
            is_etag.then(|| value.trim().to_owned())
        });
        let body = body.to_owned();

        Ok(Answer {
            status,
            etag,
            time: 0.0,
            text: Box::pin(async { Ok(body) }),
        })
    })
}
